using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using Holm.Platform;
using SkiaSharp;
using WinNotch;

namespace Holm.Platform.Linux;

/// <summary>
/// The camera for a video call through Video4Linux2: the first /dev/video* that captures video, in YUYV (converted
/// here) or Motion-JPEG (decoded with Skia), at the largest size that fits the call's picture, with four
/// memory-mapped buffers. Works wherever the kernel has a driver (every UVC webcam); a desktop that only lends the
/// camera through a portal (some sandboxes) shows it as missing.
/// </summary>
internal sealed unsafe class V4l2Camera : ICameraCapture
{
    // The kernel's ABI for 64-bit systems (videodev2.h): the size of each struct and where its fields sit.
    internal const int CapabilitySize = 104, FormatDescSize = 64, FormatSize = 208, RequestBuffersSize = 20, BufferSize = 88,
                       FrameSizeEnumSize = 44, StreamParmSize = 204;
    internal static readonly nuint QueryCap = IoR(0, CapabilitySize), EnumFormat = IoRw(2, FormatDescSize),
                                   SetFormat = IoRw(5, FormatSize), RequestBuffers = IoRw(8, RequestBuffersSize),
                                   QueryBuffer = IoRw(9, BufferSize), QueueBuffer = IoRw(15, BufferSize),
                                   DequeueBuffer = IoRw(17, BufferSize), StreamOn = IoW(18, sizeof(int)),
                                   StreamOff = IoW(19, sizeof(int)), SetParm = IoRw(22, StreamParmSize),
                                   EnumFrameSizes = IoRw(74, FrameSizeEnumSize);

    const uint CapVideoCapture = 0x1, CapStreaming = 0x04000000, CapDeviceCaps = 0x80000000;
    const int TypeVideoCapture = 1, MemoryMmap = 1, FrameSizeDiscrete = 1;
    internal const uint Yuyv = 0x56595559, Mjpeg = 0x47504A4D; // 'YUYV', 'MJPG'
    const int ReadWrite = 0x2, NonBlock = 0x800, CloseOnExec = 0x80000;
    const int ProtRead = 0x1, MapShared = 0x1;
    const short PollIn = 0x1;
    const int Interrupted = 4, TryAgain = 11, Access = 13, Busy = 16, NoDevice = 19, Invalid = 22;
    const int Buffers = 4, FramesPerSecond = 15;

    readonly object _lock = new();
    readonly int _fd;
    readonly int _width, _height, _stride;
    readonly uint _format;
    readonly (IntPtr Address, nuint Length)[] _maps;
    bool _disposed, _dead;

    V4l2Camera(int fd, int width, int height, int stride, uint format, (IntPtr, nuint)[] maps)
    {
        _fd = fd;
        _width = width;
        _height = height;
        _stride = stride;
        _format = format;
        _maps = maps;
    }

    static nuint Io(uint direction, int number, int size) => (nuint)((direction << 30) | ((uint)size << 16) | ((uint)'V' << 8) | (uint)number);
    internal static nuint IoR(int number, int size) => Io(2, number, size);
    internal static nuint IoW(int number, int size) => Io(1, number, size);
    internal static nuint IoRw(int number, int size) => Io(3, number, size);

    public static CallDevice<ICameraCapture> Open(int maxWidth, int maxHeight)
    {
        bool any = false, denied = false, busy = false;
        for (int i = 0; i < 64; i++)
        {
            string path = "/dev/video" + i;
            if (!File.Exists(path)) continue;
            any = true;
            int fd = open(path, ReadWrite | NonBlock | CloseOnExec);
            if (fd < 0)
            {
                int error = Marshal.GetLastPInvokeError();
                denied |= error == Access;
                busy |= error == Busy;
                continue;
            }
            try
            {
                if (Start(fd, maxWidth, maxHeight, ref busy) is { } camera)
                {
                    Diag.Log($"Call camera: {path}, {camera._width}×{camera._height} {(camera._format == Yuyv ? "YUYV" : "MJPG")}");
                    return new CallDevice<ICameraCapture>(camera, CallDeviceProblem.None);
                }
            }
            catch (Exception ex) { Diag.Log($"Call camera {path}: {ex.Message}"); }
            close(fd);
        }
        return CallDevice<ICameraCapture>.Fail(busy ? CallDeviceProblem.InUse : denied ? CallDeviceProblem.Blocked : any ? CallDeviceProblem.Failed : CallDeviceProblem.Missing);
    }

    /// <summary>Sets the camera up and starts it; null when it isn't a camera Holm can read (the fd is then still open).</summary>
    static V4l2Camera? Start(int fd, int maxWidth, int maxHeight, ref bool busy)
    {
        var cap = new byte[CapabilitySize];
        if (!Control(fd, QueryCap, cap)) return null;
        uint caps = BinaryPrimitives.ReadUInt32LittleEndian(cap.AsSpan(84));
        if ((caps & CapDeviceCaps) != 0) caps = BinaryPrimitives.ReadUInt32LittleEndian(cap.AsSpan(88));
        if ((caps & CapVideoCapture) == 0 || (caps & CapStreaming) == 0) return null; // a metadata node, an output, …

        var formats = new List<uint>();
        var desc = new byte[FormatDescSize];
        for (int index = 0; index < 64; index++)
        {
            Array.Clear(desc);
            BinaryPrimitives.WriteInt32LittleEndian(desc.AsSpan(0), index);
            BinaryPrimitives.WriteInt32LittleEndian(desc.AsSpan(4), TypeVideoCapture);
            if (!Control(fd, EnumFormat, desc)) break;
            formats.Add(BinaryPrimitives.ReadUInt32LittleEndian(desc.AsSpan(44)));
        }
        uint wanted = formats.Contains(Yuyv) ? Yuyv : formats.Contains(Mjpeg) ? Mjpeg : 0;
        if (wanted == 0) return null;
        var (width, height) = ChooseSize(FrameSizes(fd, wanted), maxWidth, maxHeight);

        var format = new byte[FormatSize];
        BinaryPrimitives.WriteInt32LittleEndian(format.AsSpan(0), TypeVideoCapture);
        BinaryPrimitives.WriteInt32LittleEndian(format.AsSpan(8), width);
        BinaryPrimitives.WriteInt32LittleEndian(format.AsSpan(12), height);
        BinaryPrimitives.WriteUInt32LittleEndian(format.AsSpan(16), wanted);
        if (!Control(fd, SetFormat, format))
        {
            busy |= Marshal.GetLastPInvokeError() == Busy;
            return null;
        }
        width = BinaryPrimitives.ReadInt32LittleEndian(format.AsSpan(8));
        height = BinaryPrimitives.ReadInt32LittleEndian(format.AsSpan(12));
        uint got = BinaryPrimitives.ReadUInt32LittleEndian(format.AsSpan(16));
        int stride = BinaryPrimitives.ReadInt32LittleEndian(format.AsSpan(24));
        if (got is not (Yuyv or Mjpeg) || width <= 0 || height <= 0 || width > 4096 || height > 4096) return null;
        if (got == Yuyv && stride < width * 2) stride = width * 2;

        // 15 pictures a second where the camera lets us choose; otherwise what it gives.
        var parm = new byte[StreamParmSize];
        BinaryPrimitives.WriteInt32LittleEndian(parm.AsSpan(0), TypeVideoCapture);
        BinaryPrimitives.WriteInt32LittleEndian(parm.AsSpan(12), 1);
        BinaryPrimitives.WriteInt32LittleEndian(parm.AsSpan(16), FramesPerSecond);
        Control(fd, SetParm, parm);

        var request = new byte[RequestBuffersSize];
        BinaryPrimitives.WriteInt32LittleEndian(request.AsSpan(0), Buffers);
        BinaryPrimitives.WriteInt32LittleEndian(request.AsSpan(4), TypeVideoCapture);
        BinaryPrimitives.WriteInt32LittleEndian(request.AsSpan(8), MemoryMmap);
        if (!Control(fd, RequestBuffers, request))
        {
            busy |= Marshal.GetLastPInvokeError() == Busy;
            return null;
        }
        int count = BinaryPrimitives.ReadInt32LittleEndian(request.AsSpan(0));
        if (count < 2) return null;

        var maps = new List<(IntPtr, nuint)>();
        try
        {
            var buffer = new byte[BufferSize];
            for (int index = 0; index < count; index++)
            {
                Describe(buffer, index);
                if (!Control(fd, QueryBuffer, buffer)) throw new IOException("QUERYBUF " + Marshal.GetLastPInvokeError());
                uint offset = BinaryPrimitives.ReadUInt32LittleEndian(buffer.AsSpan(64));
                nuint length = BinaryPrimitives.ReadUInt32LittleEndian(buffer.AsSpan(72));
                IntPtr address = mmap(IntPtr.Zero, length, ProtRead, MapShared, fd, offset);
                if (address == new IntPtr(-1)) throw new IOException("mmap " + Marshal.GetLastPInvokeError());
                maps.Add((address, length));
                if (!Control(fd, QueueBuffer, buffer)) throw new IOException("QBUF " + Marshal.GetLastPInvokeError());
            }
            int type = TypeVideoCapture;
            if (ioctl(fd, StreamOn, &type) < 0)
            {
                busy |= Marshal.GetLastPInvokeError() == Busy;
                throw new IOException("STREAMON " + Marshal.GetLastPInvokeError());
            }
            return new V4l2Camera(fd, width, height, stride, got, maps.ToArray());
        }
        catch
        {
            foreach (var (address, length) in maps) munmap(address, length);
            ReleaseBuffers(fd);
            throw;
        }
    }

    /// <summary>The sizes the camera offers for a format; empty when it offers a range instead.</summary>
    static List<(int Width, int Height)> FrameSizes(int fd, uint format)
    {
        var sizes = new List<(int, int)>();
        var size = new byte[FrameSizeEnumSize];
        for (int index = 0; index < 128; index++)
        {
            Array.Clear(size);
            BinaryPrimitives.WriteInt32LittleEndian(size.AsSpan(0), index);
            BinaryPrimitives.WriteUInt32LittleEndian(size.AsSpan(4), format);
            if (!Control(fd, EnumFrameSizes, size)) break;
            if (BinaryPrimitives.ReadInt32LittleEndian(size.AsSpan(8)) != FrameSizeDiscrete) break;
            sizes.Add((BinaryPrimitives.ReadInt32LittleEndian(size.AsSpan(12)), BinaryPrimitives.ReadInt32LittleEndian(size.AsSpan(16))));
        }
        return sizes;
    }

    /// <summary>The largest offered size that fits; the smallest when none fits; the call's size when nothing is listed (the driver adjusts it).</summary>
    internal static (int Width, int Height) ChooseSize(IReadOnlyList<(int Width, int Height)> sizes, int maxWidth, int maxHeight)
    {
        (int Width, int Height)? best = null, smallest = null;
        foreach (var size in sizes)
        {
            if (size.Width <= 0 || size.Height <= 0) continue;
            if (smallest == null || size.Width * size.Height < smallest.Value.Width * smallest.Value.Height) smallest = size;
            if (size.Width <= maxWidth && size.Height <= maxHeight && (best == null || size.Width * size.Height > best.Value.Width * best.Value.Height)) best = size;
        }
        return best ?? smallest ?? (maxWidth, maxHeight);
    }

    static void Describe(byte[] buffer, int index)
    {
        Array.Clear(buffer);
        BinaryPrimitives.WriteInt32LittleEndian(buffer.AsSpan(0), index);
        BinaryPrimitives.WriteInt32LittleEndian(buffer.AsSpan(4), TypeVideoCapture);
        BinaryPrimitives.WriteInt32LittleEndian(buffer.AsSpan(60), MemoryMmap);
    }

    static void ReleaseBuffers(int fd)
    {
        var request = new byte[RequestBuffersSize];
        BinaryPrimitives.WriteInt32LittleEndian(request.AsSpan(4), TypeVideoCapture);
        BinaryPrimitives.WriteInt32LittleEndian(request.AsSpan(8), MemoryMmap);
        Control(fd, RequestBuffers, request);
    }

    /// <summary>An ioctl on a struct, tried again when a signal interrupted it.</summary>
    static bool Control(int fd, nuint request, byte[] data)
    {
        fixed (byte* pointer = data)
        {
            while (true)
            {
                if (ioctl(fd, request, pointer) >= 0) return true;
                if (Marshal.GetLastPInvokeError() != Interrupted) return false;
            }
        }
    }

    public CameraFrame? Next(int timeoutMs)
    {
        lock (_lock)
        {
            if (_disposed || _dead) return null;
            var wait = new PollFd { Fd = _fd, Events = PollIn };
            int ready = poll(&wait, 1, Math.Max(0, timeoutMs));
            if (ready <= 0) return null;
            var buffer = new byte[BufferSize];
            Describe(buffer, 0);
            if (!Control(_fd, DequeueBuffer, buffer))
            {
                int error = Marshal.GetLastPInvokeError();
                if (error is not (TryAgain or Invalid))
                {
                    _dead = true; // unplugged (ENODEV) or broken: no more pictures
                    Diag.Log("Call camera: stopped, error " + error);
                }
                return null;
            }
            int index = BinaryPrimitives.ReadInt32LittleEndian(buffer.AsSpan(0));
            int used = BinaryPrimitives.ReadInt32LittleEndian(buffer.AsSpan(8));
            try
            {
                if (index < 0 || index >= _maps.Length) return null;
                var (address, length) = _maps[index];
                var data = new ReadOnlySpan<byte>((void*)address, (int)Math.Min((ulong)Math.Max(0, used), (ulong)length));
                return _format == Yuyv ? FromYuyv(data) : FromJpeg(data);
            }
            catch (Exception ex)
            {
                Diag.Log("Call camera picture: " + ex.Message);
                return null;
            }
            finally
            {
                if (!Control(_fd, QueueBuffer, buffer) && Marshal.GetLastPInvokeError() == NoDevice) _dead = true;
            }
        }
    }

    CameraFrame? FromYuyv(ReadOnlySpan<byte> data)
    {
        if (data.Length < _stride * (_height - 1) + _width * 2) return null; // a short picture
        var bgra = new byte[_width * _height * 4];
        YuyvToBgra(data, _width, _height, _stride, bgra);
        return new CameraFrame(_width, _height, bgra);
    }

    static CameraFrame? FromJpeg(ReadOnlySpan<byte> data)
    {
        if (data.Length < 4) return null;
        using var stream = new SKMemoryStream(data.ToArray());
        using var codec = SKCodec.Create(stream);
        if (codec == null || codec.Info.Width <= 0 || codec.Info.Height <= 0 || codec.Info.Width > 4096 || codec.Info.Height > 4096) return null;
        var info = new SKImageInfo(codec.Info.Width, codec.Info.Height, SKColorType.Bgra8888, SKAlphaType.Opaque);
        var pixels = new byte[info.BytesSize];
        fixed (byte* target = pixels)
        {
            var result = codec.GetPixels(info, (IntPtr)target);
            if (result is not (SKCodecResult.Success or SKCodecResult.IncompleteInput)) return null;
        }
        return new CameraFrame(info.Width, info.Height, pixels);
    }

    /// <summary>YUYV (4:2:2, BT.601, limited range) to BGRA with opaque alpha, rows of <paramref name="stride"/> bytes.</summary>
    internal static void YuyvToBgra(ReadOnlySpan<byte> source, int width, int height, int stride, Span<byte> target)
    {
        for (int y = 0; y < height; y++)
        {
            var row = source.Slice(y * stride, width * 2);
            var output = target.Slice(y * width * 4, width * 4);
            for (int x = 0; x + 1 < width; x += 2)
            {
                int i = x * 2;
                int u = row[i + 1] - 128, v = row[i + 3] - 128;
                Pixel(row[i], u, v, output.Slice(x * 4, 4));
                Pixel(row[i + 2], u, v, output.Slice((x + 1) * 4, 4));
            }
            if ((width & 1) != 0) // an odd width: the last pixel has no pair
            {
                int i = (width - 1) * 2;
                Pixel(row[i], 0, 0, output.Slice((width - 1) * 4, 4));
            }
        }
    }

    static void Pixel(int luma, int u, int v, Span<byte> bgra)
    {
        int c = 298 * (luma - 16);
        bgra[0] = Clamp((c + 516 * u + 128) >> 8);
        bgra[1] = Clamp((c - 100 * u - 208 * v + 128) >> 8);
        bgra[2] = Clamp((c + 409 * v + 128) >> 8);
        bgra[3] = 255;
    }

    static byte Clamp(int value) => (byte)Math.Clamp(value, 0, 255);

    public void Dispose()
    {
        lock (_lock)
        {
            if (_disposed) return;
            _disposed = true;
            int type = TypeVideoCapture;
            ioctl(_fd, StreamOff, &type);
            foreach (var (address, length) in _maps) munmap(address, length);
            ReleaseBuffers(_fd);
            close(_fd);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PollFd { public int Fd; public short Events; public short Returned; }

    const string LibC = "libc";
    [DllImport(LibC, SetLastError = true)] static extern int open([MarshalAs(UnmanagedType.LPUTF8Str)] string path, int flags);
    [DllImport(LibC, SetLastError = true)] static extern int close(int fd);
    [DllImport(LibC, SetLastError = true)] static extern int ioctl(int fd, nuint request, void* argument);
    [DllImport(LibC, SetLastError = true)] static extern IntPtr mmap(IntPtr address, nuint length, int protection, int flags, int fd, long offset);
    [DllImport(LibC, SetLastError = true)] static extern int munmap(IntPtr address, nuint length);
    [DllImport(LibC, SetLastError = true)] static extern int poll(PollFd* fds, nuint count, int timeoutMs);
}

/// <summary>Video calls on Linux: the camera through V4L2, the microphone and speakers through PulseAudio or PipeWire.</summary>
public sealed class LinuxCallMediaPlatform : ICallMediaPlatform
{
    public bool IsSupported => true;

    public System.Threading.Tasks.Task<CallDevice<ICameraCapture>> OpenCameraAsync(int maxWidth, int maxHeight, System.Threading.CancellationToken ct)
        => System.Threading.Tasks.Task.Run(() => V4l2Camera.Open(maxWidth, maxHeight), ct);

    public System.Threading.Tasks.Task<CallDevice<IMicrophoneCapture>> OpenMicrophoneAsync(int sampleRate, CallSamples samples, System.Threading.CancellationToken ct)
        => PulseCallStream.OpenMicrophoneAsync(sampleRate, samples);

    public System.Threading.Tasks.Task<CallDevice<ISpeakerOutput>> OpenSpeakerAsync(int sampleRate, System.Threading.CancellationToken ct)
        => PulseCallStream.OpenSpeakerAsync(sampleRate);
}

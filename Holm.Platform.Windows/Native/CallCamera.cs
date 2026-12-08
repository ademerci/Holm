using System;
using System.Linq;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading;
using System.Threading.Tasks;
using Holm.Platform;
using Windows.Devices.Enumeration;
using Windows.Graphics.Imaging;
using Windows.Media.Capture;
using Windows.Media.Capture.Frames;
using Windows.Media.MediaProperties;

namespace WinNotch;

/// <summary>
/// The camera for a video call, through Windows' MediaCapture: the first camera, in a format close to the call's
/// picture size, with pictures handed over as BGRA (Windows converts and scales them). Only the newest picture is
/// kept; the camera light goes out when this is disposed.
/// </summary>
internal sealed class CallCamera : ICameraCapture
{
    const int MinFrameRate = 15;
    const int CameraInUse = unchecked((int)0xC00D3704), CameraLocked = unchecked((int)0xC00DABE4);

    readonly MediaCapture _capture;
    readonly MediaFrameReader _reader;
    readonly object _lock = new();
    readonly AutoResetEvent _arrived = new(false);
    CameraFrame? _latest;
    int _disposed;

    CallCamera(MediaCapture capture, MediaFrameReader reader)
    {
        _capture = capture;
        _reader = reader;
        _reader.FrameArrived += OnFrame;
    }

    public static async Task<CallDevice<ICameraCapture>> OpenAsync(int maxWidth, int maxHeight, CancellationToken ct)
    {
        DeviceInformationCollection cameras;
        try { cameras = await DeviceInformation.FindAllAsync(DeviceClass.VideoCapture).AsTask(ct); }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            Diag.Log("Call camera: " + ex.Message);
            return CallDevice<ICameraCapture>.Fail(CallDeviceProblem.Failed);
        }
        var camera = cameras.FirstOrDefault(c => c.IsEnabled && c.EnclosureLocation?.Panel == Panel.Front)
                     ?? cameras.FirstOrDefault(c => c.IsEnabled);
        if (camera == null) return CallDevice<ICameraCapture>.Fail(CallDeviceProblem.Missing);

        var capture = new MediaCapture();
        MediaFrameReader? reader = null;
        try
        {
            bool exclusive = true;
            try { await capture.InitializeAsync(Settings(camera.Id, MediaCaptureSharingMode.ExclusiveControl)).AsTask(ct); }
            catch (Exception ex) when (ex is not (OperationCanceledException or UnauthorizedAccessException))
            {
                // Another app has the camera: share what it shows, in its format.
                Diag.Log($"Call camera: exclusive use failed (0x{ex.HResult:X8}), sharing it");
                capture.Dispose();
                capture = new MediaCapture();
                exclusive = false;
                await capture.InitializeAsync(Settings(camera.Id, MediaCaptureSharingMode.SharedReadOnly)).AsTask(ct);
            }

            var sources = capture.FrameSources.Values.Where(s => s.Info.SourceKind == MediaFrameSourceKind.Color).ToList();
            var source = sources.FirstOrDefault(s => s.Info.MediaStreamType == Windows.Media.Capture.MediaStreamType.VideoRecord)
                         ?? sources.FirstOrDefault(s => s.Info.MediaStreamType == Windows.Media.Capture.MediaStreamType.VideoPreview)
                         ?? sources.FirstOrDefault();
            if (source == null)
            {
                capture.Dispose();
                return CallDevice<ICameraCapture>.Fail(CallDeviceProblem.Missing);
            }
            if (exclusive && Best(source, maxWidth, maxHeight) is { } format)
            {
                try { await source.SetFormatAsync(format).AsTask(ct); }
                catch (Exception ex) when (ex is not OperationCanceledException) { Diag.Log($"Call camera: format not taken (0x{ex.HResult:X8})"); }
            }

            var video = source.CurrentFormat.VideoFormat;
            var (width, height) = Fit((int)video.Width, (int)video.Height, maxWidth, maxHeight);
            reader = await capture.CreateFrameReaderAsync(source, MediaEncodingSubtypes.Bgra8, new BitmapSize { Width = (uint)width, Height = (uint)height }).AsTask(ct);
            reader.AcquisitionMode = MediaFrameReaderAcquisitionMode.Realtime;
            var result = new CallCamera(capture, reader);
            var status = await reader.StartAsync().AsTask(ct);
            if (status != MediaFrameReaderStartStatus.Success)
            {
                Diag.Log("Call camera: " + status);
                result.Dispose();
                return CallDevice<ICameraCapture>.Fail(status == MediaFrameReaderStartStatus.DeviceNotAvailable ? CallDeviceProblem.InUse : CallDeviceProblem.Failed);
            }
            Diag.Log($"Call camera: {camera.Name}, {video.Width}×{video.Height} as {width}×{height}");
            return new CallDevice<ICameraCapture>(result, CallDeviceProblem.None);
        }
        catch (Exception ex)
        {
            reader?.Dispose();
            capture.Dispose();
            if (ex is OperationCanceledException) throw;
            Diag.Log($"Call camera: 0x{ex.HResult:X8} {ex.Message}");
            return CallDevice<ICameraCapture>.Fail(ex switch
            {
                UnauthorizedAccessException => CallDeviceProblem.Blocked,
                _ when ex.HResult is CameraInUse or CameraLocked => CallDeviceProblem.InUse,
                _ => CallDeviceProblem.Failed,
            });
        }
    }

    static MediaCaptureInitializationSettings Settings(string id, MediaCaptureSharingMode sharing) => new()
    {
        VideoDeviceId = id,
        StreamingCaptureMode = StreamingCaptureMode.Video,
        MemoryPreference = MediaCaptureMemoryPreference.Cpu,
        SharingMode = sharing,
    };

    /// <summary>The largest format that fits the call's picture at 15 pictures a second or more; else the smallest.</summary>
    static MediaFrameFormat? Best(MediaFrameSource source, int maxWidth, int maxHeight)
    {
        static double Rate(MediaFrameFormat f) => f.FrameRate is { Denominator: > 0 } r ? r.Numerator / (double)r.Denominator : 0;
        var formats = source.SupportedFormats.Where(f => f.VideoFormat != null && f.VideoFormat.Width > 0 && f.VideoFormat.Height > 0).ToList();
        return formats.Where(f => f.VideoFormat.Width <= maxWidth && f.VideoFormat.Height <= maxHeight && Rate(f) >= MinFrameRate)
                      .OrderByDescending(f => f.VideoFormat.Width * f.VideoFormat.Height)
                      .ThenBy(f => Math.Abs(Rate(f) - 30))
                      .FirstOrDefault()
               ?? formats.Where(f => Rate(f) >= MinFrameRate).OrderBy(f => f.VideoFormat.Width * f.VideoFormat.Height).FirstOrDefault();
    }

    /// <summary>Within <paramref name="maxWidth"/> × <paramref name="maxHeight"/>, the same shape, never larger, even sizes.</summary>
    internal static (int Width, int Height) Fit(int width, int height, int maxWidth, int maxHeight)
    {
        width = Math.Max(2, width);
        height = Math.Max(2, height);
        double scale = Math.Min(1.0, Math.Min(maxWidth / (double)width, maxHeight / (double)height));
        return (Math.Max(2, (int)Math.Round(width * scale) & ~1), Math.Max(2, (int)Math.Round(height * scale) & ~1));
    }

    void OnFrame(MediaFrameReader sender, MediaFrameArrivedEventArgs args)
    {
        if (Volatile.Read(ref _disposed) != 0) return;
        try
        {
            using var frame = sender.TryAcquireLatestFrame();
            var bitmap = frame?.VideoMediaFrame?.SoftwareBitmap;
            if (bitmap == null) return;
            var bgra = bitmap.BitmapPixelFormat == BitmapPixelFormat.Bgra8 ? bitmap : SoftwareBitmap.Convert(bitmap, BitmapPixelFormat.Bgra8);
            try
            {
                if (Pixels(bgra) is not { } picture) return;
                lock (_lock) _latest = picture;
                _arrived.Set();
            }
            finally
            {
                if (!ReferenceEquals(bgra, bitmap)) bgra.Dispose();
                bitmap.Dispose();
            }
        }
        catch (Exception ex) { Diag.Log("Call camera frame: " + ex.Message); }
    }

    /// <summary>A BGRA bitmap's pixels with rows next to each other.</summary>
    static CameraFrame? Pixels(SoftwareBitmap bitmap)
    {
        int width = bitmap.PixelWidth, height = bitmap.PixelHeight;
        if (width <= 0 || height <= 0) return null;
        int start, stride;
        using (var buffer = bitmap.LockBuffer(BitmapBufferAccessMode.Read))
        {
            var plane = buffer.GetPlaneDescription(0);
            (start, stride) = (plane.StartIndex, plane.Stride);
        }
        int row = width * 4;
        if (stride < row || start < 0) return null;
        var raw = new byte[start + stride * height];
        bitmap.CopyToBuffer(raw.AsBuffer());
        if (start == 0 && stride == row) return new CameraFrame(width, height, raw);
        var pixels = new byte[row * height];
        for (int y = 0; y < height; y++) Buffer.BlockCopy(raw, start + y * stride, pixels, y * row, row);
        return new CameraFrame(width, height, pixels);
    }

    public CameraFrame? Next(int timeoutMs)
    {
        if (Volatile.Read(ref _disposed) != 0) return null;
        lock (_lock)
        {
            if (_latest is { } ready) { _latest = null; return ready; }
        }
        try { if (!_arrived.WaitOne(timeoutMs)) return null; }
        catch (ObjectDisposedException) { return null; }
        lock (_lock)
        {
            var picture = _latest;
            _latest = null;
            return picture;
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
        _reader.FrameArrived -= OnFrame;
        _arrived.Set(); // a waiting Next returns
        var reader = _reader;
        var capture = _capture;
        // Stopping waits for Windows; nobody waits for it.
        _ = Task.Run(async () =>
        {
            try { await reader.StopAsync(); }
            catch (Exception ex) { Diag.Log("Call camera stop: " + ex.Message); }
            finally
            {
                reader.Dispose();
                capture.Dispose();
                _arrived.Dispose();
            }
        });
    }
}

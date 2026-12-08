using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Holm.Platform;

namespace WinNotch;

/// <summary>
/// The microphone and the speakers of a video call, through WASAPI in shared mode: the default devices for
/// communications (a headset when one is set as such), marked as a communications stream so Windows applies its
/// echo cancellation and noise suppression where the device offers them. Windows converts to and from the call's
/// 16-bit mono format itself (AUTOCONVERTPCM). A device that goes away (a headset unplugged) is opened again on the
/// new default.
/// </summary>
internal static class CallAudio
{
    internal const int Render = 0, Capture = 1, Communications = 2, ClsCtxAll = 0x17;
    const int ShareModeShared = 0;
    const int AutoConvertPcm = unchecked((int)0x80000000), SrcDefaultQuality = 0x08000000;
    internal const int BufferSilent = 0x2;
    const int CategoryCommunications = 3;

    internal const int AccessDenied = unchecked((int)0x80070005), NotFound = unchecked((int)0x80070490),
                       DeviceInUse = unchecked((int)0x8889000A);

    static readonly Guid IidAudioClient2 = new("726778CD-F60A-4eda-82DE-E47610CD78AA");
    internal static readonly Guid IidCaptureClient = new("C8ADBD64-E71E-48a0-A4DE-185C395CD317");
    internal static readonly Guid IidRenderClient = new("F294ACFC-3146-4483-A7BF-ADDCA7C260E2");

    /// <summary>
    /// An audio client on the default communications device of <paramref name="flow"/>, started, in the call's format.
    /// Throws a <see cref="COMException"/> (with the HRESULT) when that fails.
    /// </summary>
    internal static IAudioClient2 Open(int flow, int sampleRate, long bufferHns)
    {
        var enumerator = (VolumeService.IMMDeviceEnumerator)new VolumeService.MMDeviceEnumerator();
        IntPtr format = IntPtr.Zero;
        IAudioClient2? client = null;
        try
        {
            Check(enumerator.GetDefaultAudioEndpoint(flow, Communications, out var device));
            try
            {
                var iid = IidAudioClient2;
                Check(device.Activate(ref iid, ClsCtxAll, IntPtr.Zero, out object o));
                client = (IAudioClient2)o;
            }
            finally { Marshal.ReleaseComObject(device); }

            // Communications: Windows' echo cancellation and noise suppression where the device has them. Optional.
            var properties = new AudioClientProperties { Size = Marshal.SizeOf<AudioClientProperties>(), Category = CategoryCommunications };
            int hr = client.SetClientProperties(ref properties);
            if (hr < 0) Diag.Log($"Call audio: communications mode not available (0x{hr:X8})");

            format = Pcm16Mono(sampleRate);
            Check(client.Initialize(ShareModeShared, AutoConvertPcm | SrcDefaultQuality, bufferHns, 0, format, IntPtr.Zero));
            return client;
        }
        catch
        {
            if (client != null) Marshal.ReleaseComObject(client);
            throw;
        }
        finally
        {
            if (format != IntPtr.Zero) Marshal.FreeHGlobal(format);
            Marshal.ReleaseComObject(enumerator);
        }
    }

    /// <summary>A WAVEFORMATEX for 16-bit PCM, one channel (freed with <see cref="Marshal.FreeHGlobal"/>).</summary>
    static IntPtr Pcm16Mono(int sampleRate)
    {
        IntPtr format = Marshal.AllocHGlobal(18);
        Marshal.WriteInt16(format, 0, 1);              // WAVE_FORMAT_PCM
        Marshal.WriteInt16(format, 2, 1);              // channels
        Marshal.WriteInt32(format, 4, sampleRate);     // samples a second
        Marshal.WriteInt32(format, 8, sampleRate * 2); // bytes a second
        Marshal.WriteInt16(format, 12, 2);             // block align
        Marshal.WriteInt16(format, 14, 16);            // bits per sample
        Marshal.WriteInt16(format, 16, 0);             // no extra bytes
        return format;
    }

    internal static void Check(int hr)
    {
        if (hr < 0) Marshal.ThrowExceptionForHR(hr);
    }

    /// <summary>What a failed open means to the user.</summary>
    internal static CallDeviceProblem ProblemOf(Exception ex) => ex.HResult switch
    {
        AccessDenied => CallDeviceProblem.Blocked,
        NotFound => CallDeviceProblem.Missing,
        DeviceInUse => CallDeviceProblem.InUse,
        _ => CallDeviceProblem.Failed,
    };

    [StructLayout(LayoutKind.Sequential)]
    internal struct AudioClientProperties
    {
        public int Size;
        public int IsOffload;
        public int Category;
        public int Options;
    }

    [ComImport, Guid("726778CD-F60A-4eda-82DE-E47610CD78AA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IAudioClient2
    {
        // IAudioClient
        [PreserveSig] int Initialize(int shareMode, int streamFlags, long bufferDuration, long periodicity, IntPtr format, IntPtr sessionGuid);
        [PreserveSig] int GetBufferSize(out uint frames);
        [PreserveSig] int GetStreamLatency(out long latency);
        [PreserveSig] int GetCurrentPadding(out uint padding);
        [PreserveSig] int IsFormatSupported(int shareMode, IntPtr format, out IntPtr closest);
        [PreserveSig] int GetMixFormat(out IntPtr format);
        [PreserveSig] int GetDevicePeriod(out long defaultPeriod, out long minimumPeriod);
        [PreserveSig] int Start();
        [PreserveSig] int Stop();
        [PreserveSig] int Reset();
        [PreserveSig] int SetEventHandle(IntPtr handle);
        [PreserveSig] int GetService(ref Guid iid, [MarshalAs(UnmanagedType.IUnknown)] out object service);
        // IAudioClient2
        [PreserveSig] int IsOffloadCapable(int category, out int capable);
        [PreserveSig] int SetClientProperties(ref AudioClientProperties properties);
        [PreserveSig] int GetBufferSizeLimits(IntPtr format, int eventDriven, out long minDuration, out long maxDuration);
    }

    [ComImport, Guid("C8ADBD64-E71E-48a0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IAudioCaptureClient
    {
        [PreserveSig] int GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong devicePosition, out ulong qpcPosition);
        [PreserveSig] int ReleaseBuffer(uint frames);
        [PreserveSig] int GetNextPacketSize(out uint frames);
    }

    [ComImport, Guid("F294ACFC-3146-4483-A7BF-ADDCA7C260E2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IAudioRenderClient
    {
        [PreserveSig] int GetBuffer(uint frames, out IntPtr data);
        [PreserveSig] int ReleaseBuffer(uint frames, uint flags);
    }
}

/// <summary>The call's microphone: a thread of its own reads it every 10 ms and hands the sound on.</summary>
internal sealed class CallMicrophone : IMicrophoneCapture
{
    readonly int _sampleRate;
    readonly CallSamples _samples;
    readonly CancellationTokenSource _stop = new();
    Thread? _thread;

    CallMicrophone(int sampleRate, CallSamples samples)
    {
        _sampleRate = sampleRate;
        _samples = samples;
    }

    /// <summary>Opens the microphone on its own thread, which keeps reading it until disposed.</summary>
    public static Task<CallDevice<IMicrophoneCapture>> OpenAsync(int sampleRate, CallSamples samples)
    {
        var microphone = new CallMicrophone(sampleRate, samples);
        var opened = new TaskCompletionSource<CallDevice<IMicrophoneCapture>>(TaskCreationOptions.RunContinuationsAsynchronously);
        var thread = microphone._thread = new Thread(() => microphone.Run(opened)) { IsBackground = true, Name = "Holm call microphone", Priority = ThreadPriority.AboveNormal };
        thread.SetApartmentState(ApartmentState.MTA);
        thread.Start();
        return opened.Task;
    }

    void Run(TaskCompletionSource<CallDevice<IMicrophoneCapture>> opened)
    {
        int failures = 0;
        while (!_stop.IsCancellationRequested)
        {
            CallAudio.IAudioClient2? client = null;
            try
            {
                client = CallAudio.Open(CallAudio.Capture, _sampleRate, 2_000_000);
                var iid = CallAudio.IidCaptureClient;
                CallAudio.Check(client.GetService(ref iid, out object c));
                var capture = (CallAudio.IAudioCaptureClient)c;
                try
                {
                    CallAudio.Check(client.Start());
                    opened.TrySetResult(new CallDevice<IMicrophoneCapture>(this, CallDeviceProblem.None));
                    failures = 0;
                    Read(capture);
                    client.Stop();
                }
                finally { Marshal.ReleaseComObject(capture); }
            }
            catch (Exception ex)
            {
                // Before it ever opened, the caller learns why; after, the device went away: open the new default.
                if (opened.TrySetResult(CallDevice<IMicrophoneCapture>.Fail(CallAudio.ProblemOf(ex))))
                {
                    Diag.Log($"Call microphone: 0x{ex.HResult:X8} {ex.Message}");
                    return;
                }
                if (failures++ == 0) Diag.Log($"Call microphone lost: 0x{ex.HResult:X8} {ex.Message}");
            }
            finally
            {
                if (client != null) Marshal.ReleaseComObject(client);
            }
            _stop.Token.WaitHandle.WaitOne(Math.Min(3000, 300 * Math.Max(1, failures)));
        }
    }

    unsafe void Read(CallAudio.IAudioCaptureClient capture)
    {
        short[] silence = Array.Empty<short>();
        while (!_stop.Token.WaitHandle.WaitOne(10))
        {
            CallAudio.Check(capture.GetNextPacketSize(out uint packet));
            while (packet > 0 && !_stop.IsCancellationRequested)
            {
                CallAudio.Check(capture.GetBuffer(out IntPtr data, out uint frames, out uint flags, out _, out _));
                try
                {
                    if ((flags & CallAudio.BufferSilent) != 0 || data == IntPtr.Zero)
                    {
                        if (silence.Length < frames) silence = new short[frames];
                        Deliver(silence.AsSpan(0, (int)frames));
                    }
                    else Deliver(new ReadOnlySpan<short>((void*)data, (int)frames));
                }
                finally { CallAudio.Check(capture.ReleaseBuffer(frames)); }
                CallAudio.Check(capture.GetNextPacketSize(out packet));
            }
        }
    }

    void Deliver(ReadOnlySpan<short> samples)
    {
        try { _samples(samples); }
        catch (Exception ex) { Diag.Log("Call microphone handler: " + ex.Message); }
    }

    public void Dispose()
    {
        if (_stop.IsCancellationRequested) return;
        _stop.Cancel();
        if (_thread != Thread.CurrentThread) _thread?.Join(1000);
    }
}

/// <summary>The call's speakers: sound is written into the device's buffer as it arrives from the friend.</summary>
internal sealed class CallSpeaker : ISpeakerOutput
{
    /// <summary>The device buffer: room for more than <see cref="WinNotch.Sharing.CallPlayout.MaxBufferedMs"/> of sound.</summary>
    const long BufferHns = 5_000_000; // 500 ms

    readonly int _sampleRate;
    readonly object _lock = new();
    CallAudio.IAudioClient2? _client;
    CallAudio.IAudioRenderClient? _render;
    uint _bufferFrames;
    long _retryAt;
    bool _disposed;

    CallSpeaker(int sampleRate) => _sampleRate = sampleRate;

    /// <summary>Opens the speakers (on a pool thread: never on the UI's STA thread).</summary>
    public static Task<CallDevice<ISpeakerOutput>> OpenAsync(int sampleRate) => Task.Run(() =>
    {
        var speaker = new CallSpeaker(sampleRate);
        try
        {
            lock (speaker._lock) speaker.OpenDevice();
            return new CallDevice<ISpeakerOutput>(speaker, CallDeviceProblem.None);
        }
        catch (Exception ex)
        {
            Diag.Log($"Call speakers: 0x{ex.HResult:X8} {ex.Message}");
            return CallDevice<ISpeakerOutput>.Fail(CallAudio.ProblemOf(ex));
        }
    });

    void OpenDevice()
    {
        var client = CallAudio.Open(CallAudio.Render, _sampleRate, BufferHns);
        try
        {
            var iid = CallAudio.IidRenderClient;
            CallAudio.Check(client.GetService(ref iid, out object r));
            CallAudio.Check(client.GetBufferSize(out uint frames));
            CallAudio.Check(client.Start());
            _render = (CallAudio.IAudioRenderClient)r;
            _bufferFrames = frames;
            _client = client;
        }
        catch
        {
            Marshal.ReleaseComObject(client);
            throw;
        }
    }

    void CloseDevice()
    {
        if (_client != null)
        {
            try { _client.Stop(); } catch (Exception) { }
            Marshal.ReleaseComObject(_client);
        }
        if (_render != null) Marshal.ReleaseComObject(_render);
        _client = null;
        _render = null;
    }

    /// <summary>Has a working device, opening the new default (at most once a second) after the last one went away.</summary>
    bool Ready()
    {
        if (_disposed) return false;
        if (_client != null) return true;
        if (Environment.TickCount64 < _retryAt) return false;
        try { OpenDevice(); return true; }
        catch (Exception ex)
        {
            _retryAt = Environment.TickCount64 + 1000;
            Diag.Log($"Call speakers: 0x{ex.HResult:X8} {ex.Message}");
            return false;
        }
    }

    public unsafe void Write(ReadOnlySpan<short> samples)
    {
        lock (_lock)
        {
            if (samples.Length == 0 || !Ready()) return;
            try
            {
                CallAudio.Check(_client!.GetCurrentPadding(out uint padding));
                int room = (int)Math.Min(_bufferFrames - Math.Min(padding, _bufferFrames), (uint)samples.Length);
                if (room <= 0) return;
                CallAudio.Check(_render!.GetBuffer((uint)room, out IntPtr data));
                samples[..room].CopyTo(new Span<short>((void*)data, room));
                CallAudio.Check(_render.ReleaseBuffer((uint)room, 0));
            }
            catch (Exception ex)
            {
                Diag.Log($"Call speakers lost: 0x{ex.HResult:X8} {ex.Message}");
                CloseDevice();
            }
        }
    }

    public int BufferedMs
    {
        get
        {
            lock (_lock)
            {
                if (_client == null) return 0;
                try { return _client.GetCurrentPadding(out uint padding) < 0 ? 0 : (int)(padding * 1000L / _sampleRate); }
                catch (Exception) { return 0; }
            }
        }
    }

    public void Dispose()
    {
        lock (_lock)
        {
            if (_disposed) return;
            _disposed = true;
            CloseDevice();
        }
    }
}

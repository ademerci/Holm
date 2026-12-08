using System;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Holm.Platform;
using WinNotch;

namespace Holm.Platform.Linux;

/// <summary>
/// The microphone or the speakers of a video call through the PulseAudio client library (also PipeWire's, via
/// pipewire-pulse): a connection and a stream of their own, 16-bit mono at the call's rate, on the default devices.
/// The streams say they're a phone call (<c>media.role=phone</c>) and want echo cancellation
/// (<c>filter.want=echo-cancel</c>): PulseAudio then puts its echo-cancel filter in between where it is available,
/// and PipeWire's policy treats them as a call.
///
/// All calls into the library happen under its main loop's lock, or on its thread in a callback.
/// </summary>
internal sealed class PulseCallStream : IMicrophoneCapture, ISpeakerOutput
{
    const string Pulse = "libpulse.so.0";
    const int SampleS16Le = 3;
    const int ContextReady = 4, ContextFailed = 5, ContextTerminated = 6;
    const int StreamReady = 2, StreamFailed = 3, StreamTerminated = 4;
    const uint InterpolateTiming = 0x0002, AutoTimingUpdate = 0x0008, AdjustLatency = 0x2000;
    const int ErrorAccess = 1, ErrorNoEntity = 5;
    const uint Default = uint.MaxValue;

    readonly bool _record;
    readonly int _sampleRate;
    readonly CallSamples? _samples;
    // The library keeps these pointers: they must live as long as this does.
    readonly ContextCallback _onContext;
    readonly StreamStateCallback _onStream;
    readonly StreamCallback _onRead;
    IntPtr _loop, _context, _stream;
    bool _disposed;

    PulseCallStream(bool record, int sampleRate, CallSamples? samples)
    {
        _record = record;
        _sampleRate = sampleRate;
        _samples = samples;
        _onContext = (_, _) => Signal();
        _onStream = (_, _) => Signal();
        _onRead = OnRead;
    }

    public static Task<CallDevice<IMicrophoneCapture>> OpenMicrophoneAsync(int sampleRate, CallSamples samples) => Task.Run(() =>
    {
        var stream = new PulseCallStream(record: true, sampleRate, samples);
        var problem = stream.Open();
        if (problem == CallDeviceProblem.None) return new CallDevice<IMicrophoneCapture>(stream, problem);
        stream.Dispose();
        return CallDevice<IMicrophoneCapture>.Fail(problem);
    });

    public static Task<CallDevice<ISpeakerOutput>> OpenSpeakerAsync(int sampleRate) => Task.Run(() =>
    {
        var stream = new PulseCallStream(record: false, sampleRate, null);
        var problem = stream.Open();
        if (problem == CallDeviceProblem.None) return new CallDevice<ISpeakerOutput>(stream, problem);
        stream.Dispose();
        return CallDevice<ISpeakerOutput>.Fail(problem);
    });

    CallDeviceProblem Open()
    {
        try
        {
            _loop = pa_threaded_mainloop_new();
            if (_loop == IntPtr.Zero || pa_threaded_mainloop_start(_loop) < 0) return CallDeviceProblem.Failed;
            pa_threaded_mainloop_lock(_loop);
            try { return Connect(); }
            finally { pa_threaded_mainloop_unlock(_loop); }
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
        {
            Diag.Log("Call audio: no PulseAudio client library");
            return CallDeviceProblem.Missing;
        }
    }

    /// <summary>Under the loop's lock: connects, opens the stream and waits until both are ready or failed.</summary>
    CallDeviceProblem Connect()
    {
        IntPtr properties = pa_proplist_new();
        try
        {
            pa_proplist_sets(properties, "media.role", "phone");
            pa_proplist_sets(properties, "filter.want", "echo-cancel");
            pa_proplist_sets(properties, "application.name", "Holm");
            _context = pa_context_new_with_proplist(pa_threaded_mainloop_get_api(_loop), "Holm", properties);
            if (_context == IntPtr.Zero) return CallDeviceProblem.Failed;
            pa_context_set_state_callback(_context, _onContext, IntPtr.Zero);
            if (pa_context_connect(_context, null, 0, IntPtr.Zero) < 0) return ProblemOf(_context);
            while (true)
            {
                int state = pa_context_get_state(_context);
                if (state == ContextReady) break;
                if (state is ContextFailed or ContextTerminated) return ProblemOf(_context);
                pa_threaded_mainloop_wait(_loop);
            }

            var spec = new SampleSpec { Format = SampleS16Le, Rate = (uint)_sampleRate, Channels = 1 };
            _stream = pa_stream_new_with_proplist(_context, _record ? "Holm call microphone" : "Holm call", ref spec, IntPtr.Zero, properties);
            if (_stream == IntPtr.Zero) return ProblemOf(_context);
            pa_stream_set_state_callback(_stream, _onStream, IntPtr.Zero);
            uint bytesPerMs = (uint)(_sampleRate / 1000 * 2);
            int connected;
            if (_record)
            {
                pa_stream_set_read_callback(_stream, _onRead, IntPtr.Zero);
                // Hand the sound over in pieces of 20 ms.
                var attr = new BufferAttr { MaxLength = Default, TargetLength = Default, PreBuffer = Default, MinRequest = Default, FragmentSize = 20 * bytesPerMs };
                connected = pa_stream_connect_record(_stream, null, ref attr, AdjustLatency);
            }
            else
            {
                // A short target and a small start: sound plays soon after it arrives. Room for half a second.
                var attr = new BufferAttr { MaxLength = 500 * bytesPerMs, TargetLength = 80 * bytesPerMs, PreBuffer = 40 * bytesPerMs, MinRequest = Default, FragmentSize = Default };
                connected = pa_stream_connect_playback(_stream, null, ref attr, AdjustLatency | AutoTimingUpdate | InterpolateTiming, IntPtr.Zero, IntPtr.Zero);
            }
            if (connected < 0) return ProblemOf(_context);
            while (true)
            {
                int state = pa_stream_get_state(_stream);
                if (state == StreamReady) return CallDeviceProblem.None;
                if (state is StreamFailed or StreamTerminated) return ProblemOf(_context);
                pa_threaded_mainloop_wait(_loop);
            }
        }
        finally { pa_proplist_free(properties); }
    }

    static CallDeviceProblem ProblemOf(IntPtr context)
    {
        int error = context == IntPtr.Zero ? 0 : pa_context_errno(context);
        Diag.Log($"Call audio: PulseAudio error {error}");
        return error switch
        {
            ErrorAccess => CallDeviceProblem.Blocked,
            ErrorNoEntity => CallDeviceProblem.Missing,
            _ => CallDeviceProblem.Failed,
        };
    }

    void Signal()
    {
        try { pa_threaded_mainloop_signal(_loop, 0); }
        catch { }
    }

    unsafe void OnRead(IntPtr stream, UIntPtr available, IntPtr userdata)
    {
        try
        {
            while (pa_stream_peek(stream, out IntPtr data, out UIntPtr bytes) >= 0 && bytes != UIntPtr.Zero)
            {
                // Null is a gap in the sound, with a length but nothing in it.
                if (data != IntPtr.Zero && !_disposed)
                {
                    try { _samples?.Invoke(new ReadOnlySpan<short>((void*)data, (int)((ulong)bytes / 2))); }
                    catch (Exception ex) { Diag.Log("Call microphone handler: " + ex.Message); }
                }
                pa_stream_drop(stream);
            }
        }
        catch { }
    }

    public unsafe void Write(ReadOnlySpan<short> samples)
    {
        if (_record || samples.Length == 0 || _loop == IntPtr.Zero) return;
        pa_threaded_mainloop_lock(_loop);
        try
        {
            if (_disposed || _stream == IntPtr.Zero || pa_stream_get_state(_stream) != StreamReady) return;
            fixed (short* data = samples)
            {
                // No free function: the library copies the sound.
                if (pa_stream_write(_stream, (IntPtr)data, (UIntPtr)(samples.Length * 2), IntPtr.Zero, 0, 0) < 0)
                    Diag.Log($"Call speakers: PulseAudio error {pa_context_errno(_context)}");
            }
        }
        finally { pa_threaded_mainloop_unlock(_loop); }
    }

    public int BufferedMs
    {
        get
        {
            if (_record || _loop == IntPtr.Zero) return 0;
            pa_threaded_mainloop_lock(_loop);
            try
            {
                if (_disposed || _stream == IntPtr.Zero || pa_stream_get_state(_stream) != StreamReady) return 0;
                // No timing yet (or a negative latency) counts as nothing waiting.
                if (pa_stream_get_latency(_stream, out ulong microseconds, out int negative) < 0 || negative != 0) return 0;
                return (int)Math.Min(int.MaxValue, microseconds / 1000);
            }
            finally { pa_threaded_mainloop_unlock(_loop); }
        }
    }

    public void Dispose()
    {
        if (_loop == IntPtr.Zero) return;
        pa_threaded_mainloop_lock(_loop);
        try
        {
            if (_disposed) return;
            _disposed = true;
            if (_stream != IntPtr.Zero)
            {
                pa_stream_set_state_callback(_stream, null, IntPtr.Zero);
                if (_record) pa_stream_set_read_callback(_stream, null, IntPtr.Zero);
                pa_stream_disconnect(_stream);
                pa_stream_unref(_stream);
                _stream = IntPtr.Zero;
            }
            if (_context != IntPtr.Zero)
            {
                pa_context_set_state_callback(_context, null, IntPtr.Zero);
                pa_context_disconnect(_context);
                pa_context_unref(_context);
                _context = IntPtr.Zero;
            }
        }
        finally { pa_threaded_mainloop_unlock(_loop); }
        pa_threaded_mainloop_stop(_loop);
        pa_threaded_mainloop_free(_loop);
        _loop = IntPtr.Zero;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct SampleSpec { public int Format; public uint Rate; public byte Channels; }

    [StructLayout(LayoutKind.Sequential)]
    struct BufferAttr { public uint MaxLength, TargetLength, PreBuffer, MinRequest, FragmentSize; }

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate void ContextCallback(IntPtr context, IntPtr userdata);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate void StreamStateCallback(IntPtr stream, IntPtr userdata);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate void StreamCallback(IntPtr stream, UIntPtr bytes, IntPtr userdata);

    [DllImport(Pulse)] static extern IntPtr pa_threaded_mainloop_new();
    [DllImport(Pulse)] static extern int pa_threaded_mainloop_start(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_stop(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_free(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_lock(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_unlock(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_wait(IntPtr loop);
    [DllImport(Pulse)] static extern void pa_threaded_mainloop_signal(IntPtr loop, int waitForAccept);
    [DllImport(Pulse)] static extern IntPtr pa_threaded_mainloop_get_api(IntPtr loop);

    [DllImport(Pulse)] static extern IntPtr pa_proplist_new();
    [DllImport(Pulse)] static extern void pa_proplist_free(IntPtr proplist);
    [DllImport(Pulse)] static extern int pa_proplist_sets(IntPtr proplist, [MarshalAs(UnmanagedType.LPUTF8Str)] string key, [MarshalAs(UnmanagedType.LPUTF8Str)] string value);

    [DllImport(Pulse)] static extern IntPtr pa_context_new_with_proplist(IntPtr api, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, IntPtr proplist);
    [DllImport(Pulse)] static extern void pa_context_unref(IntPtr context);
    [DllImport(Pulse)] static extern int pa_context_connect(IntPtr context, [MarshalAs(UnmanagedType.LPUTF8Str)] string? server, int flags, IntPtr spawnApi);
    [DllImport(Pulse)] static extern void pa_context_disconnect(IntPtr context);
    [DllImport(Pulse)] static extern int pa_context_get_state(IntPtr context);
    [DllImport(Pulse)] static extern int pa_context_errno(IntPtr context);
    [DllImport(Pulse)] static extern void pa_context_set_state_callback(IntPtr context, ContextCallback? callback, IntPtr userdata);

    [DllImport(Pulse)] static extern IntPtr pa_stream_new_with_proplist(IntPtr context, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, ref SampleSpec spec, IntPtr map, IntPtr proplist);
    [DllImport(Pulse)] static extern void pa_stream_unref(IntPtr stream);
    [DllImport(Pulse)] static extern int pa_stream_get_state(IntPtr stream);
    [DllImport(Pulse)] static extern void pa_stream_set_state_callback(IntPtr stream, StreamStateCallback? callback, IntPtr userdata);
    [DllImport(Pulse)] static extern int pa_stream_connect_record(IntPtr stream, [MarshalAs(UnmanagedType.LPUTF8Str)] string? device, ref BufferAttr attr, uint flags);
    [DllImport(Pulse)] static extern int pa_stream_connect_playback(IntPtr stream, [MarshalAs(UnmanagedType.LPUTF8Str)] string? device, ref BufferAttr attr, uint flags, IntPtr volume, IntPtr syncStream);
    [DllImport(Pulse)] static extern int pa_stream_disconnect(IntPtr stream);
    [DllImport(Pulse)] static extern void pa_stream_set_read_callback(IntPtr stream, StreamCallback? callback, IntPtr userdata);
    [DllImport(Pulse)] static extern int pa_stream_peek(IntPtr stream, out IntPtr data, out UIntPtr bytes);
    [DllImport(Pulse)] static extern int pa_stream_drop(IntPtr stream);
    [DllImport(Pulse)] static extern int pa_stream_write(IntPtr stream, IntPtr data, UIntPtr bytes, IntPtr freeCallback, long offset, int seek);
    [DllImport(Pulse)] static extern int pa_stream_get_latency(IntPtr stream, out ulong microseconds, out int negative);
}

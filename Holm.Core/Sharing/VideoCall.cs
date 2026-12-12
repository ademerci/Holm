using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

// Video calls with a friend. The caller leaves the friend a sealed "video-call" note with a fresh secret, as for a
// stream; both notches meet on the transit relay with it and talk over one SecureChannel. The callee's notch rings and
// answers Accept (or No, or Busy); until then the caller may hang up with End. After Accept both sides are equal: each
// sends its camera as JPEG pictures, its microphone as 16 kHz mono PCM, what it has switched off (State) and a sign of
// life (Alive), and ends the call with End.
//
// Sound and pictures share one TCP connection, so pictures must never hold up the sound: each side keeps at most one
// picture on the way (the other side sends a Receipt for each one it gets), sound and control go first, and sound that
// can't leave in time is dropped instead of piling up. How long a receipt takes sets the next pictures' quality.

/// <summary>The messages of a video call and what they carry.</summary>
public static class CallProtocol
{
    public const byte Accept = (byte)'A', Decline = (byte)'N', Video = (byte)'V', Audio = (byte)'S',
                      State = (byte)'M', Alive = (byte)'K', End = (byte)'E', Receipt = (byte)'Q';

    /// <summary>This Holm's call protocol, sent after Accept so a newer Holm can tell.</summary>
    public const byte Version = 1;

    /// <summary>After Decline: why. Anything else counts as declined.</summary>
    public const byte DeclinedByUser = 0, DeclinedBusy = 1, DeclinedNoAnswer = 2;

    /// <summary>Sound: signed 16-bit little-endian samples, one channel, this many a second.</summary>
    public const int SampleRate = 16_000;
    /// <summary>Sound goes out in pieces of 40 ms.</summary>
    public const int ChunkSamples = SampleRate / 25;
    /// <summary>The most sound one message may carry (half a second); a longer one is not a Holm's.</summary>
    public const int MaxAudioSamples = SampleRate / 2;

    /// <summary>Pictures are at most this big (the camera's shape kept), and come at most this often.</summary>
    public const int VideoMaxWidth = 640, VideoMaxHeight = 480, VideoFrameMs = 66;
    /// <summary>The JPEG quality pictures start at, and the range it moves in with the connection.</summary>
    public const int StartQuality = 55, MinQuality = 30, MaxQuality = 70;

    /// <summary>Without any message for this long, the connection is gone.</summary>
    public static readonly TimeSpan Silence = TimeSpan.FromSeconds(12);
    /// <summary>When nothing else went out for this long, a sign of life does.</summary>
    public static readonly TimeSpan AliveEvery = TimeSpan.FromSeconds(2);
    /// <summary>How long a call rings before it counts as missed.</summary>
    public static readonly TimeSpan Ring = TimeSpan.FromSeconds(45);
    /// <summary>How many times in a row both sides try to meet again after the connection dropped.</summary>
    public const int MaxReconnects = 3;

    /// <summary>
    /// The secret both sides meet with for reconnect <paramref name="attempt"/> (1..N), from the call's secret: no new
    /// note is needed, and a stream's reconnect secrets are never the same.
    /// </summary>
    public static byte[] ReconnectSecret(byte[] secret, int attempt)
    {
        byte[] label = Encoding.UTF8.GetBytes($"holm-call-reconnect:{attempt}");
        var input = new byte[secret.Length + label.Length];
        secret.CopyTo(input, 0);
        label.CopyTo(input, secret.Length);
        return SHA256.HashData(input);
    }

    /// <summary>
    /// The next pictures' JPEG quality from how long the last picture took to arrive and come back: a call needs the
    /// sound on time, so it backs off sooner than a stream does. Between <see cref="MinQuality"/> and <see cref="MaxQuality"/>.
    /// </summary>
    public static int NextQuality(int quality, double roundTripMs)
        => roundTripMs <= 0 ? Math.Clamp(quality, MinQuality, MaxQuality)
         : Math.Clamp(roundTripMs > 500 ? quality - 10 : roundTripMs > 250 ? quality - 4 : roundTripMs < 150 ? quality + 2 : quality, MinQuality, MaxQuality);

    /// <summary>The size pictures are sent at: within <see cref="VideoMaxWidth"/> by <see cref="VideoMaxHeight"/>, the same shape, never larger.</summary>
    public static (int Width, int Height) FitVideo(int width, int height)
    {
        double scale = Math.Min(1.0, Math.Min(VideoMaxWidth / (double)Math.Max(1, width), VideoMaxHeight / (double)Math.Max(1, height)));
        return (Math.Max(2, (int)Math.Round(width * scale) & ~1), Math.Max(2, (int)Math.Round(height * scale) & ~1));
    }

    public static byte[] AcceptMessage() => new[] { Accept, Version };

    public static byte[] DeclineMessage(byte reason) => new[] { Decline, reason };

    public enum Answer { Accepted, Declined, Busy, NoAnswer, HungUp }

    /// <summary>What the callee said (or that the caller hung up, read on the callee's side).</summary>
    public static Answer ReadAnswer(ReadOnlySpan<byte> message)
        => message.Length == 0 ? Answer.Declined
         : message[0] == Accept ? Answer.Accepted
         : message[0] == End ? Answer.HungUp
         : message[0] == Decline && message.Length > 1 && message[1] == DeclinedBusy ? Answer.Busy
         : message[0] == Decline && message.Length > 1 && message[1] == DeclinedNoAnswer ? Answer.NoAnswer
         : Answer.Declined;

    public static byte[] VideoMessage(ReadOnlySpan<byte> jpeg)
    {
        if (jpeg.Length == 0 || jpeg.Length + 1 > SecureChannel.MaxPlaintext) throw new ArgumentException("Bad picture size.", nameof(jpeg));
        var message = new byte[jpeg.Length + 1];
        message[0] = Video;
        jpeg.CopyTo(message.AsSpan(1));
        return message;
    }

    public static byte[] AudioMessage(ReadOnlySpan<short> samples)
    {
        if (samples.Length == 0 || samples.Length > MaxAudioSamples) throw new ArgumentException("Bad sound length.", nameof(samples));
        var message = new byte[1 + samples.Length * 2];
        message[0] = Audio;
        for (int i = 0; i < samples.Length; i++) BinaryPrimitives.WriteInt16LittleEndian(message.AsSpan(1 + i * 2), samples[i]);
        return message;
    }

    /// <summary>The samples in a sound message; null when it isn't a whole, sensible one.</summary>
    public static short[]? ReadAudio(ReadOnlySpan<byte> message)
    {
        if (message.Length < 3 || message[0] != Audio || (message.Length - 1) % 2 != 0) return null;
        int count = (message.Length - 1) / 2;
        if (count > MaxAudioSamples) return null;
        var samples = new short[count];
        for (int i = 0; i < count; i++) samples[i] = BinaryPrimitives.ReadInt16LittleEndian(message.Slice(1 + i * 2));
        return samples;
    }

    const byte CameraOn = 1, MicrophoneOn = 2;

    public static byte[] StateMessage(bool camera, bool microphone)
        => new[] { State, (byte)((camera ? CameraOn : 0) | (microphone ? MicrophoneOn : 0)) };

    /// <summary>Whether the other side's camera and microphone are on; null when it isn't a state message.</summary>
    public static (bool Camera, bool Microphone)? ReadState(ReadOnlySpan<byte> message)
        => message.Length >= 2 && message[0] == State ? ((message[1] & CameraOn) != 0, (message[1] & MicrophoneOn) != 0) : null;

    /// <summary>The caller's answer wait: Accept, No or Busy from the callee.</summary>
    public static async Task<Answer> WaitForAnswerAsync(SecureChannel channel, CancellationToken ct)
    {
        int ignored = 0;
        while (true)
        {
            byte[] message = await channel.ReceiveAsync(ct).ConfigureAwait(false);
            if (message.Length == 0 || (message[0] == Alive && message.Length <= 8))
            {
                if (++ignored > 60) throw new InvalidDataException("Too many keepalive messages before call answer.");
                continue;
            }
            if (message.Length > 16) throw new InvalidDataException("Oversized call answer.");
            return ReadAnswer(message);
        }
    }

    /// <summary>Says End, giving up after a moment: hanging up never waits for a slow connection.</summary>
    public static async Task SayEndAsync(SecureChannel channel)
    {
        try
        {
            using var bye = new CancellationTokenSource(TimeSpan.FromSeconds(1));
            await channel.SendAsync(new[] { End }, bye.Token).ConfigureAwait(false);
        }
        catch (Exception) { } // gone already
    }
}

/// <summary>How a call (or one connection of it) ended.</summary>
public enum CallEnd
{
    /// <summary>We hung up.</summary>
    Local,
    /// <summary>They hung up.</summary>
    HungUp,
    /// <summary>The connection dropped or went silent.</summary>
    Lost,
}

/// <summary>
/// One connection of a call that was accepted: sends our sound, pictures and state, hands theirs to the events, and
/// ends with how it ended. Events come on a network thread.
/// </summary>
public sealed class CallSession
{
    /// <summary>Sound waiting to go out beyond this (in pieces) is old: the oldest is dropped.</summary>
    internal const int MaxQueuedAudio = 6;
    /// <summary>Inbound per-second frame and byte caps to protect against a flooding peer.</summary>
    internal const int MaxVideoPerSecond = 30;
    internal const int MaxAudioPerSecond = 60;
    internal const int MaxStatePerSecond = 15;
    internal const int MaxReceiptPerSecond = 40;
    internal const int MaxAlivePerSecond = 15;
    internal const int MaxOtherPerSecond = 15;
    internal const int MaxTotalFramesPerSecond = 120;
    internal const long MaxInboundBytesPerSecond = 8L * 1024 * 1024;
    const int MaxControlPayloadBytes = 8;

    /// <summary>A picture whose receipt hasn't come for this long no longer holds up the next one.</summary>
    internal static TimeSpan ReceiptPatience = TimeSpan.FromSeconds(4);
    static readonly TimeSpan SendPatience = TimeSpan.FromSeconds(8);
    static readonly byte[] ReceiptFrame = { CallProtocol.Receipt };

    readonly SecureChannel _channel;
    readonly Task<byte[]>? _firstReceive;
    readonly object _lock = new();
    readonly Queue<byte[]> _audio = new();
    readonly SemaphoreSlim _wake = new(0, 1);
    int _signaled;
    byte[]? _pendingState;
    bool _receiptPending;
    byte[]? _video;
    bool _videoOnTheWay;
    long _videoSentAt;
    double _roundTripMs;
    int _droppedAudio;

    /// <summary>A picture from their camera (JPEG).</summary>
    public event Action<byte[]>? VideoReceived;
    /// <summary>A piece of their sound.</summary>
    public event Action<short[]>? AudioReceived;
    /// <summary>They switched their camera or microphone on or off.</summary>
    public event Action<bool, bool>? StateReceived;

    /// <param name="firstReceive">A receive already started on the channel (the callee's, while it rang); its message counts as the first.</param>
    public CallSession(SecureChannel channel, Task<byte[]>? firstReceive = null)
    {
        _channel = channel;
        _firstReceive = firstReceive;
    }

    /// <summary>Whether a picture may go now: the last one has arrived (or is long overdue) and none waits.</summary>
    public bool VideoReady
    {
        get
        {
            lock (_lock)
            {
                if (_video != null) return false;
                if (_videoOnTheWay && System.Diagnostics.Stopwatch.GetElapsedTime(_videoSentAt) > ReceiptPatience) _videoOnTheWay = false;
                return !_videoOnTheWay;
            }
        }
    }

    /// <summary>How long the last pictures took to arrive and their receipt to come back (0 before any).</summary>
    public double RoundTripMs { get { lock (_lock) return _roundTripMs; } }

    /// <summary>Pieces of our sound dropped because the connection couldn't take them in time.</summary>
    public int DroppedAudio => Volatile.Read(ref _droppedAudio);

    /// <summary>Sends a picture when <see cref="VideoReady"/>; otherwise it's dropped. False when it was dropped.</summary>
    public bool SendVideo(byte[] jpeg)
    {
        if (jpeg.Length == 0 || jpeg.Length + 1 > SecureChannel.MaxPlaintext) return false;
        var message = CallProtocol.VideoMessage(jpeg);
        lock (_lock)
        {
            if (_video != null) return false;
            if (_videoOnTheWay && System.Diagnostics.Stopwatch.GetElapsedTime(_videoSentAt) <= ReceiptPatience) return false;
            _videoOnTheWay = false;
            _video = message;
        }
        SignalWriter();
        return true;
    }

    /// <summary>Sends a piece of our sound; when the connection is behind, the oldest waiting piece makes room.</summary>
    public void SendAudio(ReadOnlySpan<short> samples)
    {
        if (samples.Length == 0) return;
        var message = CallProtocol.AudioMessage(samples);
        lock (_lock)
        {
            while (_audio.Count >= MaxQueuedAudio)
            {
                _audio.Dequeue();
                Interlocked.Increment(ref _droppedAudio);
            }
            _audio.Enqueue(message);
        }
        SignalWriter();
    }

    /// <summary>Tells them whether our camera and microphone are on (coalesced to the latest state).</summary>
    public void SendState(bool camera, bool microphone)
    {
        var message = CallProtocol.StateMessage(camera, microphone);
        lock (_lock) _pendingState = message;
        SignalWriter();
    }

    void RequestReceipt()
    {
        lock (_lock) _receiptPending = true;
        SignalWriter();
    }

    void SignalWriter()
    {
        if (Interlocked.Exchange(ref _signaled, 1) == 0)
        {
            try { _wake.Release(); } catch (SemaphoreFullException) { }
        }
    }

    /// <summary>
    /// Talks until the call ends: <see cref="CallEnd.Local"/> when <paramref name="ct"/> fired (End is said then),
    /// <see cref="CallEnd.HungUp"/> when they said End, <see cref="CallEnd.Lost"/> when the connection failed or went silent.
    /// The channel stays the caller's to dispose.
    /// </summary>
    public async Task<CallEnd> RunAsync(CancellationToken ct)
    {
        using var inner = CancellationTokenSource.CreateLinkedTokenSource(ct);
        var reader = ReadLoopAsync(inner.Token);
        var writer = WriteLoopAsync(inner.Token);
        var first = await Task.WhenAny(reader, writer).ConfigureAwait(false);
        CallEnd end = await first.ConfigureAwait(false);
        inner.Cancel();
        await Task.WhenAll(reader, writer).ConfigureAwait(false); // neither throws
        if (ct.IsCancellationRequested)
        {
            await CallProtocol.SayEndAsync(_channel).ConfigureAwait(false);
            return CallEnd.Local;
        }
        return end;
    }

    async Task<CallEnd> ReadLoopAsync(CancellationToken ct)
    {
        Task<byte[]>? pending = _firstReceive;
        long windowStart = System.Diagnostics.Stopwatch.GetTimestamp();
        int videoInWin = 0, audioInWin = 0, stateInWin = 0, receiptInWin = 0, aliveInWin = 0, otherInWin = 0, totalInWin = 0;
        long bytesInWin = 0;
        try
        {
            while (true)
            {
                using var quiet = CancellationTokenSource.CreateLinkedTokenSource(ct);
                quiet.CancelAfter(CallProtocol.Silence);
                byte[] message;
                if (pending != null)
                {
                    var first = pending;
                    pending = null;
                    message = await first.WaitAsync(quiet.Token).ConfigureAwait(false);
                }
                else message = await _channel.ReceiveAsync(quiet.Token).ConfigureAwait(false);

                long now = System.Diagnostics.Stopwatch.GetTimestamp();
                if (System.Diagnostics.Stopwatch.GetElapsedTime(windowStart, now) >= TimeSpan.FromSeconds(1))
                {
                    windowStart = now;
                    videoInWin = audioInWin = stateInWin = receiptInWin = aliveInWin = otherInWin = totalInWin = 0;
                    bytesInWin = 0;
                }
                bytesInWin += message.Length;
                if (++totalInWin > MaxTotalFramesPerSecond || bytesInWin > MaxInboundBytesPerSecond)
                {
                    Diag.Log("Call: peer exceeded inbound rate/bandwidth limits");
                    return CallEnd.Lost;
                }

                if (message.Length == 0)
                {
                    if (++otherInWin > MaxOtherPerSecond) return CallEnd.Lost;
                    continue;
                }
                switch (message[0])
                {
                    case CallProtocol.Video when message.Length > 1:
                        if (++videoInWin > MaxVideoPerSecond) return CallEnd.Lost;
                        RequestReceipt();
                        VideoReceived?.Invoke(message[1..]);
                        break;
                    case CallProtocol.Audio:
                        if (++audioInWin > MaxAudioPerSecond) return CallEnd.Lost;
                        if (CallProtocol.ReadAudio(message) is { } samples) AudioReceived?.Invoke(samples);
                        break;
                    case CallProtocol.State:
                        if (message.Length > MaxControlPayloadBytes || ++stateInWin > MaxStatePerSecond) return CallEnd.Lost;
                        if (CallProtocol.ReadState(message) is { } state) StateReceived?.Invoke(state.Camera, state.Microphone);
                        break;
                    case CallProtocol.Receipt:
                        if (message.Length > MaxControlPayloadBytes || ++receiptInWin > MaxReceiptPerSecond) return CallEnd.Lost;
                        lock (_lock)
                        {
                            if (_videoOnTheWay)
                            {
                                double took = System.Diagnostics.Stopwatch.GetElapsedTime(_videoSentAt).TotalMilliseconds;
                                _roundTripMs = _roundTripMs == 0 ? took : _roundTripMs * 0.6 + took * 0.4;
                                _videoOnTheWay = false;
                            }
                        }
                        break;
                    case CallProtocol.End:
                        if (message.Length > MaxControlPayloadBytes) return CallEnd.Lost;
                        return CallEnd.HungUp;
                    case CallProtocol.Alive:
                        if (message.Length > MaxControlPayloadBytes || ++aliveInWin > MaxAlivePerSecond) return CallEnd.Lost;
                        break;
                    default:
                        if (++otherInWin > MaxOtherPerSecond) return CallEnd.Lost;
                        break;
                }
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { return CallEnd.Local; }
        catch (Exception ex) when (ex is OperationCanceledException or IOException or ObjectDisposedException or InvalidDataException
                                   or CryptographicException or System.Net.Sockets.SocketException)
        {
            return CallEnd.Lost; // silence, or the connection failed
        }
        catch (Exception ex)
        {
            // An event handler that threw must not leave the call hanging with nobody reading.
            Diag.Log("Call: " + ex.Message);
            return CallEnd.Lost;
        }
    }

    async Task<CallEnd> WriteLoopAsync(CancellationToken ct)
    {
        long lastSent = System.Diagnostics.Stopwatch.GetTimestamp();
        try
        {
            while (true)
            {
                await _wake.WaitAsync(CallProtocol.AliveEvery, ct).ConfigureAwait(false);
                while (true)
                {
                    Interlocked.Exchange(ref _signaled, 0);
                    bool sentAny = false;
                    while (Next() is { } message)
                    {
                        sentAny = true;
                        await SendAsync(message, ct).ConfigureAwait(false);
                        lastSent = System.Diagnostics.Stopwatch.GetTimestamp();
                    }
                    if (!sentAny || Volatile.Read(ref _signaled) == 0) break;
                }
                if (System.Diagnostics.Stopwatch.GetElapsedTime(lastSent) >= CallProtocol.AliveEvery)
                {
                    await SendAsync(new[] { CallProtocol.Alive }, ct).ConfigureAwait(false);
                    lastSent = System.Diagnostics.Stopwatch.GetTimestamp();
                }
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { return CallEnd.Local; }
        catch (Exception ex) when (ex is OperationCanceledException or IOException or ObjectDisposedException
                                   or System.Net.Sockets.SocketException)
        {
            return CallEnd.Lost;
        }
    }

    async Task SendAsync(byte[] message, CancellationToken ct)
    {
        using var patience = CancellationTokenSource.CreateLinkedTokenSource(ct);
        patience.CancelAfter(SendPatience);
        await _channel.SendAsync(message, patience.Token).ConfigureAwait(false);
    }

    /// <summary>Control first (coalesced state &amp; receipt), then sound, then the picture.</summary>
    byte[]? Next()
    {
        lock (_lock)
        {
            if (_pendingState is { } state) { _pendingState = null; return state; }
            if (_receiptPending) { _receiptPending = false; return ReceiptFrame; }
            if (_audio.Count > 0) return _audio.Dequeue();
            if (_video is { } video)
            {
                _video = null;
                _videoOnTheWay = true;
                _videoSentAt = System.Diagnostics.Stopwatch.GetTimestamp();
                return video;
            }
            return null;
        }
    }
}

/// <summary>Collects the microphone's samples, as the system hands them over, into pieces of <see cref="CallProtocol.ChunkSamples"/>.</summary>
public sealed class AudioChunker
{
    readonly short[] _chunk = new short[CallProtocol.ChunkSamples];
    int _filled;

    /// <summary>Adds samples; <paramref name="chunk"/> gets each piece as it is full (the span is only valid during the call).</summary>
    public void Add(ReadOnlySpan<short> samples, Action<ReadOnlySpan<short>> chunk)
    {
        while (samples.Length > 0)
        {
            int take = Math.Min(samples.Length, _chunk.Length - _filled);
            samples[..take].CopyTo(_chunk.AsSpan(_filled));
            _filled += take;
            samples = samples[take..];
            if (_filled < _chunk.Length) continue;
            chunk(_chunk);
            _filled = 0;
        }
    }

    public void Clear() => _filled = 0;
}

/// <summary>
/// Keeps their sound on time: a short cushion of silence when the speakers ran dry (so the next pieces don't stutter),
/// and pieces dropped when too much waits to be played (so the call doesn't fall further and further behind).
/// </summary>
public static class CallPlayout
{
    /// <summary>The cushion that goes in front of sound when nothing was left to play.</summary>
    public const int CushionMs = 60;
    /// <summary>With more than this waiting to be played, new sound is dropped.</summary>
    public const int MaxBufferedMs = 240;

    /// <summary>For a piece of <paramref name="pieceMs"/> while <paramref name="bufferedMs"/> wait to be played: the silence to put first, or that it's dropped.</summary>
    public static (int SilenceMs, bool Drop) Plan(int bufferedMs, int pieceMs)
    {
        if (bufferedMs + pieceMs > MaxBufferedMs) return (0, true);
        if (bufferedMs <= 0) return (CushionMs, false);
        return (0, false);
    }

    /// <summary>Samples in <paramref name="ms"/> of sound at the call's rate.</summary>
    public static int Samples(int ms) => CallProtocol.SampleRate / 1000 * ms;

    /// <summary>The length of <paramref name="samples"/> samples in milliseconds.</summary>
    public static int Milliseconds(int samples) => samples * 1000 / CallProtocol.SampleRate;
}

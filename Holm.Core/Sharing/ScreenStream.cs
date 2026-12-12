using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

// Streaming your screen to friends. The streamer leaves each friend a sealed "stream" note with a fresh secret, as for
// files; both notches meet on the transit relay with it and talk over a SecureChannel. The viewer says Watch (or No),
// then the streamer sends JPEG frames as they come, a sign of life while the screen doesn't change, and End when it
// stops. Each viewer has a channel of their own; a viewer that is still busy with one frame skips the next, so a slow
// connection gets fewer frames instead of falling behind.
//
// Paced viewers (Holm 1.12 and later) say so with a second byte after Watch; the streamer then asks for a receipt
// (Paced) and the viewer answers each frame with Ack once it's shown. A frame "sent" into the socket was only in this
// PC's buffers: the relay and the routers on the way could still hold seconds of earlier frames. Waiting for the receipt
// keeps one frame on the way per viewer, and how long it took sets the next frames' quality. Older Holm on either side
// ignores the extra bytes and gets the old behaviour.

public static class StreamProtocol
{
    public const byte Watch = (byte)'W', No = (byte)'N', Frame = (byte)'F', Alive = (byte)'K', End = (byte)'E';
    /// <summary>After Watch: this viewer sends receipts. From the streamer: send them. The viewer's receipt for a frame.</summary>
    public const byte Receipts = (byte)'R', Paced = (byte)'P', Ack = (byte)'A';

    /// <summary>The JPEG quality streams start at, and the range it moves in with the connection.</summary>
    public const int StartQuality = 60, MinQuality = 30, MaxQuality = 75;

    /// <summary>
    /// The next frames' JPEG quality, from how long the last frame took to reach the slowest viewer and come back: lower
    /// when it took long, higher again when there's room. Between <see cref="MinQuality"/> and <see cref="MaxQuality"/>.
    /// </summary>
    /// <remarks>0 means no receipts to go by (older Holm watching, or none yet): the quality stays where it is.</remarks>
    public static int NextQuality(int quality, double roundTripMs)
        => roundTripMs <= 0 ? Math.Clamp(quality, MinQuality, MaxQuality) : Math.Clamp(roundTripMs > 700 ? quality - 10 : roundTripMs > 400 ? quality - 4 : roundTripMs < 200 ? quality + 3 : quality, MinQuality, MaxQuality);

    /// <summary>The size a screen is sent at: within <paramref name="max"/> on both sides, the same shape, never larger.</summary>
    public static (int Width, int Height) FitWithin(int width, int height, int max)
    {
        double scale = Math.Min(1.0, max / (double)Math.Max(width, height));
        return (Math.Max(1, (int)Math.Round(width * scale)), Math.Max(1, (int)Math.Round(height * scale)));
    }

    /// <summary>Without a frame or a sign of life for this long, the stream is gone.</summary>
    public static readonly TimeSpan Silence = TimeSpan.FromSeconds(20);
    /// <summary>A sign of life goes out when the screen hasn't changed for this long.</summary>
    public static readonly TimeSpan AliveEvery = TimeSpan.FromSeconds(3);

    /// <summary>Derives a deterministic 32-byte reconnect secret for attempt 1..N so both sides meet on the relay without a new invite.</summary>
    public static byte[] ReconnectSecret(byte[] originalSecret, int attempt)
    {
        byte[] label = Encoding.UTF8.GetBytes($"holm-stream-reconnect:{attempt}");
        byte[] input = new byte[originalSecret.Length + label.Length];
        originalSecret.CopyTo(input, 0);
        label.CopyTo(input, originalSecret.Length);
        return SHA256.HashData(input);
    }

    public static byte[] FrameMessage(byte[] jpeg)
    {
        if (jpeg.Length + 1 > SecureChannel.MaxPlaintext) throw new ArgumentException("Frame too large.", nameof(jpeg));
        var message = new byte[jpeg.Length + 1];
        message[0] = Frame;
        jpeg.CopyTo(message, 1);
        return message;
    }

    /// <summary>Hard per-second inbound caps protecting viewers from a flooding streamer.</summary>
    internal const int MaxWatchFramesPerSecond = 45;
    internal const int MaxWatchControlPerSecond = 20;
    internal const int MaxWatchControlBytes = 16;
    internal const long MaxWatchBytesPerSecond = 24L * 1024 * 1024;

    /// <summary>
    /// The viewer's side: says it watches, then hands each frame to <paramref name="frame"/> until the streamer ends,
    /// goes silent or <paramref name="ct"/> fires. True if the streamer said End.
    /// </summary>
    public static async Task<bool> WatchAsync(SecureChannel channel, Action<byte[]> frame, CancellationToken ct)
    {
        await channel.SendAsync(new[] { Watch, Receipts }, ct).ConfigureAwait(false);
        bool paced = false;
        long windowStart = System.Diagnostics.Stopwatch.GetTimestamp();
        int framesInWindow = 0, controlInWindow = 0;
        long bytesInWindow = 0;
        while (true)
        {
            using var quiet = CancellationTokenSource.CreateLinkedTokenSource(ct);
            quiet.CancelAfter(Silence);
            byte[] message;
            try { message = await channel.ReceiveAsync(quiet.Token).ConfigureAwait(false); }
            catch (OperationCanceledException) when (ct.IsCancellationRequested)
            {
                await SendCleanEndAsync(channel).ConfigureAwait(false);
                throw;
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested) { return false; } // silence

            long now = System.Diagnostics.Stopwatch.GetTimestamp();
            if (System.Diagnostics.Stopwatch.GetElapsedTime(windowStart, now) >= TimeSpan.FromSeconds(1))
            {
                windowStart = now;
                framesInWindow = 0;
                controlInWindow = 0;
                bytesInWindow = 0;
            }
            bytesInWindow += message.Length;
            if (bytesInWindow > MaxWatchBytesPerSecond)
                throw new InvalidDataException("Stream peer exceeded bandwidth limits.");

            if (message.Length == 0)
            {
                if (++controlInWindow > MaxWatchControlPerSecond)
                    throw new InvalidDataException("Stream peer exceeded control rate limits.");
                continue;
            }
            switch (message[0])
            {
                case Frame when message.Length > 1:
                    if (++framesInWindow > MaxWatchFramesPerSecond)
                        throw new InvalidDataException("Stream peer exceeded frame rate limits.");
                    frame(message[1..]);
                    if (paced)
                    {
                        try { await channel.SendAsync(new[] { Ack }, ct).ConfigureAwait(false); }
                        catch (OperationCanceledException) when (ct.IsCancellationRequested)
                        {
                            await SendCleanEndAsync(channel).ConfigureAwait(false);
                            throw;
                        }
                    }
                    break;
                case Paced:
                    if (message.Length > MaxWatchControlBytes || ++controlInWindow > MaxWatchControlPerSecond)
                        throw new InvalidDataException("Stream peer exceeded control limits.");
                    paced = true;
                    break;
                case End:
                    if (message.Length > MaxWatchControlBytes)
                        throw new InvalidDataException("Malformed End message.");
                    return true;
                case Alive:
                    if (message.Length > MaxWatchControlBytes || ++controlInWindow > MaxWatchControlPerSecond)
                        throw new InvalidDataException("Stream peer exceeded keepalive limits.");
                    break;
                default:
                    if (++controlInWindow > MaxWatchControlPerSecond)
                        throw new InvalidDataException("Stream peer exceeded unknown control limits.");
                    break;
            }
        }
    }

    /// <summary>Tell the streamer we closed intentionally so they don't wait to reconnect.</summary>
    static async Task SendCleanEndAsync(SecureChannel channel)
    {
        try
        {
            using var bye = new CancellationTokenSource(TimeSpan.FromMilliseconds(350));
            await channel.SendAsync(new[] { End }, bye.Token).ConfigureAwait(false);
        }
        catch { }
    }

    /// <summary>The viewer's "not now", so the streamer stops waiting.</summary>
    public static Task DeclineAsync(SecureChannel channel, CancellationToken ct) => channel.SendAsync(new[] { No }, ct);

    /// <summary>The streamer's side: waits for the viewer's answer. Watch, and whether the viewer sends receipts.</summary>
    public static async Task<(bool Watch, bool Receipts)> AnswerAsync(SecureChannel channel, CancellationToken ct)
    {
        byte[] answer = await channel.ReceiveAsync(ct).ConfigureAwait(false);
        bool watch = answer.Length > 0 && answer[0] == Watch;
        return (watch, watch && answer.Length > 1 && answer[1] == Receipts);
    }
}

/// <summary>The streamer's viewers, each with their channel; frames go to every viewer that is ready for one.</summary>
public sealed class StreamHost : IAsyncDisposable
{
    static readonly TimeSpan SendPatience = TimeSpan.FromSeconds(15);
    /// <summary>Hard cap on simultaneous stream viewers.</summary>
    public const int MaxViewers = 16;
    internal const int MaxViewerMessagesPerSecond = 45;
    internal const int MaxUnsolicitedMessagesPerSecond = 15;
    internal const int MaxViewerControlBytes = 16;

    /// <summary>How long a paced viewer may take to send a frame's receipt before it counts as gone.</summary>
    public TimeSpan ReceiptPatience { get; init; } = SendPatience;

    long _receipts;

    /// <summary>Receipts so far, from every viewer: the quality moves once per receipt, not once per captured frame.</summary>
    public long Receipts => Interlocked.Read(ref _receipts);

    sealed class Viewer
    {
        public required string Key { get; init; }
        public required string Name { get; init; }
        public required SecureChannel Channel { get; init; }
        public bool Paced { get; init; }
        /// <summary>1 once initial Paced handshake has been sent (or immediately for unpaced viewers).</summary>
        public int Ready;
        /// <summary>1 while a send task is actively writing to this viewer's channel.</summary>
        public int Sending;
        /// <summary>1 while awaiting an Ack for a sent paced frame; unsolicited Acks when 0 are ignored.</summary>
        public int AwaitingReceipt;
        /// <summary>What this viewer saw last, and when: a viewer that skipped a frame still gets the next change.</summary>
        public int LastHash;
        public DateTime LastSent = DateTime.MinValue;
        public long SentAt;
        public double RoundTripMs;
    }

    static bool IsBusy(Viewer viewer)
        => Volatile.Read(ref viewer.Ready) == 0
        || Volatile.Read(ref viewer.Sending) != 0
        || Volatile.Read(ref viewer.AwaitingReceipt) != 0;

    readonly List<Viewer> _viewers = new();
    readonly HashSet<Task> _inFlight = new();
    readonly object _lock = new();
    readonly CancellationTokenSource _stop = new();
    bool _ended;

    /// <summary>A viewer joined or left (any thread).</summary>
    public event Action? ViewersChanged;
    /// <summary>A viewer disconnected (key, name, cleanEnd: true if viewer sent End intentionally).</summary>
    public event Action<string, string, bool>? ViewerDropped;

    public DateTime Started { get; } = DateTime.UtcNow;

    public IReadOnlyList<string> Names { get { lock (_lock) return _viewers.Select(v => v.Name).ToList(); } }

    public bool Has(string key) { lock (_lock) return _viewers.Any(v => v.Key == key); }

    /// <summary>A viewer who said Watch (and whether they send receipts). The host owns the channel from now on.</summary>
    public void Add(string key, string name, SecureChannel channel, bool paced = false)
    {
        // Its clock starts now: DropSilent mustn't take the wait for the first receipt as 0 + forever.
        var viewer = new Viewer
        {
            Key = key, Name = name, Channel = channel, Paced = paced,
            Ready = paced ? 0 : 1,
            SentAt = System.Diagnostics.Stopwatch.GetTimestamp(),
        };
        lock (_lock)
        {
            if (_ended || _viewers.Count >= MaxViewers) { channel.Dispose(); return; }
            _viewers.Add(viewer);
        }
        if (paced) _ = PaceAsync(viewer);
        ViewersChanged?.Invoke();
    }

    /// <summary>
    /// Whether any viewer can take a frame now. When none can, taking a picture of the screen (and making it a JPEG)
    /// would be for nothing.
    /// </summary>
    public bool AnyReady
    {
        get
        {
            lock (_lock) return _viewers.Count == 0 || _viewers.Any(v => !IsBusy(v));
        }
    }

    /// <summary>The longest a frame took to reach a viewer and its receipt to come back, lately (0 before any).</summary>
    public double SlowestRoundTripMs
    {
        get { lock (_lock) return _viewers.Count == 0 ? 0 : _viewers.Max(v => v.RoundTripMs); }
    }

    /// <summary>
    /// Lets go of paced viewers whose receipt is overdue: a half-open connection would otherwise count as watching for
    /// good, and keep <see cref="AnyReady"/> false. The capture loop calls it every round, picture or not.
    /// </summary>
    public void DropSilent()
    {
        Viewer[] overdue;
        lock (_lock)
            overdue = _viewers.Where(v => v.Paced && (Volatile.Read(ref v.Ready) == 0 || Volatile.Read(ref v.AwaitingReceipt) != 0)
                                          && System.Diagnostics.Stopwatch.GetElapsedTime(Interlocked.Read(ref v.SentAt)) > ReceiptPatience).ToArray();
        foreach (var viewer in overdue) Remove(viewer);
    }

    /// <summary>
    /// A new picture of the screen (from the capture thread). To each viewer ready for one: the picture, or, when it's
    /// what they saw last, a sign of life every few seconds.
    /// </summary>
    public void Publish(byte[] jpeg)
    {
        int hash = Hash(jpeg);
        byte[]? frame = null;
        Viewer[] viewers;
        lock (_lock)
        {
            if (_ended) return;
            viewers = _viewers.ToArray();
        }
        var now = DateTime.UtcNow;
        foreach (var viewer in viewers)
        {
            if (IsBusy(viewer))
            {
                continue; // still sending or awaiting receipt
            }
            bool same = hash == viewer.LastHash;
            if (same && now - viewer.LastSent < StreamProtocol.AliveEvery) continue;
            if (Interlocked.CompareExchange(ref viewer.Sending, 1, 0) != 0) continue;
            if (Volatile.Read(ref viewer.Ready) == 0 || Volatile.Read(ref viewer.AwaitingReceipt) != 0)
            {
                Interlocked.Exchange(ref viewer.Sending, 0);
                continue;
            }
            bool waitForReceipt = !same && viewer.Paced;
            if (waitForReceipt)
            {
                // Refresh SentAt before setting AwaitingReceipt so a concurrent DropSilent() after a static screen never drops a healthy viewer.
                Interlocked.Exchange(ref viewer.SentAt, System.Diagnostics.Stopwatch.GetTimestamp());
                Interlocked.Exchange(ref viewer.AwaitingReceipt, 1);
            }
            viewer.LastHash = hash;
            viewer.LastSent = now;
            var msg = same ? new[] { StreamProtocol.Alive } : frame ??= StreamProtocol.FrameMessage(jpeg);
            StartTrackedSend(viewer, msg, waitForReceipt);
        }
    }

    void StartTrackedSend(Viewer viewer, byte[] message, bool waitForReceipt)
    {
        var done = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        lock (_lock)
        {
            if (_ended)
            {
                if (waitForReceipt) Interlocked.Exchange(ref viewer.AwaitingReceipt, 0);
                Interlocked.Exchange(ref viewer.Sending, 0);
                return;
            }
            _inFlight.Add(done.Task);
        }
        _ = SendAsync(viewer, message, waitForReceipt, done);
    }

    async Task SendAsync(Viewer viewer, byte[] message, bool waitForReceipt, TaskCompletionSource done)
    {
        try
        {
            using var patience = CancellationTokenSource.CreateLinkedTokenSource(_stop.Token);
            patience.CancelAfter(SendPatience);
            Interlocked.Exchange(ref viewer.SentAt, System.Diagnostics.Stopwatch.GetTimestamp());
            await viewer.Channel.SendAsync(message, patience.Token).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException or ObjectDisposedException or InvalidOperationException or System.Net.Sockets.SocketException)
        {
            if (waitForReceipt) Interlocked.Exchange(ref viewer.AwaitingReceipt, 0);
            Remove(viewer); // they closed the window or the connection died
        }
        finally
        {
            Interlocked.Exchange(ref viewer.Sending, 0);
            lock (_lock) _inFlight.Remove(done.Task);
            done.TrySetResult();
        }
    }

    /// <summary>Asks a paced viewer for receipts, then frees it for the next frame as each one comes.</summary>
    async Task PaceAsync(Viewer viewer)
    {
        var pacedDone = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        bool tracked = false;
        try
        {
            lock (_lock)
            {
                if (_ended) return;
                _inFlight.Add(pacedDone.Task);
                tracked = true;
            }
            try
            {
                await viewer.Channel.SendAsync(new[] { StreamProtocol.Paced }, _stop.Token).ConfigureAwait(false);
            }
            finally
            {
                lock (_lock) _inFlight.Remove(pacedDone.Task);
                pacedDone.TrySetResult();
                tracked = false;
            }
            Interlocked.Exchange(ref viewer.Ready, 1);
            long windowStart = System.Diagnostics.Stopwatch.GetTimestamp();
            int inboundCount = 0, unsolicitedCount = 0;
            while (true)
            {
                byte[] message = await viewer.Channel.ReceiveAsync(_stop.Token).ConfigureAwait(false);
                long now = System.Diagnostics.Stopwatch.GetTimestamp();
                if (System.Diagnostics.Stopwatch.GetElapsedTime(windowStart, now) >= TimeSpan.FromSeconds(1))
                {
                    windowStart = now;
                    inboundCount = 0;
                    unsolicitedCount = 0;
                }
                if (message.Length > MaxViewerControlBytes || ++inboundCount > MaxViewerMessagesPerSecond)
                {
                    Remove(viewer, cleanEnd: false);
                    return;
                }
                if (message.Length == 0)
                {
                    if (++unsolicitedCount > MaxUnsolicitedMessagesPerSecond) { Remove(viewer, cleanEnd: false); return; }
                    continue;
                }
                if (message[0] == StreamProtocol.End) { Remove(viewer, cleanEnd: true); return; }
                if (message[0] != StreamProtocol.Ack)
                {
                    if (++unsolicitedCount > MaxUnsolicitedMessagesPerSecond) { Remove(viewer, cleanEnd: false); return; }
                    continue;
                }
                // Only accept an Ack when we actually sent a paced frame awaiting one; ignore and throttle unsolicited Acks.
                if (Interlocked.CompareExchange(ref viewer.AwaitingReceipt, 0, 1) != 1)
                {
                    if (++unsolicitedCount > MaxUnsolicitedMessagesPerSecond) { Remove(viewer, cleanEnd: false); return; }
                    continue;
                }
                double took = System.Diagnostics.Stopwatch.GetElapsedTime(Interlocked.Read(ref viewer.SentAt)).TotalMilliseconds;
                lock (_lock) viewer.RoundTripMs = viewer.RoundTripMs == 0 ? took : viewer.RoundTripMs * 0.6 + took * 0.4;
                Interlocked.Increment(ref _receipts);
            }
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException or ObjectDisposedException or System.Net.Sockets.SocketException
                                   or InvalidDataException or System.Security.Cryptography.CryptographicException)
        {
            if (tracked)
            {
                lock (_lock) _inFlight.Remove(pacedDone.Task);
                pacedDone.TrySetResult();
            }
            Remove(viewer, cleanEnd: false);
        }
    }

    void Remove(Viewer viewer, bool cleanEnd = false)
    {
        bool removed, ended;
        lock (_lock) { removed = _viewers.Remove(viewer); ended = _ended; }
        if (!removed) return;
        try { viewer.Channel.Dispose(); } catch (Exception) { }
        if (!ended) ViewerDropped?.Invoke(viewer.Key, viewer.Name, cleanEnd);
        ViewersChanged?.Invoke();
    }

    /// <summary>Tells every viewer the stream ended and hangs up.</summary>
    public async ValueTask DisposeAsync()
    {
        Viewer[] viewers;
        Task[] inFlight;
        lock (_lock)
        {
            if (_ended) return;
            _ended = true;
            viewers = _viewers.ToArray();
            _viewers.Clear();
            inFlight = _inFlight.ToArray();
        }
        _stop.Cancel();
        if (inFlight.Length > 0)
        {
            try { await Task.WhenAll(inFlight).WaitAsync(TimeSpan.FromSeconds(2)).ConfigureAwait(false); }
            catch (Exception) { }
        }
        foreach (var viewer in viewers)
        {
            try
            {
                using var bye = new CancellationTokenSource(TimeSpan.FromSeconds(2));
                await viewer.Channel.SendAsync(new[] { StreamProtocol.End }, bye.Token).ConfigureAwait(false);
            }
            catch (Exception) { } // gone already
            try { viewer.Channel.Dispose(); } catch (Exception) { }
        }
        _stop.Dispose();
        if (viewers.Length > 0) ViewersChanged?.Invoke();
    }

    /// <summary>A quick fingerprint: the same JPEG bytes mean the same screen.</summary>
    static int Hash(byte[] data)
    {
        var hash = new HashCode();
        hash.AddBytes(data);
        return hash.ToHashCode();
    }
}

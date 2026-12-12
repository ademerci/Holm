using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Threading;
using Holm.Platform;
using SkiaSharp;
using WinNotch;
using WinNotch.Sharing;

namespace Holm.App;

/// <summary>
/// Streaming your screen to friends, like going live in a chat app (the WPF app's MainWindow.Stream.cs): they get an
/// invitation in their notch with Watch, and a window with your screen. While you're live a red badge sits under the
/// notch with Stop. On Windows the notch, the badge and the Holm window stay out of the picture; X11 can't keep a window
/// out of a picture, so there they're blacked out in it instead, and your messages and chats don't go along either way.
/// </summary>
public sealed partial class NotchWindow
{
    const int FrameMs = 42; // up to 24 pictures a second; a slow connection gets fewer
    const int MaxStreamReconnects = 5;
    /// <summary>The longer side of a streamed picture, as in the WPF app: text stays readable, a public relay copes.</summary>
    const int StreamMaxSide = 1280;

    StreamHost? _stream;
    CancellationTokenSource? _captureStop;
    StreamBadge? _badge;
    DateTime _streamStarted;
    readonly HashSet<string> _streamInvites = new();
    readonly Dictionary<string, (Friend Friend, byte[] Secret, int Attempt)> _streamSessions = new();
    readonly HashSet<string> _streamReconnecting = new();
    /// <summary>The invitation waiting for Watch, and our side's connection to the relay, made at once (so the streamer sees that it arrived).</summary>
    (Friend Friend, byte[] Secret, Task<Stream> Link, CancellationTokenSource LinkCts)? _streamOffer;
    DispatcherTimer? _offerTimeout;
    /// <summary>Short debounce only after clicking Not now (never after closing a stream).</summary>
    readonly Dictionary<string, DateTime> _streamQuietUntil = new();
    static readonly TimeSpan StreamQuiet = TimeSpan.FromSeconds(5);
    /// <summary>Where Holm's own windows are in the streamed area, in its pixels, where the system can't hide them; read by the capture thread.</summary>
    volatile PixelRect[] _streamMask = Array.Empty<PixelRect>();
    bool _hiddenFromCapture;
    /// <summary>Where the system can't leave Holm out, follows its windows (the notch grows and shrinks) while live.</summary>
    DispatcherTimer? _maskTick;

    /// <summary>Caps concurrent outbound relay decline tasks across files, streams, and calls.</summary>
    readonly SemaphoreSlim _declineSlots = new(2, 2);
    static readonly TimeSpan DeclineTimeout = TimeSpan.FromSeconds(5);

    void InitStreaming()
    {
        _friends.StreamOffered += OnStreamOffered;
#if DEBUG
        if (Environment.GetEnvironmentVariable("HOLM_DEV_STREAM") == "1")
            Dispatcher.UIThread.Post(() => _ = StreamToSelfAsync(), DispatcherPriority.Background);
#endif
    }

#if DEBUG
    /// <summary>
    /// A debug aid (HOLM_DEV_STREAM=1): streams this screen to a viewer window of this same Holm over a loopback
    /// connection instead of the relay, through the same protocol, encryption, capture and windows as a friend's stream.
    /// </summary>
    async Task StreamToSelfAsync()
    {
        Diag.Enabled = true;
        await Task.Delay(2000);
        var listener = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
        listener.Start();
        var accept = listener.AcceptTcpClientAsync();
        var client = new System.Net.Sockets.TcpClient();
        await client.ConnectAsync(System.Net.IPAddress.Loopback, ((System.Net.IPEndPoint)listener.LocalEndpoint).Port);
        var served = await accept;
        listener.Stop();
        byte[] key = ShareCode.Key(ShareCode.NewSecret());
        var hostChannel = new SecureChannel(served.GetStream(), key, initiator: true);
        var viewerChannel = new SecureChannel(client.GetStream(), key, initiator: false);
        System.Security.Cryptography.CryptographicOperations.ZeroMemory(key);
        var viewer = new StreamViewerWindow("Me", (Initials("Me"), RedBrush));
        viewer.Show();
        var watching = Task.Run(() => StreamProtocol.WatchAsync(viewerChannel, viewer.ShowFrame, viewer.Stopped));
        var (watch, paced) = await StreamProtocol.AnswerAsync(hostChannel, CancellationToken.None);
        _streamInvites.Add("self"); // as while a friend's invitation is out: going live waits for them
        bool live = watch && GoLive();
        _streamInvites.Remove("self");
        if (!live) { Diag.Log("Stream to self: couldn't go live"); return; }
        _stream!.Add("self", "Me", hostChannel, paced);
        try { viewer.Ended(await watching ? L10n.T("Me stopped streaming") : L10n.T("The stream stopped")); }
        catch (Exception ex) { Diag.Log("Stream to self: " + ex.Message); }
    }
#endif

    /// <summary>Who's watching us, for our activity; null when we're not live.</summary>
    string? StreamingTo() => _stream?.Names is { Count: > 0 } names ? "to " + string.Join(", ", names) : null;

    bool Streaming => _stream != null;

    // ───────────── going live ─────────────

    /// <summary>
    /// Invites a friend to watch our screen; we go live once they click Watch. While we wait, the notch says so (with
    /// Cancel), and every way it can end says what happened, with an error code when it failed.
    /// </summary>
    async void StreamTo(Friend friend)
    {
        if (!_settings.Beam) { ShowPeek("", L10n.T("Turn on Beam to stream"), "", null); return; }
        if (_stream?.Has(friend.Key) == true) { ShowPeek("", L10n.Format("{0} is watching already", friend.Name), "", null); return; }
        if (_busy) { ShowPeek("", L10n.T("Busy with another transfer"), L10n.T("Try again in a moment"), null); return; }
        if (!_streamInvites.Add(friend.Key)) return; // asking already
        var cts = BeginTask();
        var face = (FaceText(friend), FaceBrush(friend));
        ShowTask(face.Item1, face.Item2, L10n.Format("Asking {0} to watch…", friend.Name), L10n.T("Sending the invitation"), null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
        try
        {
            byte[] secret = ShareCode.NewSecret();
            using var wait = CancellationTokenSource.CreateLinkedTokenSource(cts.Token);
            wait.CancelAfter(FriendsService.StreamPatience + TimeSpan.FromSeconds(10));
            await _friends.InviteToStreamAsync(friend, secret, wait.Token);
            ShowTask(face.Item1, face.Item2, L10n.Format("Waiting for {0}…", friend.Name), L10n.T("Invitation sent · their notch shows Watch"), null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
            var (host, port) = RelayEndpoint();
            var link = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), FriendsService.StreamPatience, wait.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(link, key, initiator: true); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            ShowTask(face.Item1, face.Item2, L10n.Format("{0}'s notch is open", friend.Name), L10n.T("Waiting for them to click Watch…"), null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
            bool watching, paced;
            try { (watching, paced) = await StreamProtocol.AnswerAsync(channel, wait.Token); }
            catch { channel.Dispose(); throw; }
            if (!watching)
            {
                channel.Dispose();
                EndTask(face.Item1, face.Item2, L10n.Format("{0} can't watch now", friend.Name), L10n.T("They clicked Not now, or are busy"), textIcon: true);
                return;
            }
            if (!GoLive())
            {
                channel.Dispose();
                EndTask("", RedBrush, L10n.T("Couldn't read the screen"), L10n.Format("Error {0} · the screen couldn't be captured", ErrorCodes.ScreenCapture));
                return;
            }
            _streamQuietUntil.Remove(friend.Key);
            _streamSessions[friend.Key] = (friend, secret, 0);
            _stream!.Add(friend.Key, friend.Name, channel, paced);
            EndTask("\uE93E", RedBrush, L10n.T("You're live"), L10n.Format("{0} is watching your screen · Stop in the red badge", friend.Name));
        }
        catch (OperationCanceledException) when (cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, L10n.T("Cancelled"), "");
        }
        catch (OperationCanceledException)
        {
            EndTask(face.Item1, face.Item2, L10n.Format("{0} didn't answer", friend.Name),
                    L10n.Format("Error {0} · offline, Holm closed, or the invitation didn't reach them", ErrorCodes.PartnerNoShow), textIcon: true);
            _taskHide.Interval = TimeSpan.FromSeconds(10);
            _taskHide.Start();
        }
        catch (Exception ex) when (ex is IOException or System.Net.Sockets.SocketException or InvalidDataException or System.Security.Cryptography.CryptographicException or System.Net.Http.HttpRequestException)
        {
            Diag.Log($"Stream invitation: {ErrorCodes.Of(ex).Code}: {ex}");
            EndTask("", RedBrush, L10n.Format("Couldn't stream to {0}", friend.Name), DescribeError(ex));
            _taskHide.Interval = TimeSpan.FromSeconds(10);
            _taskHide.Start();
        }
        finally
        {
            if (_taskCts == cts && _busy) _busy = false;
            _streamInvites.Remove(friend.Key);
            if (_stream != null && _stream.Names.Count == 0 && _streamInvites.Count == 0 && _streamReconnecting.Count == 0) StopStreaming();
        }
    }

    /// <summary>Starts taking pictures of the notch's screen, with the badge, unless we're live already. False when the screen can't be read.</summary>
    bool GoLive()
    {
        if (_stream != null) return true;
        if (ChosenScreen() is not { } screen) return false;
        var area = screen.Bounds;
        var (width, height) = StreamProtocol.FitWithin(Math.Max(1, area.Width), Math.Max(1, area.Height), StreamMaxSide);
        if (_screen.OpenGrabber(area.X, area.Y, area.Width, area.Height, width, height) is not { } grabber) return false;

        var host = _stream = new StreamHost();
        host.ViewersChanged += () => Dispatcher.UIThread.Post(OnViewersChanged);
        host.ViewerDropped += (key, name, cleanEnd) => Dispatcher.UIThread.Post(() => OnViewerDropped(key, name, cleanEnd));
        _streamStarted = DateTime.UtcNow;
        var stop = _captureStop = new CancellationTokenSource();
        // Capturing never waits for the network.
        var thread = new Thread(() => CaptureLoop(host, grabber, area, width / (double)Math.Max(1, area.Width), stop.Token)) { IsBackground = true, Name = "Holm stream capture" };
        thread.Start();

        _badge = new StreamBadge(StopStreaming);
        _badge.Opened += (_, _) => { PlaceBadge(); KeepOutOfStream(); };
        _badge.Show();
        KeepOutOfStream();
        OnViewersChanged();
        Achieve(AchievementBook.Streams);
        Diag.Log("Streaming started");
        return true;
    }

    /// <summary>
    /// Your messages and chats stay out of the picture: the notch, the badge and the Holm window are left out where the
    /// system can (Windows); elsewhere the capture thread blacks out where they are.
    /// </summary>
    void KeepOutOfStream()
    {
        if (_stream == null) return;
        bool hidden = true;
        foreach (var window in HolmWindows())
            if (window.TryGetPlatformHandle()?.Handle is { } handle) hidden &= _screen.HideFromCapture(handle, true);
        _hiddenFromCapture = hidden;
        UpdateStreamMask();
        if (!hidden && _maskTick == null)
        {
            _maskTick = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
            _maskTick.Tick += (_, _) => UpdateStreamMask();
            _maskTick.Start();
        }
    }

    IEnumerable<Window> HolmWindows()
    {
        yield return this;
        if (_badge != null) yield return _badge;
        if (_settingsWindow != null) yield return _settingsWindow;
    }

    /// <summary>Where Holm's windows are now, for the capture thread (nothing where the system hides them itself).</summary>
    void UpdateStreamMask()
    {
        if (_stream == null || _hiddenFromCapture) { _streamMask = Array.Empty<PixelRect>(); return; }
        var rects = new List<PixelRect>();
        foreach (var window in HolmWindows().Where(w => w.IsVisible))
        {
            // The notch's window is bigger than the notch (room for it to open): only the notch itself, a little wider.
            var rect = window == this && _island.TranslatePoint(new Point(0, 0), this) is { } at
                ? new Rect(at, _island.Bounds.Size).Inflate(8)
                : new Rect(window.Bounds.Size);
            rects.Add(new PixelRect(window.Position + PixelPoint.FromPoint(rect.Position, window.RenderScaling), PixelSize.FromSize(rect.Size, window.RenderScaling)));
        }
        _streamMask = rects.ToArray();
    }

    void CaptureLoop(StreamHost host, IScreenGrabber grabber, PixelRect area, double scale, CancellationToken stop)
    {
        var clock = Stopwatch.StartNew();
        int quality = StreamProtocol.StartQuality;
        long receipts = 0;
        using (grabber)
        {
            while (!stop.IsCancellationRequested)
            {
                long start = clock.ElapsedMilliseconds;
                try
                {
                    host.DropSilent();
                    if (host.Receipts != receipts)
                    {
                        receipts = host.Receipts;
                        quality = StreamProtocol.NextQuality(quality, host.SlowestRoundTripMs);
                    }
                    // No viewer can take a frame yet: a picture now would only be thrown away.
                    if (host.AnyReady && grabber.Grab() is { } picture)
                    {
                        BlackOut(picture, _streamMask, area, scale);
                        byte[] jpeg = Jpeg(picture, quality);
                        if (jpeg.Length < SecureChannel.MaxPlaintext) host.Publish(jpeg);
                        else quality = StreamProtocol.MinQuality; // a very busy screen: smaller pictures from now on
                    }
                }
                catch (Exception ex) { Diag.Log("Stream capture: " + ex.Message); }
                int wait = FrameMs - (int)(clock.ElapsedMilliseconds - start);
                if (wait > 0) stop.WaitHandle.WaitOne(wait);
            }
        }
    }

    /// <summary>Paints Holm's own windows black in a picture of <paramref name="area"/> taken at <paramref name="scale"/>.</summary>
    static void BlackOut(ScreenImage picture, PixelRect[] windows, PixelRect area, double scale)
    {
        foreach (var window in windows)
        {
            var over = window.Intersect(area);
            if (over.Width <= 0 || over.Height <= 0) continue;
            int left = (int)Math.Floor((over.X - area.X) * scale), top = (int)Math.Floor((over.Y - area.Y) * scale);
            int right = Math.Min(picture.Width, (int)Math.Ceiling((over.Right - area.X) * scale));
            int bottom = Math.Min(picture.Height, (int)Math.Ceiling((over.Bottom - area.Y) * scale));
            for (int y = Math.Max(0, top); y < bottom; y++)
            {
                var row = picture.Bgra.AsSpan((y * picture.Width + Math.Max(0, left)) * 4, (right - Math.Max(0, left)) * 4);
                for (int i = 0; i < row.Length; i += 4) { row[i] = 0; row[i + 1] = 0; row[i + 2] = 0; }
            }
        }
    }

    static byte[] Jpeg(ScreenImage picture, int quality)
    {
        var info = new SKImageInfo(picture.Width, picture.Height, SKColorType.Bgra8888, SKAlphaType.Opaque);
        using var image = SKImage.FromPixelCopy(info, picture.Bgra);
        using var data = image.Encode(SKEncodedImageFormat.Jpeg, Math.Clamp(quality, 1, 100));
        return data.ToArray();
    }

    void OnViewerDropped(string key, string name, bool cleanEnd)
    {
        if (cleanEnd || _stream == null || !_streamSessions.TryGetValue(key, out var session))
        {
            _streamSessions.Remove(key);
            return;
        }
        if (!_streamReconnecting.Add(key)) return;
        OnViewersChanged();
        _ = ReconnectViewerAsync(key, session.Friend, session.Secret, session.Attempt);
    }

    async Task ReconnectViewerAsync(string key, Friend friend, byte[] originalSecret, int startAttempt)
    {
        try
        {
            var stop = _captureStop?.Token ?? CancellationToken.None;
            for (int attempt = startAttempt + 1; attempt <= MaxStreamReconnects && _stream != null && !stop.IsCancellationRequested; attempt++)
            {
                Diag.Log($"Stream: reconnecting {friend.Name} (attempt {attempt}/{MaxStreamReconnects})");
                try
                {
                    byte[] nextSecret = StreamProtocol.ReconnectSecret(originalSecret, attempt);
                    var (host, port) = RelayEndpoint();
                    using var wait = CancellationTokenSource.CreateLinkedTokenSource(stop);
                    wait.CancelAfter(TimeSpan.FromSeconds(15));
                    var link = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(nextSecret), TimeSpan.FromSeconds(12), wait.Token);
                    byte[] nextKey = ShareCode.Key(nextSecret);
                    SecureChannel channel;
                    try { channel = new SecureChannel(link, nextKey, initiator: true); }
                    finally
                    {
                        System.Security.Cryptography.CryptographicOperations.ZeroMemory(nextKey);
                        System.Security.Cryptography.CryptographicOperations.ZeroMemory(nextSecret);
                    }
                    bool watching, paced;
                    try { (watching, paced) = await StreamProtocol.AnswerAsync(channel, wait.Token); }
                    catch { channel.Dispose(); throw; }
                    if (watching && _stream != null)
                    {
                        _streamSessions[key] = (friend, originalSecret, attempt);
                        _stream.Add(key, friend.Name, channel, paced);
                        Diag.Log($"Stream: reconnected {friend.Name}");
                        return;
                    }
                    channel.Dispose();
                    if (!watching) break;
                }
                catch (OperationCanceledException) when (stop.IsCancellationRequested) { return; }
                catch (Exception ex) { Diag.Log($"Stream reconnect attempt {attempt} failed: {ex.Message}"); }
                await Task.Delay(1000, stop);
            }
            _streamSessions.Remove(key);
        }
        catch (OperationCanceledException) { }
        finally
        {
            _streamReconnecting.Remove(key);
            OnViewersChanged();
        }
    }

    void OnViewersChanged()
    {
        if (_stream == null) return;
        var names = _stream.Names;
        if (names.Count == 0 && _streamInvites.Count == 0 && _streamReconnecting.Count == 0)
        {
            StopStreaming();
            return;
        }
        _badge?.ShowViewers(names, reconnecting: _streamReconnecting.Count > 0);
        PlaceBadge();
    }

    /// <summary>Under the notch, in the middle of its screen.</summary>
    void PlaceBadge()
    {
        if (_badge == null) return;
        double scaling = RenderScaling;
        double badgeWidth = _badge.Bounds.Width * _badge.RenderScaling;
        _badge.Position = new PixelPoint((int)(Position.X + (Bounds.Width * scaling - badgeWidth) / 2), (int)(Position.Y + 40 * scaling));
        UpdateStreamMask();
    }

    void StopStreaming()
    {
        if (_stream is not { } host) return;
        _stream = null;
        _streamSessions.Clear();
        _streamReconnecting.Clear();
        _captureStop?.Cancel();
        _captureStop = null;
        _streamMask = Array.Empty<PixelRect>();
        _maskTick?.Stop();
        _maskTick = null;
        _ = host.DisposeAsync().AsTask();
        long minutes = (long)(DateTime.UtcNow - _streamStarted).TotalMinutes;
        if (minutes > 0) Achieve(AchievementBook.StreamMinutes, minutes);
        foreach (var window in HolmWindows())
            if (window.TryGetPlatformHandle()?.Handle is { } handle) _screen.HideFromCapture(handle, false);
        _badge?.Close();
        _badge = null;
        ShowPeek("", L10n.T("Stream ended"), "", null);
        Diag.Log("Streaming stopped");
    }

    // ───────────── watching ─────────────

    void OnStreamOffered(Friend friend, byte[] secret)
    {
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        if (_friends.Guard.IsOfferInCooldown(friend.Key, now))
        {
            Diag.Log($"Stream: {friend.Name} is in offer cooldown, ignoring silently");
            return;
        }
        if (_busy || _installingUpdate || _hiddenForFullscreen || HiddenByChoice || !_settings.Beam)
        {
            Diag.Log("Declining a stream: busy");
            _ = DeclineStreamAsync(secret);
            return;
        }
        if (_streamQuietUntil.TryGetValue(friend.Key, out var quiet) && DateTime.UtcNow < quiet)
        {
            Diag.Log($"Stream: {friend.Name} invites again, ignored quietly");
            return;
        }
        if (_streamOffer is { } earlier)
        {
            _ = DeclineStreamAsync(earlier.Secret, earlier.Link, earlier.LinkCts); // one at a time
            if (earlier.Friend.Key == friend.Key) Diag.Log($"Stream: {friend.Name} invites again while asked; the newest one counts");
        }
        // Connect to the relay right away with a bounded pre-offer timeout so silent senders can't stall resources.
        var linkCts = new CancellationTokenSource(TimeSpan.FromSeconds(25));
        var (relayHost, relayPort) = RelayEndpoint();
        var link = RelayLink.ConnectWithRetryAsync(relayHost, relayPort, ShareCode.RelayToken(secret), TimeSpan.FromSeconds(25), linkCts.Token);
        Diag.Log($"Stream: {friend.Name} invites us to watch; meeting them on the relay");
        _streamOffer = (friend, secret, link, linkCts);
        ShowTask(FaceText(friend), FaceBrush(friend), L10n.Format("{0} is streaming", friend.Name), L10n.T("Watch their screen?"), null,
                 (L10n.T("Watch"), () => AnswerStream(watch: true)), (L10n.T("Not now"), () => AnswerStream(watch: false)), textIcon: true);
        _taskHide.Stop(); // it waits for an answer
        if (_offerTimeout == null)
        {
            _offerTimeout = new DispatcherTimer { Interval = TimeSpan.FromSeconds(45) };
            _offerTimeout.Tick += (_, _) => { _offerTimeout.Stop(); if (_streamOffer != null) AnswerStream(watch: false); };
        }
        _offerTimeout.Stop();
        _offerTimeout.Start();
    }

    void AnswerStream(bool watch)
    {
        _offerTimeout?.Stop();
        if (_streamOffer is not { } offer) return;
        _streamOffer = null;
        HideTask();
        Diag.Log(watch ? $"Stream: watching {offer.Friend.Name}" : $"Stream: not watching {offer.Friend.Name}");
        if (watch)
        {
            _streamQuietUntil.Remove(offer.Friend.Key);
            _ = WatchStreamAsync(offer.Friend, offer.Secret, offer.Link, offer.LinkCts);
        }
        else
        {
            _streamQuietUntil[offer.Friend.Key] = DateTime.UtcNow + StreamQuiet;
            _friends.Guard.RecordOfferDeclined(offer.Friend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds());
            _ = DeclineStreamAsync(offer.Secret, offer.Link, offer.LinkCts);
        }
    }

    async Task WatchStreamAsync(Friend friend, byte[] secret, Task<Stream> link, CancellationTokenSource linkCts)
    {
        var viewer = new StreamViewerWindow(friend.Name, (FaceText(friend), FaceBrush(friend)));
        viewer.Show();
        viewer.Activate();
        bool counted = false;
        int attempt = 0;
        Task<Stream>? nextLink = link;
        bool initialLinkConsumed = false;
        byte[] currentSecret = secret;
        Exception? lastError = null;
        try
        {
            while (!viewer.Stopped.IsCancellationRequested)
            {
                try
                {
                    Stream stream;
                    if (nextLink != null)
                    {
                        var pending = nextLink;
                        nextLink = null;
                        stream = await pending.WaitAsync(viewer.Stopped);
                        initialLinkConsumed = true;
                    }
                    else
                    {
                        var (host, port) = RelayEndpoint();
                        using var wait = CancellationTokenSource.CreateLinkedTokenSource(viewer.Stopped);
                        wait.CancelAfter(TimeSpan.FromSeconds(15));
                        stream = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(currentSecret), TimeSpan.FromSeconds(12), wait.Token);
                    }
                    byte[] channelKey = ShareCode.Key(currentSecret);
                    SecureChannel channel;
                    try { channel = new SecureChannel(stream, channelKey, initiator: false); }
                    finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(channelKey); }
                    await using (channel)
                    {
                        bool ended = await StreamProtocol.WatchAsync(channel, frame =>
                        {
                            viewer.ShowFrame(frame);
                            if (counted) return;
                            counted = true;
                            Dispatcher.UIThread.Post(() => Achieve(AchievementBook.Watched));
                        }, viewer.Stopped);
                        if (ended)
                        {
                            viewer.Ended(L10n.Format("{0} stopped streaming", friend.Name));
                            return;
                        }
                    }
                    lastError = null;
                }
                catch (OperationCanceledException) when (viewer.Stopped.IsCancellationRequested) { return; }
                catch (InvalidDataException ex)
                {
                    Diag.Log($"Stream aborted due to protocol violation from {friend.Name}: {ex.Message}");
                    viewer.Ended(L10n.Format("Stopped watching {0}'s stream", friend.Name));
                    return;
                }
                catch (Exception ex) when (ex is OperationCanceledException or IOException or System.Net.Sockets.SocketException or System.Security.Cryptography.CryptographicException)
                {
                    lastError = ex;
                    Diag.Log($"Stream connection lost ({attempt}): {ErrorCodes.Of(ex).Code}: {ex.Message}");
                }

                attempt++;
                if (attempt > MaxStreamReconnects || viewer.Stopped.IsCancellationRequested)
                {
                    if (!viewer.Stopped.IsCancellationRequested)
                    {
                        string msg = lastError != null
                            ? L10n.Format("Lost connection to {0}'s stream · {1}", friend.Name, DescribeError(lastError))
                            : L10n.Format("Lost connection to {0}'s stream", friend.Name);
                        viewer.Ended(msg);
                    }
                    return;
                }
                viewer.Reconnecting(L10n.Format("Connection lost · Reconnecting to {0} ({1}/{2})…", friend.Name, attempt, MaxStreamReconnects));
                currentSecret = StreamProtocol.ReconnectSecret(secret, attempt);
                await Task.Delay(1000, viewer.Stopped);
            }
        }
        catch (OperationCanceledException) when (viewer.Stopped.IsCancellationRequested) { } // closed the window
        finally
        {
            if (!initialLinkConsumed) CancelAndDisposeLink(link, linkCts);
            else linkCts.Dispose();
            // Never lock out the friend after closing a stream.
            _streamQuietUntil.Remove(friend.Key);
        }
    }

    /// <summary>Says no on the relay: over <paramref name="link"/> when we went there already, else by meeting them now.</summary>
    async Task DeclineStreamAsync(byte[] secret, Task<Stream>? link = null, CancellationTokenSource? linkCts = null)
    {
        if (!_declineSlots.Wait(0))
        {
            if (link != null) CancelAndDisposeLink(link, linkCts);
            else linkCts?.Dispose();
            return;
        }
        bool consumed = false;
        try
        {
            using var cts = new CancellationTokenSource(DeclineTimeout);
            var (host, port) = RelayEndpoint();
            Stream stream;
            if (link != null)
            {
                stream = await link.WaitAsync(cts.Token);
                consumed = true;
            }
            else
            {
                stream = await RelayLink.ConnectAsync(host, port, ShareCode.RelayToken(secret), cts.Token);
            }
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            await using (channel)
                await StreamProtocol.DeclineAsync(channel, cts.Token);
        }
        catch (Exception ex) { Diag.Log("Couldn't decline a stream: " + ex.Message); }
        finally
        {
            if (link != null && !consumed) CancelAndDisposeLink(link, linkCts);
            else linkCts?.Dispose();
            _declineSlots.Release();
        }
    }

    static void CancelAndDisposeLink(Task<Stream> link, CancellationTokenSource? linkCts)
    {
        try { linkCts?.Cancel(); } catch (ObjectDisposedException) { }
        linkCts?.Dispose();
        _ = link.ContinueWith(t =>
        {
            if (t.IsCompletedSuccessfully)
            {
                try { t.Result.Dispose(); } catch { }
            }
            else _ = t.Exception;
        }, TaskScheduler.Default);
    }

    void DiscardStreamOffer()
    {
        _offerTimeout?.Stop();
        if (_streamOffer is not { } offer) return;
        _streamOffer = null;
        CancelAndDisposeLink(offer.Link, offer.LinkCts);
    }

}

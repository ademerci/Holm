using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Avalonia.Threading;
using Holm.Platform;
using WinNotch;
using WinNotch.Sharing;

namespace Holm.App;

/// <summary>
/// Video calls with friends. Calling leaves the friend a sealed call note and meets them on the relay; their notch rings
/// (with Accept and Decline, and the chime every few seconds outside quiet hours) for up to 45 seconds, then the call
/// window opens on both sides (<see cref="LiveCall"/>). One call at a time: a second caller hears that we're busy.
/// </summary>
public sealed partial class NotchWindow
{
    const string CallPhoneGlyph = "";

    ICallMediaPlatform _callMedia = new NoCallMediaPlatform();
    LiveCall? _liveCall;
    /// <summary>The friend we're calling, until they answer.</summary>
    string? _callingKey;
    /// <summary>The call ringing in our notch.</summary>
    CallOffer? _callOffer;
    DispatcherTimer? _ringTimer;

    sealed class CallOffer
    {
        public required Friend Friend { get; init; }
        public required byte[] Secret { get; init; }
        public required Task<Stream> Link { get; init; }
        public required CancellationTokenSource LinkCts { get; init; }
        public DateTime Since { get; } = DateTime.UtcNow;
        /// <summary>Our side of the connection to the caller once it's there (null when it couldn't be made).</summary>
        public TaskCompletionSource<SecureChannel?> Ready { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        /// <summary>The receive started as soon as the connection is there: it ends while ringing if the caller hangs up.</summary>
        public Task<byte[]>? FirstReceive { get; set; }
    }

    bool InACall => _liveCall != null || _callingKey != null || _callOffer != null;

    void InitVideoCalls()
    {
        _friends.CallOffered += OnCallOffered;
#if DEBUG
        if (Environment.GetEnvironmentVariable("HOLM_DEV_CALL") == "1" && _callMedia.IsSupported)
            Dispatcher.UIThread.Post(() => _ = CallEchoAsync(), DispatcherPriority.Background);
#endif
    }

    // ───────────── calling ─────────────

    /// <summary>Calls a friend: their notch rings, and the call window opens once they accept. Every way it can end says what happened.</summary>
    async void CallFriend(Friend friend)
    {
        if (!_callMedia.IsSupported) return;
        if (!_settings.Beam) { ShowPeek(CallPhoneGlyph, L10n.T("Turn on Beam to call"), "", null); return; }
        if (InACall) { ShowPeek(CallPhoneGlyph, L10n.T("You're in a call already"), "", null); return; }
        if (_busy) { ShowPeek("", L10n.T("Busy with another transfer"), L10n.T("Try again in a moment"), null); return; }
        _callingKey = friend.Key;
        var cts = BeginTask();
        var face = (FaceText(friend), FaceBrush(friend));
        ShowTask(face.Item1, face.Item2, L10n.Format("Calling {0}…", friend.Name), L10n.T("Sending the call"), null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
        SecureChannel? channel = null;
        bool started = false;
        try
        {
            byte[] secret = ShareCode.NewSecret();
            using var wait = CancellationTokenSource.CreateLinkedTokenSource(cts.Token);
            wait.CancelAfter(FriendsService.CallPatience + TimeSpan.FromSeconds(10));
            await _friends.InviteToCallAsync(friend, secret, wait.Token);
            ShowTask(face.Item1, face.Item2, L10n.Format("Calling {0}…", friend.Name), L10n.T("Their notch rings once the call reaches it"), null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
            var (host, port) = RelayEndpoint();
            var link = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), FriendsService.CallPatience, wait.Token);
            byte[] key = ShareCode.Key(secret);
            try { channel = new SecureChannel(link, key, initiator: true); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            ShowTask(face.Item1, face.Item2, L10n.Format("Ringing {0}…", friend.Name), L10n.T("Waiting for them to answer"), null, null, (L10n.T("Hang up"), CancelTask), textIcon: true);
            using var answerWait = CancellationTokenSource.CreateLinkedTokenSource(cts.Token);
            answerWait.CancelAfter(CallProtocol.Ring + TimeSpan.FromSeconds(15));
            CallProtocol.Answer answer;
            try { answer = await CallProtocol.WaitForAnswerAsync(channel, answerWait.Token); }
            catch (OperationCanceledException)
            {
                // Cancelled, or no answer in time: their notch stops ringing.
                await CallProtocol.SayEndAsync(channel);
                throw;
            }
            switch (answer)
            {
                case CallProtocol.Answer.Accepted:
                    started = true;
                    _busy = false;
                    HideTask();
                    var accepted = channel;
                    channel = null; // the call has it now
                    _ = RunCallAsync(friend, secret, accepted, initiator: true, firstReceive: null);
                    break;
                case CallProtocol.Answer.Busy:
                    EndTask(face.Item1, face.Item2, L10n.Format("{0} is busy", friend.Name), L10n.T("They're in another call or can't take calls now"), textIcon: true);
                    break;
                case CallProtocol.Answer.Declined:
                    EndTask(face.Item1, face.Item2, L10n.Format("{0} declined the call", friend.Name), "", textIcon: true);
                    break;
                default:
                    EndTask(face.Item1, face.Item2, L10n.Format("{0} didn't answer", friend.Name), "", textIcon: true);
                    break;
            }
        }
        catch (OperationCanceledException) when (cts.IsCancellationRequested)
        {
            EndTask(CallPhoneGlyph, RedBrush, L10n.T("Call cancelled"), "");
        }
        catch (OperationCanceledException)
        {
            EndTask(face.Item1, face.Item2, L10n.Format("{0} didn't answer", friend.Name),
                    L10n.Format("Error {0} · offline, Holm closed, or the call didn't reach them", ErrorCodes.PartnerNoShow), textIcon: true);
            _taskHide.Interval = TimeSpan.FromSeconds(10);
            _taskHide.Start();
        }
        catch (Exception ex) when (ex is IOException or System.Net.Sockets.SocketException or InvalidDataException or System.Security.Cryptography.CryptographicException or System.Net.Http.HttpRequestException)
        {
            Diag.Log($"Call: {ErrorCodes.Of(ex).Code}: {ex}");
            EndTask("", RedBrush, L10n.Format("Couldn't call {0}", friend.Name), DescribeError(ex));
            _taskHide.Interval = TimeSpan.FromSeconds(10);
            _taskHide.Start();
        }
        finally
        {
            channel?.Dispose();
            if (_taskCts == cts && _busy) _busy = false;
            if (!started && _callingKey == friend.Key) _callingKey = null;
        }
    }

    /// <summary>The call window, from the first connection to the hang-up; then a pop-out says how it ended.</summary>
    async Task RunCallAsync(Friend friend, byte[] secret, SecureChannel channel, bool initiator, Task<byte[]>? firstReceive)
    {
        var call = _liveCall = new LiveCall(friend, secret, initiator, _callMedia, RelayEndpoint, (FaceText(friend), FaceBrush(friend)));
        _callingKey = null;
        Diag.Log($"Call with {friend.Name} started");
        string why;
        try { why = await call.RunAsync(channel, firstReceive); }
        catch (Exception ex)
        {
            Diag.Log("Call: " + ex);
            why = L10n.T("The call stopped because of an error");
        }
        finally { if (_liveCall == call) _liveCall = null; }
        var length = DateTime.UtcNow - call.Started;
        Diag.Log($"Call with {friend.Name} ended after {length.TotalSeconds:0} s: {why}");
        ShowPeek(CallPhoneGlyph, why, length.TotalHours >= 1 ? length.ToString(@"h\:mm\:ss") : length.ToString(@"m\:ss"), null, seconds: 4);
    }

    // ───────────── being called ─────────────

    void OnCallOffered(Friend friend, byte[] secret)
    {
        if (_friends.Guard.IsOfferInCooldown(friend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds()))
        {
            Diag.Log($"Call from {friend.Name}: in offer cooldown, ignoring silently");
            return;
        }
        if (!_callMedia.IsSupported || !_settings.Beam)
        {
            _ = DeclineCallAsync(secret, CallProtocol.DeclinedNoAnswer);
            return;
        }
        if (InACall || _busy || _installingUpdate || _streamOffer != null)
        {
            Diag.Log($"Call from {friend.Name}: busy");
            _ = DeclineCallAsync(secret, CallProtocol.DeclinedBusy);
            return;
        }
        if (_hiddenForFullscreen || HiddenByChoice)
        {
            // Nobody would see it ring.
            Diag.Log($"Call from {friend.Name}: the notch is hidden");
            _ = DeclineCallAsync(secret, CallProtocol.DeclinedNoAnswer);
            return;
        }
        // Meet the caller on the relay with a bounded connect timeout so silent callers cannot lock _busy.
        var preOfferWait = TimeSpan.FromSeconds(20);
        var linkCts = new CancellationTokenSource(preOfferWait);
        var (host, port) = RelayEndpoint();
        var offer = new CallOffer
        {
            Friend = friend, Secret = secret, LinkCts = linkCts,
            Link = RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), preOfferWait, linkCts.Token),
        };
        _callOffer = offer;
        _busy = true; // nothing else takes the card while it rings
        Diag.Log($"Call from {friend.Name}: ringing");
        ShowTask(FaceText(friend), FaceBrush(friend), L10n.Format("{0} is calling", friend.Name), L10n.T("Video call"), null,
                 (L10n.T("Accept"), () => AnswerCall(accept: true)), (L10n.T("Decline"), () => AnswerCall(accept: false)), textIcon: true);
        _taskHide.Stop(); // it waits for an answer
        StartRinging();
        _ = MeetCallerAsync(offer);
    }

    /// <summary>Makes the connection to the caller, then listens: a message or a closed connection while it rings means they hung up.</summary>
    async Task MeetCallerAsync(CallOffer offer)
    {
        try
        {
            var stream = await offer.Link;
            byte[] key = ShareCode.Key(offer.Secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            offer.FirstReceive = channel.ReceiveAsync(CancellationToken.None);
            offer.Ready.TrySetResult(channel);
        }
        catch (Exception ex)
        {
            Diag.Log($"Call from {offer.Friend.Name}: couldn't meet them ({ErrorCodes.Of(ex).Code})");
            offer.Ready.TrySetResult(null);
        }
        finally { offer.LinkCts.Dispose(); }
        if (offer.FirstReceive is { } first)
        {
            try { await first; }
            catch (Exception) { } // closed: hung up as well
        }
        if (_callOffer == offer) CallerHungUp(offer);
    }

    void AnswerCall(bool accept)
    {
        if (_callOffer is not { } offer) return;
        _callOffer = null;
        StopRinging();
        _busy = false;
        HideTask();
        Diag.Log(accept ? $"Call from {offer.Friend.Name}: accepted" : $"Call from {offer.Friend.Name}: declined");
        if (accept) _ = AcceptCallAsync(offer);
        else
        {
            _friends.Guard.RecordOfferDeclined(offer.Friend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds());
            _ = DeclineOfferAsync(offer, CallProtocol.DeclinedByUser);
        }
    }

    async Task AcceptCallAsync(CallOffer offer)
    {
        var friend = offer.Friend;
        _callingKey = friend.Key; // until the call runs: no second call meanwhile
        SecureChannel? channel = null;
        try
        {
            channel = await offer.Ready.Task.WaitAsync(FriendsService.CallPatience);
            if (channel == null || offer.FirstReceive is { IsCompleted: true } first && !first.IsCompletedSuccessfully)
            {
                channel?.Dispose();
                ShowPeek(CallPhoneGlyph, L10n.Format("Couldn't reach {0}", friend.Name), "", null, seconds: 4);
                return;
            }
            using (var send = new CancellationTokenSource(TimeSpan.FromSeconds(10)))
                await channel.SendAsync(CallProtocol.AcceptMessage(), send.Token);
            var accepted = channel;
            channel = null;
            await RunCallAsync(friend, offer.Secret, accepted, initiator: false, offer.FirstReceive);
        }
        catch (Exception ex) when (ex is TimeoutException or OperationCanceledException or IOException or ObjectDisposedException or System.Net.Sockets.SocketException)
        {
            Diag.Log($"Call from {friend.Name}: {ex.Message}");
            channel?.Dispose();
            ShowPeek(CallPhoneGlyph, L10n.Format("Couldn't reach {0}", friend.Name), "", null, seconds: 4);
        }
        finally
        {
            if (_callingKey == friend.Key) _callingKey = null;
        }
    }

    /// <summary>Says no (or busy, or no answer) over the offer's connection, once it's there.</summary>
    async Task DeclineOfferAsync(CallOffer offer, byte reason)
    {
        if (!_declineSlots.Wait(0))
        {
            try { offer.LinkCts.Cancel(); } catch (ObjectDisposedException) { }
            return;
        }
        try
        {
            var channel = await offer.Ready.Task.WaitAsync(DeclineTimeout);
            if (channel == null) return;
            await using (channel)
            {
                using var send = new CancellationTokenSource(DeclineTimeout);
                await channel.SendAsync(CallProtocol.DeclineMessage(reason), send.Token);
            }
        }
        catch (Exception ex) { Diag.Log("Couldn't decline a call: " + ex.Message); }
        finally { _declineSlots.Release(); }
    }

    /// <summary>Says no to a call that never rang (busy, or the notch is hidden) by meeting the caller now.</summary>
    async Task DeclineCallAsync(byte[] secret, byte reason)
    {
        if (!_declineSlots.Wait(0)) return;
        try
        {
            using var cts = new CancellationTokenSource(DeclineTimeout);
            var (host, port) = RelayEndpoint();
            var stream = await RelayLink.ConnectAsync(host, port, ShareCode.RelayToken(secret), cts.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { System.Security.Cryptography.CryptographicOperations.ZeroMemory(key); }
            await using (channel)
                await channel.SendAsync(CallProtocol.DeclineMessage(reason), cts.Token);
        }
        catch (Exception ex) { Diag.Log("Couldn't decline a call: " + ex.Message); }
        finally { _declineSlots.Release(); }
    }

    void CallerHungUp(CallOffer offer)
    {
        _callOffer = null;
        StopRinging();
        _ = DeclineOfferAsync(offer, CallProtocol.DeclinedNoAnswer); // closes our side
        EndTask(FaceText(offer.Friend), FaceBrush(offer.Friend), L10n.Format("Missed call from {0}", offer.Friend.Name), "", textIcon: true);
        _taskHide.Interval = TimeSpan.FromSeconds(10);
        _taskHide.Start();
    }

    /// <summary>Nobody answered in time: the caller hears so, and the card says it was missed.</summary>
    void RingTimedOut(CallOffer offer)
    {
        _callOffer = null;
        StopRinging();
        _friends.Guard.RecordOfferDeclined(offer.Friend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds());
        _ = DeclineOfferAsync(offer, CallProtocol.DeclinedNoAnswer);
        EndTask(FaceText(offer.Friend), FaceBrush(offer.Friend), L10n.Format("Missed call from {0}", offer.Friend.Name), "", textIcon: true);
        _taskHide.Interval = TimeSpan.FromSeconds(10);
        _taskHide.Start();
    }

    /// <summary>Beam was switched off: a ringing call is declined.</summary>
    void DiscardCallOffer()
    {
        if (_callOffer is not { } offer) return;
        _callOffer = null;
        StopRinging();
        _busy = false;
        HideTask();
        _ = DeclineOfferAsync(offer, CallProtocol.DeclinedNoAnswer);
    }

    void StartRinging()
    {
        if (_ringTimer == null)
        {
            _ringTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3) };
            _ringTimer.Tick += (_, _) =>
            {
                if (_callOffer is not { } offer) { StopRinging(); return; }
                if (DateTime.UtcNow - offer.Since >= CallProtocol.Ring) { RingTimedOut(offer); return; }
                Ring();
            };
        }
        _ringTimer.Stop();
        _ringTimer.Start();
        Ring();
    }

    void Ring()
    {
        if (!QuietNow) PlayIncomingFileSound();
    }

    void StopRinging() => _ringTimer?.Stop();

#if DEBUG
    // ───────────── a debug aid ─────────────

    /// <summary>
    /// HOLM_DEV_CALL=1: a call with an echo over a loopback connection instead of the relay, through the same protocol,
    /// encryption, devices and window as a friend's call. The echo sends our pictures back (so the big picture is our
    /// own camera) and keeps the sound to itself (sound sent back would howl).
    /// </summary>
    async Task CallEchoAsync()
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
        byte[] secret = ShareCode.NewSecret();
        byte[] key = ShareCode.Key(secret);
        var mine = new SecureChannel(client.GetStream(), key, initiator: true);
        var echoChannel = new SecureChannel(served.GetStream(), key, initiator: false);
        System.Security.Cryptography.CryptographicOperations.ZeroMemory(key);
        var echo = new CallSession(echoChannel);
        int pictures = 0, sounds = 0;
        echo.VideoReceived += jpeg => { pictures++; echo.SendVideo(jpeg); };
        echo.AudioReceived += _ => sounds++;
        using var stop = new CancellationTokenSource();
        var echoing = echo.RunAsync(stop.Token);
        var me = new Friend { Name = "Echo", Key = "echo", Topic = "echo" };
        await RunCallAsync(me, secret, mine, initiator: true, firstReceive: null);
        stop.Cancel();
        try { await echoing; } catch (Exception) { }
        await echoChannel.DisposeAsync();
        Diag.Log($"Call echo: {pictures} pictures and {sounds} pieces of sound came through");
    }
#endif
}

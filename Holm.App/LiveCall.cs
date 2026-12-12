using System;
using System.IO;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using Avalonia.Media;
using Avalonia.Threading;
using Holm.Platform;
using SkiaSharp;
using WinNotch;
using WinNotch.Sharing;

namespace Holm.App;

/// <summary>
/// A video call that was accepted, from the first connection to the hang-up: opens the speakers, the microphone and
/// the camera, runs the call over its connection (meeting again on the relay when it drops, up to
/// <see cref="CallProtocol.MaxReconnects"/> times), and closes everything at the end. The window shows it; closing the
/// window hangs up. The camera is closed while it is switched off, so its light goes out.
/// </summary>
internal sealed class LiveCall
{
    readonly Friend _friend;
    readonly byte[] _secret;
    readonly bool _initiator;
    readonly ICallMediaPlatform _media;
    readonly Func<(string Host, int Port)> _relay;
    readonly CallWindow _window;
    readonly CancellationTokenSource _hangUp = new();
    readonly AudioChunker _chunker = new();
    readonly object _cameraLock = new();
    volatile CallSession? _session;
    volatile ISpeakerOutput? _speaker;
    IMicrophoneCapture? _microphone;
    ICameraCapture? _camera;
    CancellationTokenSource? _cameraStop;
    volatile bool _microphoneOn = true, _cameraOn = true;
    bool _cameraOpening;
    CallDeviceProblem _cameraProblem, _microphoneProblem, _speakerProblem;
    int _pendingRemoteState = -1;
    int _remoteStatePosted;

    public Friend Friend => _friend;
    public DateTime Started { get; } = DateTime.UtcNow;

    public LiveCall(Friend friend, byte[] secret, bool initiator, ICallMediaPlatform media, Func<(string, int)> relay, (string Text, IBrush Fill) face)
    {
        _friend = friend;
        _secret = secret;
        _initiator = initiator;
        _media = media;
        _relay = relay;
        _window = new CallWindow(friend.Name, face, ToggleMicrophone, ToggleCamera, HangUp);
        _window.WindowClosed.Register(HangUp);
    }

    /// <summary>Hangs up (any thread); <see cref="RunAsync"/> then ends.</summary>
    public void HangUp()
    {
        try { _hangUp.Cancel(); }
        catch (ObjectDisposedException) { }
    }

    /// <summary>
    /// Shows the window and runs the call over <paramref name="channel"/> (and the ones after it) until it ends; the
    /// words for how it ended come back. <paramref name="firstReceive"/> is a receive the callee started while it rang.
    /// </summary>
    public async Task<string> RunAsync(SecureChannel channel, Task<byte[]>? firstReceive)
    {
        _window.Show();
        _window.Activate();
        _window.ShowMine(_microphoneOn, _cameraOn);
        await OpenDevicesAsync();

        string why;
        // Each reconnect has a secret of its own (a key is never used for a second connection); a drop allows
        // MaxReconnects tries in a row, and both sides count the same way, so they meet with the same one.
        int attempt = 0, tries = 0;
        SecureChannel? current = channel;
        try
        {
            while (true)
            {
                if (current != null)
                {
                    var session = new CallSession(current, firstReceive);
                    firstReceive = null;
                    session.AudioReceived += Play;
                    session.VideoReceived += _window.ShowTheirPicture;
                    session.StateReceived += OnRemoteState;
                    session.SendState(_cameraOn && _camera != null, _microphoneOn && _microphone != null);
                    _session = session;
                    _window.Connected();
                    CallEnd end;
                    try { end = await session.RunAsync(_hangUp.Token); }
                    finally
                    {
                        _session = null;
                        await current.DisposeAsync();
                        current = null;
                    }
                    if (end == CallEnd.Local) { why = L10n.T("Call ended"); break; }
                    if (end == CallEnd.HungUp) { why = L10n.Format("{0} hung up", _friend.Name); break; }
                    Diag.Log($"Call with {_friend.Name}: connection lost");
                    tries = 0;
                }
                if (_hangUp.IsCancellationRequested) { why = L10n.T("Call ended"); break; }
                if (++tries > CallProtocol.MaxReconnects) { why = L10n.T("The connection was lost"); break; }
                _window.Reconnecting(tries, CallProtocol.MaxReconnects);
                current = await ReconnectAsync(++attempt);
            }
        }
        catch (OperationCanceledException) when (_hangUp.IsCancellationRequested) { why = L10n.T("Call ended"); }
        catch (Exception ex)
        {
            Diag.Log($"Call with {_friend.Name}: {ex}");
            why = L10n.T("The call stopped because of an error");
        }
        finally
        {
            // The call is over however it ended: a camera still opening (or switched on now) closes at once.
            HangUp();
            if (current != null) await current.DisposeAsync();
            CloseDevices();
            CryptographicOperations.ZeroMemory(_secret);
        }
        _window.Ended(why);
        return why;
    }

    void OnRemoteState(bool camera, bool microphone)
    {
        Volatile.Write(ref _pendingRemoteState, (camera ? 1 : 0) | (microphone ? 2 : 0));
        if (Interlocked.Exchange(ref _remoteStatePosted, 1) != 0) return;
        Dispatcher.UIThread.Post(() =>
        {
            Interlocked.Exchange(ref _remoteStatePosted, 0);
            int state = Interlocked.Exchange(ref _pendingRemoteState, -1);
            if (state >= 0 && !_hangUp.IsCancellationRequested)
                _window.ShowTheirs((state & 1) != 0, (state & 2) != 0);
        });
    }

    /// <summary>Both sides meet on the relay again with the attempt's secret; null when the other side didn't come in time.</summary>
    async Task<SecureChannel?> ReconnectAsync(int attempt)
    {
        byte[] secret = CallProtocol.ReconnectSecret(_secret, attempt);
        byte[]? key = null;
        var (host, port) = _relay();
        using var wait = CancellationTokenSource.CreateLinkedTokenSource(_hangUp.Token);
        wait.CancelAfter(TimeSpan.FromSeconds(20));
        try
        {
            var link = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), TimeSpan.FromSeconds(18), wait.Token);
            Diag.Log($"Call with {_friend.Name}: reconnected ({attempt})");
            key = ShareCode.Key(secret);
            return new SecureChannel(link, key, _initiator);
        }
        catch (OperationCanceledException) when (_hangUp.IsCancellationRequested) { throw; }
        catch (Exception ex)
        {
            Diag.Log($"Call reconnect {attempt}: {ex.Message}");
            return null;
        }
        finally
        {
            if (key != null) CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(secret);
        }
    }

    // ───────────── devices ─────────────

    async Task OpenDevicesAsync()
    {
        var speaker = _media.OpenSpeakerAsync(CallProtocol.SampleRate, _hangUp.Token);
        var microphone = _media.OpenMicrophoneAsync(CallProtocol.SampleRate, OnMicrophone, _hangUp.Token);
        // Both, even when one fails: a device that opened is kept (and closed with the call), never left open.
        try { await Task.WhenAll(speaker, microphone); }
        catch (Exception ex) { Diag.Log("Call audio: " + ex.Message); }
        if (speaker.IsCompletedSuccessfully)
        {
            _speaker = speaker.Result.Device;
            _speakerProblem = speaker.Result.Problem;
        }
        else _speakerProblem = CallDeviceProblem.Failed;
        if (microphone.IsCompletedSuccessfully)
        {
            _microphone = microphone.Result.Device;
            _microphoneProblem = microphone.Result.Problem;
        }
        else _microphoneProblem = CallDeviceProblem.Failed;
        if (_hangUp.IsCancellationRequested) return;
        ShowProblems();
        _window.ShowMine(_microphoneOn && _microphone != null, _cameraOn);
        StartCamera();
    }

    /// <summary>Opens the camera and starts sending its pictures; on the UI thread.</summary>
    async void StartCamera()
    {
        if (_cameraOpening || _camera != null || _hangUp.IsCancellationRequested) return;
        _cameraOpening = true;
        try
        {
            var opened = await _media.OpenCameraAsync(CallProtocol.VideoMaxWidth, CallProtocol.VideoMaxHeight, _hangUp.Token);
            _cameraProblem = opened.Problem;
            if (opened.Device is not { } camera)
            {
                _cameraOn = false;
                _window.ShowMine(_microphoneOn && _microphone != null, false);
                ShowProblems();
                _session?.SendState(false, _microphoneOn && _microphone != null);
                return;
            }
            if (!_cameraOn || _hangUp.IsCancellationRequested) { camera.Dispose(); return; } // switched off (or hung up) while it opened
            var stop = new CancellationTokenSource();
            lock (_cameraLock)
            {
                _camera = camera;
                _cameraStop = stop;
            }
            ShowProblems();
            _session?.SendState(true, _microphoneOn && _microphone != null);
            new Thread(() => CameraLoop(camera, stop.Token)) { IsBackground = true, Name = "Holm call camera" }.Start();
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Diag.Log("Call camera: " + ex.Message); }
        finally { _cameraOpening = false; }
    }

    void StopCamera()
    {
        ICameraCapture? camera;
        lock (_cameraLock)
        {
            camera = _camera;
            _camera = null;
            _cameraStop?.Cancel();
            _cameraStop = null;
        }
        camera?.Dispose();
    }

    void CloseDevices()
    {
        StopCamera();
        _microphone?.Dispose();
        _microphone = null;
        var speaker = _speaker;
        _speaker = null;
        speaker?.Dispose();
    }

    void ShowProblems()
    {
        string? text = null;
        if (_microphoneProblem != CallDeviceProblem.None) text = Words(L10n.T("Microphone"), _microphoneProblem);
        else if (_speakerProblem != CallDeviceProblem.None) text = Words(L10n.T("Speakers"), _speakerProblem);
        else if (_cameraProblem != CallDeviceProblem.None) text = Words(L10n.T("Camera"), _cameraProblem);
        _window.Notice(text);
    }

    static string Words(string device, CallDeviceProblem problem) => problem switch
    {
        CallDeviceProblem.Missing => L10n.Format("{0}: none found", device),
        CallDeviceProblem.Blocked => L10n.Format("{0}: blocked by the system's privacy settings", device),
        CallDeviceProblem.InUse => L10n.Format("{0}: another app is using it", device),
        _ => L10n.Format("{0}: couldn't be opened", device),
    };

    // ───────────── sound ─────────────

    /// <summary>The microphone's sound (its thread): in pieces of 40 ms to the friend, while not muted.</summary>
    void OnMicrophone(ReadOnlySpan<short> samples)
    {
        if (!_microphoneOn) { _chunker.Clear(); return; }
        var session = _session;
        if (session == null) { _chunker.Clear(); return; }
        _chunker.Add(samples, chunk => session.SendAudio(chunk));
    }

    /// <summary>The friend's sound (a network thread): to the speakers, on time.</summary>
    void Play(short[] samples)
    {
        if (_speaker is not { } speaker) return;
        var (silenceMs, drop) = CallPlayout.Plan(speaker.BufferedMs, CallPlayout.Milliseconds(samples.Length));
        if (drop) return;
        if (silenceMs > 0) speaker.Write(new short[CallPlayout.Samples(silenceMs)]);
        speaker.Write(samples);
    }

    void ToggleMicrophone() => Dispatcher.UIThread.Post(() =>
    {
        if (_microphone == null) return; // nothing to switch
        _microphoneOn = !_microphoneOn;
        _window.ShowMine(_microphoneOn, _cameraOn && _camera != null);
        _session?.SendState(_cameraOn && _camera != null, _microphoneOn);
    });

    void ToggleCamera() => Dispatcher.UIThread.Post(() =>
    {
        _cameraOn = !_cameraOn;
        if (_cameraOn)
        {
            _cameraProblem = CallDeviceProblem.None;
            _window.ShowMine(_microphoneOn && _microphone != null, true);
            StartCamera();
        }
        else
        {
            StopCamera();
            _window.ShowMine(_microphoneOn && _microphone != null, false);
            _session?.SendState(false, _microphoneOn && _microphone != null);
        }
    });

    // ───────────── pictures ─────────────

    /// <summary>Reads the camera (its own thread): the mirror gets each picture, the friend one whenever the last one arrived.</summary>
    void CameraLoop(ICameraCapture camera, CancellationToken stop)
    {
        int quality = CallProtocol.StartQuality;
        long lastSent = 0;
        var clock = System.Diagnostics.Stopwatch.StartNew();
        while (!stop.IsCancellationRequested)
        {
            try
            {
                if (camera.Next(200) is not { } frame) continue;
                if (stop.IsCancellationRequested) break;
                _window.ShowMyPicture(frame);
                var session = _session;
                if (session == null || !session.VideoReady || clock.ElapsedMilliseconds - lastSent < CallProtocol.VideoFrameMs) continue;
                quality = CallProtocol.NextQuality(quality, session.RoundTripMs);
                if (Jpeg(frame, quality) is { } jpeg && session.SendVideo(jpeg)) lastSent = clock.ElapsedMilliseconds;
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                Diag.Log("Call camera loop: " + ex.Message);
                stop.WaitHandle.WaitOne(200);
            }
        }
    }

    /// <summary>A camera picture as a JPEG at the call's size.</summary>
    static byte[]? Jpeg(CameraFrame frame, int quality)
    {
        var info = new SKImageInfo(frame.Width, frame.Height, SKColorType.Bgra8888, SKAlphaType.Opaque);
        using var image = SKImage.FromPixelCopy(info, frame.Bgra);
        if (image == null) return null;
        var (width, height) = CallProtocol.FitVideo(frame.Width, frame.Height);
        if (width == frame.Width && height == frame.Height)
        {
            using var data = image.Encode(SKEncodedImageFormat.Jpeg, quality);
            return data?.ToArray();
        }
        using var scaled = new SKBitmap(new SKImageInfo(width, height, SKColorType.Bgra8888, SKAlphaType.Opaque));
        if (!image.ScalePixels(scaled.PeekPixels(), new SKSamplingOptions(SKFilterMode.Linear, SKMipmapMode.None))) return null;
        using var scaledImage = SKImage.FromBitmap(scaled);
        using var encoded = scaledImage.Encode(SKEncodedImageFormat.Jpeg, quality);
        return encoded?.ToArray();
    }
}

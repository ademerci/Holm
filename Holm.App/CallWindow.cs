using System;
using System.Runtime.InteropServices;
using System.Threading;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Threading;
using Holm.Platform;
using WinNotch;

namespace Holm.App;

/// <summary>
/// A video call with a friend: their camera filling a dark window (their face while it's off), ours small in the
/// corner as a mirror, and below the microphone, the camera and the red hang-up button. Closing the window hangs up.
/// Double-click or F11 for full screen; M mutes, and V switches the camera, as in other call apps.
/// </summary>
internal sealed class CallWindow : Window
{
    const string MicGlyph = "", MicOffGlyph = "", VideoGlyph = "", CallGlyph = "", FullScreenGlyph = "";
    /// <summary>A picture bigger than this on a side isn't shown: no camera of a call sends one.</summary>
    const int MaxSide = 4096;

    static readonly IBrush Stage = new SolidColorBrush(Color.FromRgb(0x10, 0x10, 0x12)).ToImmutable(),
                           Overlay = new SolidColorBrush(Color.FromArgb(0x99, 0x10, 0x10, 0x12)).ToImmutable(),
                           ButtonFill = new SolidColorBrush(Color.FromArgb(0x33, 0xFF, 0xFF, 0xFF)).ToImmutable(),
                           ButtonHover = new SolidColorBrush(Color.FromArgb(0x55, 0xFF, 0xFF, 0xFF)).ToImmutable(),
                           OffFill = new SolidColorBrush(Color.FromArgb(0xEE, 0xFF, 0xFF, 0xFF)).ToImmutable(),
                           OnStage = Brushes.White, OffInk = new SolidColorBrush(Color.FromRgb(0x10, 0x10, 0x12)).ToImmutable();

    readonly string _friend;
    readonly Image _remote = new() { Stretch = Stretch.Uniform, Opacity = 0 };
    readonly Image _self = new() { Stretch = Stretch.UniformToFill, RenderTransform = new ScaleTransform(-1, 1), RenderTransformOrigin = RelativePoint.Center };
    readonly Border _selfFrame;
    readonly StackPanel _placeholder;
    readonly TextBlock _placeholderNote = new() { FontSize = 13, Foreground = HubTheme.Faint, HorizontalAlignment = HorizontalAlignment.Center };
    readonly TextBlock _status = new() { FontSize = 12, Foreground = HubTheme.Faint, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(10, 0, 0, 0) };
    readonly TextBlock _theirMic = new() { Text = MicOffGlyph, FontFamily = Fonts.Icons, FontSize = 13, Foreground = HubTheme.Red, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(8, 0, 0, 0), IsVisible = false };
    readonly TextBlock _notice = new() { FontSize = 12, Foreground = OnStage, TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center, MaxWidth = 460 };
    readonly Border _noticeBox;
    readonly TextBlock _selfOff = new() { Text = VideoGlyph, FontFamily = Fonts.Icons, FontSize = 22, Foreground = HubTheme.Faint, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
    readonly Border _micButton, _cameraButton;
    readonly TextBlock _micGlyph = new() { Text = MicGlyph }, _cameraGlyph = new() { Text = VideoGlyph };
    readonly Border _cameraSlash = new() { Width = 2.5, Height = 26, CornerRadius = new CornerRadius(1), RenderTransform = new RotateTransform(-45), IsVisible = false };
    readonly CancellationTokenSource _closed = new();
    readonly DispatcherTimer _clock = new() { Interval = TimeSpan.FromSeconds(1) };
    readonly DispatcherTimer _closeLater = new() { Interval = TimeSpan.FromSeconds(3) };
    DateTime _connectedAt;
    bool _connected, _ended, _theirCamera = true, _gotPicture;
    Bitmap? _shownRemote;
    WriteableBitmap? _selfBitmap;
    int _decoding, _selfPending;

    /// <summary>Fires when the window closes: hang up.</summary>
    public CancellationToken WindowClosed => _closed.Token;

    public CallWindow(string friend, (string Text, IBrush Fill) face, Action toggleMicrophone, Action toggleCamera, Action hangUp)
    {
        _friend = friend;
        Title = L10n.Format("Video call with {0}", friend);
        Width = 960;
        Height = 620;
        MinWidth = 480;
        MinHeight = 360;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        Background = Stage;
        Foreground = OnStage;
        FontFamily = Fonts.Text;
        Fonts.ApplyRendering(this);

        // Their face while their camera is off (or before the first picture).
        var bigFace = HubTheme.Face(face.Text, face.Fill, 112);
        bigFace.HorizontalAlignment = HorizontalAlignment.Center;
        _placeholder = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Spacing = 12 };
        _placeholder.Children.Add(bigFace);
        _placeholder.Children.Add(new TextBlock { Text = friend, FontSize = 20, FontWeight = FontWeight.SemiBold, HorizontalAlignment = HorizontalAlignment.Center });
        _placeholder.Children.Add(_placeholderNote);
        _placeholderNote.Text = L10n.T("Connecting…");

        RenderOptions.SetBitmapInterpolationMode(_remote, BitmapInterpolationMode.HighQuality);
        RenderOptions.SetBitmapInterpolationMode(_self, BitmapInterpolationMode.HighQuality);

        // Who, and how long, top left.
        var who = new StackPanel { Orientation = Orientation.Horizontal };
        who.Children.Add(HubTheme.Face(face.Text, face.Fill, 24));
        who.Children.Add(new TextBlock { Text = friend, FontSize = 13, FontWeight = FontWeight.SemiBold, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(8, 0, 0, 0) });
        who.Children.Add(_theirMic);
        who.Children.Add(_status);
        var top = new Border
        {
            Background = Overlay, CornerRadius = new CornerRadius(16), Padding = new Thickness(6, 5, 14, 5),
            HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(14),
            Child = who,
        };

        var fullScreen = RoundButton(FullScreenGlyph, 34, 13, ButtonFill, L10n.T("Full screen (F11)"), ToggleFullScreen, out _);
        fullScreen.HorizontalAlignment = HorizontalAlignment.Right;
        fullScreen.VerticalAlignment = VerticalAlignment.Top;
        fullScreen.Margin = new Thickness(14);

        // Our camera, small, bottom right, mirrored like a mirror.
        var selfStage = new Grid { Background = Overlay };
        selfStage.Children.Add(_selfOff);
        selfStage.Children.Add(_self);
        _selfFrame = new Border
        {
            Width = 208, Height = 128, CornerRadius = new CornerRadius(12), ClipToBounds = true,
            BorderBrush = new SolidColorBrush(Color.FromArgb(0x40, 0xFF, 0xFF, 0xFF)), BorderThickness = new Thickness(1),
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(16, 16, 16, 92),
            Child = selfStage,
        };

        // Microphone, camera, hang up.
        _micGlyph.FontFamily = _cameraGlyph.FontFamily = Fonts.Icons;
        _micGlyph.FontSize = _cameraGlyph.FontSize = 20;
        _micButton = RoundButton(_micGlyph, 54, ButtonFill, L10n.T("Mute (M)"), toggleMicrophone);
        var cameraContent = new Grid();
        cameraContent.Children.Add(_cameraGlyph);
        _cameraSlash.HorizontalAlignment = HorizontalAlignment.Center;
        _cameraSlash.VerticalAlignment = VerticalAlignment.Center;
        cameraContent.Children.Add(_cameraSlash);
        _cameraButton = RoundButton(cameraContent, 54, ButtonFill, L10n.T("Turn camera off (V)"), toggleCamera);
        var hangUpGlyph = new TextBlock
        {
            Text = CallGlyph, FontFamily = Fonts.Icons, FontSize = 22, Foreground = Brushes.White,
            RenderTransform = new RotateTransform(135), RenderTransformOrigin = RelativePoint.Center,
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
        };
        var hangUpButton = RoundButton(hangUpGlyph, 54, HubTheme.Red, L10n.T("Hang up"), hangUp);
        var controls = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 18, HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, 0, 22),
        };
        controls.Children.Add(_micButton);
        controls.Children.Add(_cameraButton);
        controls.Children.Add(hangUpButton);

        _noticeBox = new Border
        {
            Background = Overlay, CornerRadius = new CornerRadius(10), Padding = new Thickness(12, 6, 12, 7),
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(16, 0, 16, 92),
            Child = _notice, IsVisible = false,
        };

        var stage = new Grid { Background = Brushes.Transparent };
        stage.Children.Add(_placeholder);
        stage.Children.Add(_remote);
        stage.Children.Add(_noticeBox);
        stage.Children.Add(_selfFrame);
        stage.Children.Add(top);
        stage.Children.Add(fullScreen);
        stage.Children.Add(controls);
        stage.DoubleTapped += (_, e) => { if (e.Source is not Border { Tag: "button" }) ToggleFullScreen(); };
        Content = stage;

        AddHandler(KeyDownEvent, (_, e) =>
        {
            if (e.Key == Key.F11) ToggleFullScreen();
            else if (e.Key == Key.Escape && WindowState == WindowState.FullScreen) ToggleFullScreen();
            else if (e.Key == Key.M) toggleMicrophone();
            else if (e.Key == Key.V) toggleCamera();
            else return;
            e.Handled = true;
        }, Avalonia.Interactivity.RoutingStrategies.Tunnel);

        _clock.Tick += (_, _) => ShowTime();
        _closeLater.Tick += (_, _) => { _closeLater.Stop(); Close(); };
        Closed += (_, _) =>
        {
            _clock.Stop();
            _closeLater.Stop();
            _closed.Cancel();
            _remote.Source = null;
            _self.Source = null;
            _shownRemote?.Dispose();
            _selfBitmap?.Dispose();
        };
    }

    static Border RoundButton(string glyph, double size, double glyphSize, IBrush fill, string tip, Action click, out TextBlock text)
    {
        text = new TextBlock { Text = glyph, FontFamily = Fonts.Icons, FontSize = glyphSize, Foreground = Brushes.White, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        return RoundButton(text, size, fill, tip, click);
    }

    static Border RoundButton(Control content, double size, IBrush fill, string tip, Action click)
    {
        if (content is TextBlock { Foreground: null } text) text.Foreground = Brushes.White;
        content.HorizontalAlignment = HorizontalAlignment.Center;
        content.VerticalAlignment = VerticalAlignment.Center;
        var button = new Border
        {
            Width = size, Height = size, CornerRadius = new CornerRadius(size / 2), Background = fill, Cursor = new Cursor(StandardCursorType.Hand),
            Child = content, Tag = "button",
        };
        ToolTip.SetTip(button, tip);
        button.PointerEntered += (_, _) => button.Opacity = 0.85;
        button.PointerExited += (_, _) => button.Opacity = 1;
        button.PointerPressed += (_, e) => e.Handled = true;
        button.DoubleTapped += (_, e) => e.Handled = true; // two quick clicks on a button aren't a full screen
        button.PointerReleased += (_, e) => { e.Handled = true; click(); };
        return button;
    }

    void ToggleFullScreen() => WindowState = WindowState == WindowState.FullScreen ? WindowState.Normal : WindowState.FullScreen;

    /// <summary>The call is on: the clock starts (UI thread).</summary>
    public void Connected()
    {
        if (_ended) return;
        if (!_connected)
        {
            _connected = true;
            _connectedAt = DateTime.UtcNow;
            _clock.Start();
        }
        ShowTime();
        _remote.Opacity = _gotPicture && _theirCamera ? 1 : 0;
        UpdatePlaceholder();
    }

    void ShowTime()
    {
        if (!_connected || _ended) return;
        var span = DateTime.UtcNow - _connectedAt;
        _status.Text = span.TotalHours >= 1 ? span.ToString(@"h\:mm\:ss") : span.ToString(@"m\:ss");
    }

    /// <summary>The connection dropped and the call tries to come back (UI thread).</summary>
    public void Reconnecting(int attempt, int of)
    {
        if (_ended) return;
        _status.Text = L10n.Format("Reconnecting ({0}/{1})…", attempt, of);
        _remote.Opacity = _gotPicture && _theirCamera ? 0.4 : 0;
    }

    /// <summary>A line over the call (a device that couldn't be opened, say), or none (UI thread).</summary>
    public void Notice(string? text)
    {
        _notice.Text = text ?? "";
        _noticeBox.IsVisible = !string.IsNullOrEmpty(text);
    }

    /// <summary>The call ended: says why, then the window closes by itself (UI thread).</summary>
    public void Ended(string why)
    {
        if (_ended) return;
        _ended = true;
        _clock.Stop();
        _status.Text = why;
        _remote.Opacity = 0;
        _placeholderNote.Text = why;
        _placeholder.IsVisible = true;
        _closeLater.Start();
    }

    /// <summary>Whether our microphone and camera are on, and whether we have a camera at all (UI thread).</summary>
    public void ShowMine(bool microphone, bool camera)
    {
        _micGlyph.Text = microphone ? MicGlyph : MicOffGlyph;
        _micGlyph.Foreground = microphone ? Brushes.White : OffInk;
        _micButton.Background = microphone ? ButtonFill : OffFill;
        ToolTip.SetTip(_micButton, microphone ? L10n.T("Mute (M)") : L10n.T("Unmute (M)"));
        _cameraGlyph.Foreground = camera ? Brushes.White : OffInk;
        _cameraSlash.Background = OffInk;
        _cameraSlash.IsVisible = !camera;
        _cameraButton.Background = camera ? ButtonFill : OffFill;
        ToolTip.SetTip(_cameraButton, camera ? L10n.T("Turn camera off (V)") : L10n.T("Turn camera on (V)"));
        _self.IsVisible = camera;
        if (!camera) _self.Source = null;
    }

    /// <summary>Whether their camera and microphone are on (any thread).</summary>
    public void ShowTheirs(bool camera, bool microphone) => Dispatcher.UIThread.Post(() =>
    {
        _theirCamera = camera;
        _theirMic.IsVisible = !microphone;
        if (!_ended) _remote.Opacity = camera && _gotPicture ? 1 : 0;
        UpdatePlaceholder();
    });

    void UpdatePlaceholder()
    {
        if (_ended) return;
        _placeholder.IsVisible = !_theirCamera || !_gotPicture;
        _placeholderNote.Text = !_connected ? L10n.T("Connecting…") : !_theirCamera ? L10n.T("Camera off") : L10n.T("Waiting for their camera…");
    }

    /// <summary>A picture from their camera (any thread). Decoded off the UI thread; one at a time, a busy decoder skips pictures.</summary>
    public void ShowTheirPicture(byte[] jpeg)
    {
        if (Interlocked.CompareExchange(ref _decoding, 1, 0) != 0) return;
        try
        {
            var picture = SafeBitmap.SafeBitmapDecode(jpeg, MaxSide);
            if (picture == null) { Interlocked.Exchange(ref _decoding, 0); return; }
            Dispatcher.UIThread.Post(() =>
            {
                try
                {
                    if (_closed.IsCancellationRequested || _ended) { picture.Dispose(); return; }
                    var old = _shownRemote;
                    _remote.Source = _shownRemote = picture;
                    old?.Dispose();
                    _gotPicture = true;
                    _remote.Opacity = _theirCamera ? 1 : 0;
                    UpdatePlaceholder();
                }
                finally { Interlocked.Exchange(ref _decoding, 0); }
            });
        }
        catch (Exception ex)
        {
            Interlocked.Exchange(ref _decoding, 0);
            Diag.Log("Call picture unreadable: " + ex.Message);
        }
    }

    /// <summary>A picture from our camera for the mirror (any thread); one waits for the UI at a time.</summary>
    public void ShowMyPicture(CameraFrame frame)
    {
        if (Interlocked.CompareExchange(ref _selfPending, 1, 0) != 0) return;
        Dispatcher.UIThread.Post(() =>
        {
            try
            {
                if (_closed.IsCancellationRequested || !_self.IsVisible) return;
                if (_selfBitmap == null || _selfBitmap.PixelSize.Width != frame.Width || _selfBitmap.PixelSize.Height != frame.Height)
                {
                    _self.Source = null;
                    _selfBitmap?.Dispose();
                    _selfBitmap = new WriteableBitmap(new PixelSize(frame.Width, frame.Height), new Vector(96, 96), PixelFormat.Bgra8888, AlphaFormat.Opaque);
                }
                using (var buffer = _selfBitmap.Lock())
                {
                    int row = frame.Width * 4;
                    for (int y = 0; y < frame.Height; y++)
                        Marshal.Copy(frame.Bgra, y * row, buffer.Address + y * buffer.RowBytes, row);
                }
                _self.Source = _selfBitmap;
                _self.InvalidateVisual();
            }
            catch (Exception ex) { Diag.Log("Call mirror: " + ex.Message); }
            finally { Interlocked.Exchange(ref _selfPending, 0); }
        }, DispatcherPriority.Render);
    }
}

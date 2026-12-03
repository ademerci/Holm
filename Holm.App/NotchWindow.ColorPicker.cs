using System;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input.Platform;
using Avalonia.Media;
using Holm.App.Controls;
using Holm.Platform;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The colour picker opens from the notch toolbar or the Holm window's tools. The next click picks a pixel,
/// copies its hex code and shows the colour in the notch.
/// </summary>
public sealed partial class NotchWindow
{
    const string SwatchGlyph = ""; // a filled circle
    const string EyedropperGlyph = "";

    NotchButton _colorPickerBtn = null!;
    (string Hex, Color Color)? _lastColor; // shown again when the page opens
    IScreenPlatform _screen = null!;
    bool _picking;

    void InitColorPicker(IPlatformServices platform)
    {
        _screen = platform.Screen;
    }

    void BuildColorPickerButton()
    {
        _colorPickerBtn = ToolWord(L10n.T("Color"), EyedropperGlyph);
        ToolTip.SetTip(_colorPickerBtn, L10n.T("Pick a color from the screen (Esc cancels)"));
        _colorPickerBtn.Click += () => _ = PickColorAsync();
        _toolBar.Children.Add(_colorPickerBtn);
    }

    HubView BuildColorPickerPage() => new ColorPickerPage(PickColorFromHubAsync, _lastColor);

    /// <summary>The Holm window steps aside while you pick, so what's under it can be picked too, and comes back after.</summary>
    async Task<(string? Hex, Color Color)> PickColorFromHubAsync()
    {
        var hub = _settingsWindow;
        hub?.Hide();
        try { return await PickColorAsync(); }
        finally
        {
            if (hub != null && hub == _settingsWindow) { hub.Show(); hub.Activate(); }
        }
    }

    async Task<(string? Hex, Color Color)> PickColorAsync()
    {
        if (_picking) return (null, default);
        _picking = true;
        try
        {
            // Close first, and give the notch a moment to shrink, so what was under it can be picked too.
            EndTyping();
            ShowTool(Tool.None);
            _hovered = false;
            ApplyState(animate: false);
            await Task.Delay(250);

            var (picked, swatch) = await PickFromScreenAsync();
            if (picked == null) return (null, default);
            _lastColor = (picked, swatch);
            Achieve(AchievementBook.Colors);
            bool copied = false;
            try
            {
                if (Clipboard is { } clipboard) { await clipboard.SetTextAsync(picked); copied = true; }
            }
            catch (Exception ex) when (ex is not OutOfMemoryException) { Diag.Log("Color picker clipboard: " + ex.GetType().Name); }
            ShowPeek(SwatchGlyph, copied ? picked : picked + " (clipboard busy)", L10n.T("copied"), Dim, seconds: 4,
                glyphBrush: new SolidColorBrush(swatch).ToImmutable());
            return (picked, swatch);
        }
        finally { _picking = false; }
    }

    /// <summary>Reads the screen once and lets you click a pixel: its hex code and colour, or null when cancelled.</summary>
    async Task<(string? Hex, Color Color)> PickFromScreenAsync()
    {
        var screen = ChosenScreen() ?? Screens.Primary ?? (Screens.All.Count > 0 ? Screens.All[0] : null);
        if (screen == null) return (null, default);
        var bounds = screen.Bounds;
        var shot = await _screen.CaptureAsync(bounds.X, bounds.Y, bounds.Width, bounds.Height);
        if (shot == null || shot.Width <= 0 || shot.Height <= 0)
        {
            ShowPeek(SwatchGlyph, L10n.T("Can't pick colors right now"), "", null);
            return (null, default);
        }
        var picker = new ColorPickerWindow(shot, bounds, screen.Scaling);
        var done = new TaskCompletionSource<(string? Hex, Color Color)>();
        picker.Done += (hex, color) => done.TrySetResult((hex, color));
        picker.Show();
        return await done.Task;
    }
}

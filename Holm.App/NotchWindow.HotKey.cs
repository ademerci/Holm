using System;
using System.Diagnostics;
using Avalonia.Threading;
using Holm.Platform;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The keyboard shortcut (Ctrl+H unless chosen in Settings › General) opens the notch from anywhere, and closes it again
/// (the WPF app's MainWindow.HotKey.cs). The system hands the combination to Holm alone while it is registered.
/// With "Hide the notch" on, the notch is out of sight entirely (pop-outs too) and the mouse doesn't open it: the
/// shortcut shows it open, and closing it (the shortcut, Esc, a click elsewhere) hides it again.
/// </summary>
public sealed partial class NotchWindow
{
    IHotKeyPlatform _hotKey = null!;
    /// <summary>Hidden notch: shown now because the shortcut opened it.</summary>
    bool _shownByShortcut;
    /// <summary>The shortcut couldn't be registered: a hidden notch stays visible, or nothing could ever open it.</summary>
    bool _hotKeyFailed;
    DispatcherTimer? _fade;

    HotKeyCombo Shortcut => HotKeyCombo.Parse(_settings.HotKeyCombo);

    /// <summary>The notch is hidden on purpose right now (not for a fullscreen app).</summary>
    bool HiddenByChoice => _settings.HideNotch && !_shownByShortcut && !_hotKeyFailed;

    void InitHotKey(IPlatformServices platform)
    {
        _hotKey = platform.HotKey;
        _hotKey.Pressed += () => Dispatcher.UIThread.Post(ToggleFromKeyboard);
    }

    void StartHotKey()
    {
        _hotKey.Stop();
        _hotKeyFailed = false;
        // With the notch hidden, the shortcut is the only way in: on whatever the switch says.
        if (!_settings.HotKey && !_settings.HideNotch) return;
        if (_hotKey.Start(Shortcut)) return;
        Diag.Log($"{Shortcut} is taken by another app");
        _hotKeyFailed = true;
        if (_settings.HideNotch)
            ShowPeek("", L10n.Format("{0} is taken by another app", Shortcut), L10n.T("The notch stays visible · choose another shortcut in Settings"), null, seconds: 8);
    }

    /// <summary>The shortcut: open the notch, or close it if it's open.</summary>
    void ToggleFromKeyboard()
    {
        _expandDelay.Stop();
        _collapseDelay.Stop();
        if (_settings.HideNotch && !_hovered)
        {
            if (_hiddenForFullscreen) return;
            _shownByShortcut = true;
            ClearPopOuts(); // nothing left over from before shows on the way in
            ShowNotchWindow(fadeIn: true);
            SetExpanded(true);
            return;
        }
        if (_hovered)
        {
            EndTyping();
            SetExpanded(false); // hidden mode: hides the window again once it has closed
        }
        else SetExpanded(true); // stays open until the shortcut again or the mouse comes and goes
    }

    /// <summary>
    /// Called when the notch has just closed: a hidden notch fades out while it shrinks, then goes out of sight. No
    /// pop-out comes back on the way out (they were cleared, and none start while it's hidden).
    /// </summary>
    void HideAgainAfterCollapse()
    {
        if (!_settings.HideNotch || !_shownByShortcut) return;
        _shownByShortcut = false;
        ClearPopOuts();
        FadeWindow(to: 0, ms: 220, done: () =>
        {
            if (!HiddenByChoice || _hovered) { Opacity = 1; return; } // opened again meanwhile
            Hide();
            Opacity = 1; // ready for the next time, while out of sight
        });
    }

    /// <summary>Any peek, message or idle task card on its way: gone, so it can't show over the opening or closing notch.</summary>
    void ClearPopOuts()
    {
        _peekTimer.Stop();
        _peekActive = false;
        _peekMessage = false;
        _volumeTimer.Stop();
        _volumePeek = false;
        if (_taskVisible && !_busy && _streamOffer == null)
        {
            _taskHide.Stop();
            _primaryAction = _secondaryAction = _extraAction = null;
            StopTaskGif();
            _taskGif = null;
            _taskVisible = false;
        }
    }

    void ShowNotchWindow(bool fadeIn = false)
    {
        if (IsVisible) { if (fadeIn && Opacity < 1) FadeWindow(to: 1, ms: 160); return; }
        if (fadeIn && _settings.Animations) Opacity = 0;
        Show();
        PositionWindow();
        if (TryGetPlatformHandle() is { } handle) _platform.MakeOverlay(handle.Handle);
        UpdateHitRegion(_shapeW, _shapeH, _shapeScale);
        if (fadeIn) FadeWindow(to: 1, ms: 160);
    }

    /// <summary>The whole notch window fades (ease-out), alongside the notch's own spring; at once without animations.</summary>
    void FadeWindow(double to, int ms, Action? done = null)
    {
        _fade?.Stop();
        _fade = null;
        if (!_settings.Animations) { Opacity = to; done?.Invoke(); return; }
        double from = Opacity;
        var clock = Stopwatch.StartNew();
        var fade = _fade = new DispatcherTimer(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(15) };
        fade.Tick += (_, _) =>
        {
            double t = Math.Min(1, clock.Elapsed.TotalMilliseconds / ms);
            double eased = 1 - Math.Pow(1 - t, 3);
            Opacity = from + (to - from) * eased;
            if (t < 1) return;
            fade.Stop();
            if (_fade == fade) _fade = null;
            done?.Invoke();
        };
        fade.Start();
    }

    /// <summary>Shows or hides the notch as "Hide the notch" says (at start, and when the switch or the shortcut changes).</summary>
    void ApplyHideNotch()
    {
        if (_hiddenForFullscreen) return;
        if (HiddenByChoice)
        {
            if (_hovered) SetExpanded(false);
            ClearPopOuts();
            ApplyState(animate: false);
            Hide();
        }
        else
        {
            _fade?.Stop();
            _fade = null;
            Opacity = 1;
            ShowNotchWindow();
        }
    }

    void SetHotKey(bool on)
    {
        _settings.HotKey = on;
        _settings.Save();
        StartHotKey();
    }

    void SetHideNotch(bool on)
    {
        _settings.HideNotch = on;
        _settings.Save();
        _shownByShortcut = false;
        StartHotKey();
        ApplyHideNotch();
        Diag.Log(on ? $"Notch hidden; {Shortcut} shows it" : "Notch visible again");
    }

    /// <summary>Settings › General › Change: records a new shortcut, registers it, and keeps the old one if it is taken.</summary>
    async void ChangeShortcut()
    {
        var old = Shortcut;
        _hotKey.Stop(); // pressing the old one in the dialog must not toggle the notch
        try
        {
            var picked = await ShortcutWindow.AskAsync(_settingsWindow, old);
            if (picked == null || picked == old) { StartHotKey(); return; }
            _settings.HotKeyCombo = picked.ToString();
            StartHotKey();
            if (_hotKeyFailed)
            {
                _settings.HotKeyCombo = old.ToString();
                StartHotKey();
                ShowPeek("", L10n.Format("{0} is taken by another app", picked), L10n.Format("The shortcut stays {0}", old), null, seconds: 6);
                return;
            }
            _settings.Save();
            Diag.Log($"Shortcut is now {picked}");
            if (!HiddenByChoice) ShowPeek("", L10n.Format("Shortcut: {0}", picked), L10n.T("Opens and closes the notch from anywhere"), null, seconds: 4);
        }
        catch (Exception ex)
        {
            Diag.Error(ex);
            StartHotKey();
        }
    }
}

using System;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Holm.App.Controls;
using WinNotch;

namespace Holm.App;

public sealed partial class NotchWindow
{
    readonly WinterVillage _winterVillage = new(), _largeWinterVillage = new() { HorizontalAlignment = HorizontalAlignment.Center };
    readonly TextBlock _winterCountdown = WinterCountdown(), _largeWinterCountdown = WinterCountdown(HorizontalAlignment.Center);
    Snowfall? _snowfall;
    DateTime? _sleighUntil;
    DateTime? _selfTestWinterNow;
    WinterFeature _shownWinter;
    bool _beamTransferProgress;

    static TextBlock WinterCountdown(HorizontalAlignment alignment = HorizontalAlignment.Left) => new()
    {
        IsVisible = false, IsHitTestVisible = false, HorizontalAlignment = alignment, FontSize = 11,
        FontWeight = FontWeight.SemiBold, Foreground = Look.Ink, Margin = new Thickness(0, 4, 0, 0),
        FontFeatures = new FontFeatureCollection { FontFeature.Parse("tnum") },
    };

    DateTime WinterNow => _selfTestWinterNow ?? DateTime.Now;

    bool WinterEffectsAllowed => SelfTestFolder == null || _selfTestWinterNow.HasValue;

    WinterFeature WinterFeaturesAt(DateTime now) => WinterEffectsAllowed
        ? Winter.Active(_settings.WinterFeatures, now) : WinterFeature.None;

    void UpdateWinter()
    {
        if (RefreshWinter(WinterNow, _state) && _state == NotchState.Expanded)
            ApplyState(animate: true);
    }

    bool RefreshWinter(DateTime now, NotchState state)
    {
        var active = WinterFeaturesAt(now);
        var changed = active ^ _shownWinter;
        _shownWinter = active;
        bool visible = _opened && !_hiddenForFullscreen;
        bool expanded = visible && state == NotchState.Expanded;
        if ((changed & (WinterFeature.MediaColors | WinterFeature.FrostedProgress)) != 0 && _info is { } media)
            RefreshMediaColors(media);
        if (changed.HasFlag(WinterFeature.TimerCandle))
        {
            RefreshTimerCandle();
            RefreshFocumonCandle();
        }
        if (changed.HasFlag(WinterFeature.BeamRibbon)) RefreshTaskRibbon();

        bool village = active.HasFlag(WinterFeature.Village);
        bool newYearsEve = now.Month == 12 && now.Day == 31;
        bool newYearsDay = now.Month == 1 && now.Day == 1;
        bool countdown = active.HasFlag(WinterFeature.NewYearCountdown) && (newYearsEve || newYearsDay);
        bool clockResized = _winterVillage.IsVisible != village || _winterCountdown.IsVisible != countdown;
        _winterVillage.IsVisible = _largeWinterVillage.IsVisible = village;
        _winterCountdown.IsVisible = _largeWinterCountdown.IsVisible = countdown;
        if (countdown)
        {
            string label = newYearsEve
                ? L10n.Format("New Year in {0}", WinterTimeRemaining(now))
                : L10n.T("Happy New Year!");
            if (_winterCountdown.Text != label) _winterCountdown.Text = _largeWinterCountdown.Text = label;
        }

        bool animate = _settings.Animations;
        bool sleighDay = now.Month == 12 && now.Day == 24 && active.HasFlag(WinterFeature.Sleigh);
        if (!expanded || !sleighDay) _sleighUntil = null;
        if (expanded && sleighDay && _settings.WinterSleighSeen != DateOnly.FromDateTime(now))
        {
            _settings.WinterSleighSeen = DateOnly.FromDateTime(now);
            _settings.Save();
            _sleighUntil = now.AddSeconds(6);
        }

        int flakes = active.HasFlag(WinterFeature.Snowfall)
            ? Winter.Flakes(active.HasFlag(WinterFeature.LocalWeather), _settings.Weather ? _weather?.Kind : null) : 0;
        var sharedScene = new WinterScene(flakes, animate, active.HasFlag(WinterFeature.SnowTrim),
            active.HasFlag(WinterFeature.Lights), Sleigh: false, Sparkle: false);
        _settingsWindow?.SetWinterAppearance(sharedScene, ShowWinterHat);

        var scene = expanded ? sharedScene with
        {
            Sleigh = _sleighUntil is { } until && now < until,
            Sparkle = newYearsDay && now.Second < 10 && active.HasFlag(WinterFeature.MidnightSparkle),
        } : default;
        if (scene.Visible && _snowfall == null)
        {
            // The cover layers use z-indexes 1 and 2. The controls are in a separate panel over this backdrop.
            _snowfall = new Snowfall { ZIndex = 4, FullWidthLights = true };
            _backdrop.Children.Add(_snowfall);
        }
        _snowfall?.SetScene(scene);
        return clockResized;
    }

    static string WinterTimeRemaining(DateTime now)
    {
        var left = TimeSpan.FromSeconds(Math.Ceiling((now.Date.AddDays(1) - now).TotalSeconds));
        return $"{(int)left.TotalHours:00}:{left.Minutes:00}:{left.Seconds:00}";
    }

    void RefreshMediaColors(MediaInfo info)
    {
        IBrush regular = Look.Current.Wash ? new SolidColorBrush(info.Accent).ToImmutable() : Look.Accent;
        bool icy = _shownWinter.HasFlag(WinterFeature.MediaColors);
        var accent = icy ? (info.Art == null ? WinterArt.Ice : new SolidColorBrush(WinterArt.IcyAccent(info.Accent)).ToImmutable()) : regular;
        foreach (var bar in _bars) bar.Fill = accent;
        _progress.Fill = accent;
        _progress.Frosted = _shownWinter.HasFlag(WinterFeature.FrostedProgress);
        if (!Look.Current.Wash) _volSlider.Fill = regular;
        _shuffleIcon.Foreground = info.Shuffle == true ? accent : Faint;
        _repeatIcon.Foreground = info.Repeat is 1 or 2 ? accent : Faint;
        RefreshLyricsSurface(info);
    }

    void RefreshTaskRibbon() => _taskProgress.Fill = _beamTransferProgress && _shownWinter.HasFlag(WinterFeature.BeamRibbon)
        ? WinterArt.Ribbon : ShareBlue;

    bool ShowWinterHat => WinterEffectsAllowed && WinterNow.Month == 12 && _settings.WinterSidebarHat;

    SettingsGroup WinterSettings()
    {
        SettingsSwitch Toggle(string label, string glyph, string help, WinterFeature feature)
            => Switch(L10n.T(label), glyph, L10n.T(help), s => s.WinterFeatures.HasFlag(feature), on =>
            {
                _settings.WinterFeatures = on ? _settings.WinterFeatures | feature : _settings.WinterFeatures & ~feature;
                _settings.Save();
                UpdateWinter();
                ShowVerity();
            });

        return new SettingsGroup("winter", L10n.T("Winter"), "", Color.FromRgb(0x26, 0x68, 0x80),
            L10n.T("Choose winter effects for any design."), new[]
            {
                Toggle("Falling snow", "\uE708", "Snow drifts inside Settings and the expanded notch, including during playback.", WinterFeature.Snowfall),
                Toggle("Snow along the bottom", "\uE708", "A thin layer of snow along the bottom of Settings and the open notch.", WinterFeature.SnowTrim),
                Toggle("Match local weather", "\uE706", "Adjust falling snow to the weather Holm already shows.", WinterFeature.LocalWeather),
                Toggle("Warm string lights", "\uE734", "Steady amber lights along the top edges of Settings and the open notch.", WinterFeature.Lights),
                Switch(L10n.T("Santa hat"), "\uE734", L10n.T("Put a red Santa hat on the Holm icon in the sidebar."),
                    s => s.WinterSidebarHat, on => { _settings.WinterSidebarHat = on; _settings.Save(); UpdateWinter(); }),
                Toggle("Verity's Santa hat", "\uE734", "Put a Santa hat on Verity when Verity is enabled.", WinterFeature.VerityHat),
                Toggle("Verity's paw prints", "\uE76E", "Verity leaves little tracks when animations are enabled.", WinterFeature.PawPrints),
                Toggle("Verity's snowball", "\uE76E", "Pet Verity to toss a tiny snowball when animations are enabled.", WinterFeature.Snowball),
                Toggle("Winter village", "\uE734", "Light up a row of tiny houses below the clock.", WinterFeature.Village),
                Toggle("New Year's countdown", "\uE916", "Count down to local midnight on December 31.", WinterFeature.NewYearCountdown),
                Toggle("Midnight sparkle", "\uE734", "Show a short sparkle at the start of January 1.", WinterFeature.MidnightSparkle),
                Toggle("Christmas Eve sleigh", "\uE734", "A sleigh crosses the first time you open the notch on December 24.", WinterFeature.Sleigh),
                Toggle("Winter music colors", "\uE790", "Blend the album art's accent with an icy tint.", WinterFeature.MediaColors),
                Toggle("Frosted progress bar", "\uE8D6", "Add a rim of frost to the expanded player's seek bar.", WinterFeature.FrostedProgress),
                Toggle("Beam transfer ribbon", "\uE724", "Turn the Beam transfer progress bar into a festive ribbon.", WinterFeature.BeamRibbon),
                Toggle("Timer candle", "\uE916", "Show a small candle on Holm timers and Focumon focus sessions.", WinterFeature.TimerCandle),
            }, WinterArt.Snowflake);
    }
}

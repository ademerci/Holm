using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Holm.Platform;
using WinNotch;
using WinNotch.Account;
using WinNotch.Notify;

namespace Holm.App;

/// <summary>
/// A run without a person, for CI on each system: <c>HOLM_SELFTEST=folder</c> starts the app as usual, opens the
/// notch by itself, reads what the backend offers, saves a picture of the closed and the open notch into the folder
/// and quits with exit code 0. A native call declared wrong crashes the process instead, and a picture that differs
/// from another system's shows where the look drifted apart.
/// </summary>
public sealed partial class NotchWindow
{
    static readonly string? SelfTestFolder = Environment.GetEnvironmentVariable("HOLM_SELFTEST") is { Length: > 0 } f ? f : null;
    List<long>? _selfTestMotionFrames;

    void StartSelfTest()
    {
        if (SelfTestFolder == null) return;
        _ = RunSelfTestAsync(SelfTestFolder);
    }

    async Task RunSelfTestAsync(string folder)
    {
        int exitCode = 0;
        try
        {
            Directory.CreateDirectory(folder);
            await Task.Delay(2500);
            if (Environment.GetEnvironmentVariable("HOLM_SELFTEST_WINTER_ONLY") == "1")
            {
                await SnapshotWinterAsync(folder);
                Console.WriteLine("Winter checks passed.");
                Dispatcher.UIThread.Post(() => { Close(); Environment.Exit(0); });
                return;
            }
            _hovered = false;
            ApplyState(animate: false);
            if (_expandedView.IsVisible)
                throw new InvalidOperationException("The closed notch still lays out the expanded view.");
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "closed.png"));
            SnapshotNotificationBadges(folder);
            CheckNotificationRestart();
            CheckMediaButtonAlignment();
            CheckPhoneActionsFit();
            var aiIcons = new StackPanel { Orientation = Avalonia.Layout.Orientation.Horizontal, Spacing = 4 };
            foreach (var preset in AiPresets) aiIcons.Children.Add(AiTile(preset.Key, BadgeLogoSize)!);
            SnapshotIconStrip(aiIcons, folder, "ai-launcher-icons.png");
            // Verity at her sizes in the notch and big: awake, asleep, hungry, surprised, cheering and chewing, on the notch's black.
            var verity = new StackPanel { Orientation = Avalonia.Layout.Orientation.Horizontal, Spacing = 8, Background = Avalonia.Media.Brushes.Black };
            foreach (var (size, mood, cue, chewing) in new[]
            {
                (16.0, WinNotch.VerityMood.Awake, VerityCue.None, false), (30.0, WinNotch.VerityMood.Awake, VerityCue.None, false),
                (96.0, WinNotch.VerityMood.Awake, VerityCue.None, false), (96.0, WinNotch.VerityMood.Asleep, VerityCue.None, false),
                (96.0, WinNotch.VerityMood.Hungry, VerityCue.None, false), (96.0, WinNotch.VerityMood.Awake, VerityCue.Surprised, false),
                (96.0, WinNotch.VerityMood.Awake, VerityCue.Cheer, false), (96.0, WinNotch.VerityMood.Awake, VerityCue.None, true),
            })
            {
                var face = new Holm.App.Controls.VerityFace { Width = size, Height = size, Mood = mood, Chewing = chewing, VerticalAlignment = Avalonia.Layout.VerticalAlignment.Bottom };
                if (cue != VerityCue.None) face.Express(cue);
                verity.Children.Add(face);
            }
            SnapshotIconStrip(verity, folder, "verity.png");
            // And moving: a leap with its somersault and the hops after it, one pose every tenth of a second.
            var roam = new WinNotch.VerityRoam(480, 30, new Random(4));
            roam.Jump();
            var moves = new StackPanel { Orientation = Avalonia.Layout.Orientation.Horizontal, Background = Avalonia.Media.Brushes.Black };
            for (int frame = 0; frame < 36; frame++)
            {
                for (int i = 0; i < 3; i++) roam.Step(1 / 30.0, WinNotch.VerityMood.Awake);
                if (frame % 2 == 1) continue;
                var face = new Holm.App.Controls.VerityFace { Width = 30, Height = 30, Margin = new Thickness(2, 34 - roam.Lift, 2, roam.Lift) };
                face.Pose(roam.Squash, roam.Angle, roam.Gaze);
                moves.Children.Add(face);
            }
            SnapshotIconStrip(moves, folder, "verity-moves.png");

            var motionFrames = new List<long>();
            _selfTestMotionFrames = motionFrames;
            _hovered = true;
            ApplyState(animate: true);
            await Task.Delay(3000);
            _selfTestMotionFrames = null;
            // An actual pointer can enter or leave the notch while the app is posing.
            _hovered = true;
            ApplyState(animate: false);
            // A snap can release the opening headroom. X11 reports the new client width asynchronously.
            if (Math.Abs(ClientSize.Width - Width) * RenderScaling >= 1)
                await Task.Delay(200);
            if (!_expandedView.IsVisible || _phoneView.IsVisible)
                throw new InvalidOperationException("The open notch has the wrong views in layout.");
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "open.png"));
            CheckColorPickerShortcut();
            CheckWeatherLocationWhilePlaying();
            CheckExpandedVolumeFeedback();
            await CheckWideSpringFrameAsync();
            CheckOpeningContentSteady();
            await CheckVerityPlacementAsync(folder);
            CheckReminderListScrolls();
            await SnapshotAiUsageAsync(folder);
            // The Beam tool's page: send and receive.
            ShowTool(Tool.Beam);
            ApplyState(animate: false);
            await Task.Delay(800); // the page fades in
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "beam.png"));
            // The search tool's page: the field and the engines under it. A self-test never saves the switch.
            bool webSearch = _settings.WebSearch;
            _settings.WebSearch = true;
            RefreshToolBar();
            ShowTool(Tool.Search);
            ApplyState(animate: false);
            await Task.Delay(800);
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "search.png"));
            _settings.WebSearch = webSearch;
            RefreshToolBar();
            await SnapshotCalculatorAsync(folder);
            ShowTool(Tool.None);
            ApplyState(animate: false);
            await SnapshotWinterAsync(folder);
            await SnapshotHubAsync(folder);

            // The Account page as someone signed out sees it. A self-test never signs in; its account file would sit in the folder.
            _account ??= new AccountService(_settings, _achievements, _friends, action => Dispatcher.UIThread.InvokeAsync(action).GetTask(), folder);
            ShowHub(AccountPage.Key);
            await Task.Delay(1500);
            if (_settingsWindow is { } hub)
            {
                using var picture = new RenderTargetBitmap(new PixelSize((int)hub.Bounds.Width, (int)hub.Bounds.Height));
                picture.Render(hub);
                picture.Save(Path.Combine(folder, "account.png"), new PngBitmapEncoderOptions());
            }

            bool volume = _audio.TryGetVolume(out float level, out bool muted);
            var power = _powerPlatform.Read();
            var report = string.Join(Environment.NewLine,
                $"system: {Environment.OSVersion} ({System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture})",
                $"backend: {_platform.GetType().Name}",
                $"scaling: {RenderScaling}",
                DescribeMotionFrames(motionFrames),
                $"volume: {(volume ? $"{level:0.00}{(muted ? " muted" : "")}" : "none")}",
                $"meter: {(_audio.MeterWorking ? "follows the sound" : "bounces")}",
                $"battery: {(power.HasBattery ? $"{power.Percent} %{(power.OnAc ? ", plugged in" : "")}" : "none")}",
                $"media: {(_info == null ? "nothing playing" : $"{_info.Title} ({_info.App})")}",
                $"state: {_state}, shape {_shapeW} x {_shapeH}",
                // Where the notch sits in the window: pictures from two systems only match when this does.
                $"window: {Bounds.Width:0.#} x {Bounds.Height:0.#}, root at {_root.TranslatePoint(new Point(0, 0), this)}, island {_island.Bounds}",
                $"corners: {Corners(folder)}");
            File.WriteAllText(Path.Combine(folder, "report.txt"), report + Environment.NewLine);
            Console.WriteLine(report);
        }
        catch (Exception e)
        {
            Console.Error.WriteLine("Self-test failed: " + e);
            exitCode = 1;
        }
        Dispatcher.UIThread.Post(() => { Close(); Environment.Exit(exitCode); });
    }

    void CheckColorPickerShortcut()
    {
        if (_home.IsHidden(HomeLayout.Tools)) return;

        bool expected = _settings.ColorPicker && !_home.IsToolHidden(HomeLayout.ColorPicker);
        if (_colorPickerBtn.IsEffectivelyVisible != expected)
            throw new InvalidOperationException("The toolbar color picker does not follow the start page settings.");

        foreach (var button in new[] { _colorPickerBtn, _settingsToolBtn, _beamToolBtn, _aiToolBtn }.Where(b => b.IsEffectivelyVisible))
        {
            var center = button.TranslatePoint(new Point(button.Bounds.Width / 2, button.Bounds.Height / 2), this);
            var hit = center is { } point ? this.InputHitTest(point) as Visual : null;
            if (hit == null || (hit != button && !hit.GetVisualAncestors().Contains(button)))
                throw new InvalidOperationException($"The toolbar button '{ToolTip.GetTip(button)}' at {center} cannot receive a click (hit {hit?.GetType().Name ?? "nothing"}).");
        }
    }

    async Task SnapshotWinterAsync(string folder)
    {
        var previousMedia = _info;
        bool mediaEnabled = _settings.MediaControls, animationsEnabled = _settings.Animations;
        bool expanded = _hovered, verity = _settings.ShowVerity, closedVerity = _settings.VerityInClosedNotch;
        var timer = _timer;
        var focumon = _focumon;
        bool focumonEnabled = _settings.Focumon;
        bool winterHat = _settings.WinterSidebarHat;
        var features = _settings.WinterFeatures;
        var sleighSeen = _settings.WinterSleighSeen;
        var cover = new RenderTargetBitmap(new PixelSize(32, 32));
        Closed += (_, _) => cover.Dispose();
        using (var drawing = cover.CreateDrawingContext())
            drawing.FillRectangle(Look.VerticalGradient((0xFF284669, 0), (0xFF172236, 1)), new Rect(0, 0, 32, 32));

        _media.Changed -= OnMediaChanged;
        try
        {
            _selfTestWinterNow = new DateTime(2026, 12, 31, 23, 59, 12);
            _settings.WinterSidebarHat = true;
            _settings.WinterFeatures = Winter.Defaults;
            _settings.MediaControls = _settings.Animations = _settings.ShowVerity = true;
            _info = new MediaInfo
            {
                Title = "Winter Lights", IsPlaying = true, Art = cover, Backdrop = cover,
                CanPlayPause = true, CanPrevious = true, CanNext = true,
                Accent = Avalonia.Media.Color.FromRgb(78, 148, 212),
                Position = TimeSpan.FromSeconds(64), Duration = TimeSpan.FromSeconds(192),
            };
            RefreshMediaUi();
            _hovered = true;
            ApplyState(animate: false);
            await Task.Delay(800); // the player and its cover wash fade in
            _hovered = true;
            ApplyState(animate: false);
            FreezeForPicture();
            UpdateMediaClock(WinterNow);
            if (!_mediaPanel.IsEffectivelyVisible || _snowfall?.IsEffectivelyVisible != true
                || _snowfall.ZIndex <= Math.Max(_artLayerA.ZIndex, _artLayerB.ZIndex))
                throw new InvalidOperationException("Snow should be visible over the cover while media is playing in the expanded notch.");
            if (!_progress.Frosted || !_verityLane.Face.WearsSantaHat || _snowfall.Scene is not { Flakes: > 0, Lights: true, SnowTrim: true, Moving: true })
                throw new InvalidOperationException("The winter player is missing its frosted bar, Verity's hat, lights or snow.");
            Snapshot(Path.Combine(folder, "snow.png"));

            _settings.Animations = false;
            _settings.VerityInClosedNotch = true;
            _hovered = false;
            ApplyState(animate: false);
            UpdateLayout();
            if (!_verityCompact.IsEffectivelyVisible || !_verityCompact.WearsSantaHat)
                throw new InvalidOperationException("Verity should also wear the Santa hat in the closed player.");
            Snapshot(Path.Combine(folder, "winter-verity-compact.png"));
            _hovered = true;

            _info = null;
            _timer = new Countdown(TimeSpan.FromMinutes(25), DateTime.UtcNow);
            ShowTimer();
            RefreshMediaUi();
            SetClockView(true, animate: false);
            ApplyState(animate: false);
            await Dispatcher.UIThread.InvokeAsync(UpdateLayout, DispatcherPriority.Render);
            if (!_largeWinterVillage.IsEffectivelyVisible || !_largeWinterCountdown.IsEffectivelyVisible
                || _largeWinterCountdown.Text != L10n.Format("New Year in {0}", "00:00:48") || !_timerRowCandle.IsVisible)
                throw new InvalidOperationException("The winter clock is missing its countdown, village or timer candle.");
            if (_snowfall.Scene is not { Visible: true, Moving: false })
                throw new InvalidOperationException("Winter decorations should be still when animations are off.");
            Snapshot(Path.Combine(folder, "winter-clock.png"));

            _focumon = new FocumonStatus("Test", null, FocumonPhase.Focus, true, DateTime.UtcNow.AddMinutes(5), DateTime.UtcNow);
            _settings.Focumon = true;
            RefreshFocumonCandle();
            if (!_focumonCandle.IsVisible) throw new InvalidOperationException("The Focumon timer is missing its candle.");
            SetClockView(false, animate: false);

            _selfTestWinterNow = new DateTime(2027, 1, 1, 0, 0, 3);
            ApplyState(animate: false);
            if (!_snowfall.Scene.Sparkle || _snowfall.Scene.Flakes != 0)
                throw new InvalidOperationException("The new year should start with a sparkle.");

            _selfTestWinterNow = new DateTime(2026, 12, 24, 18, 0, 0);
            _settings.WinterSleighSeen = null;
            ApplyState(animate: false);
            if (_sleighUntil == null || _settings.WinterSleighSeen != new DateOnly(2026, 12, 24))
                throw new InvalidOperationException("The Christmas Eve sleigh didn't run.");
            _hovered = false;
            ApplyState(animate: false);
            _hovered = true;
            ApplyState(animate: false);
            if (_sleighUntil != null) throw new InvalidOperationException("The Christmas Eve sleigh ran twice.");

            ShowTask("\uE724", ShareBlue, "Sending test file", "50%", 0.5, null, null, beamTransfer: true);
            if (!ReferenceEquals(_taskProgress.Fill, Holm.App.Controls.WinterArt.Ribbon))
                throw new InvalidOperationException("The Beam transfer is missing its ribbon.");
            HideTask();
            await CheckWinterSettingsAsync(folder);
        }
        finally
        {
            if (_settingsWindow?.Page == "winter") _settingsWindow.Close();
            _selfTestWinterNow = null;
            _settings.WinterSidebarHat = winterHat;
            _settings.WinterFeatures = features;
            _settings.WinterSleighSeen = sleighSeen;
            _settings.ShowVerity = verity;
            _settings.VerityInClosedNotch = closedVerity;
            _timer = timer;
            _focumon = focumon;
            _settings.Focumon = focumonEnabled;
            ShowTimer();
            _settings.MediaControls = mediaEnabled;
            _settings.Animations = animationsEnabled;
            _info = previousMedia;
            _hovered = expanded;
            _media.Changed += OnMediaChanged;
            RefreshMediaUi();
            ApplyState(animate: false);
        }
    }

    async Task CheckWinterSettingsAsync(string folder)
    {
        ShowHub("winter");
        await Task.Delay(400);
        var hub = _settingsWindow ?? throw new InvalidOperationException("Winter settings didn't open.");
        var controls = hub.GetVisualDescendants().OfType<Control>().Where(c => c.IsEffectivelyVisible).ToArray();
        var hat = controls.OfType<Holm.App.Controls.SantaHat>().Single();
        var backdrop = controls.OfType<Holm.App.Controls.Snowfall>().Single();
        var snowflake = controls.OfType<Avalonia.Controls.Shapes.Path>()
            .SingleOrDefault(c => ReferenceEquals(c.Data, Holm.App.Controls.WinterArt.Snowflake));
        var switches = controls.OfType<ToggleSwitch>().ToArray();
        var apply = controls.OfType<Button>().Single(b => Equals(b.Content, L10n.T("Apply")));
        if (switches.Length != Enum.GetValues<WinterFeature>().Length || switches.Any(s => !s.IsOn)
            || controls.OfType<ComboBox>().Any() || snowflake == null || !hat.IsEffectivelyVisible)
            throw new InvalidOperationException("Winter should show a sidebar snowflake, a Santa hat and individual switches.");
        if (hat.HorizontalAlignment != Avalonia.Layout.HorizontalAlignment.Left || hat.Width != 38
            || hat.RenderTransform is not Avalonia.Media.ScaleTransform { ScaleX: -1, ScaleY: 1 })
            throw new InvalidOperationException("The larger Santa hat should face left over the existing sidebar logo.");
        if (backdrop.IsHitTestVisible || backdrop.Scene is not { Flakes: > 0, SnowTrim: true, Lights: true, Moving: false })
            throw new InvalidOperationException("Settings should show the shared snow, bulbs and trim, including in reduced motion.");

        hub.Navigate("general");
        await Task.Delay(150); // let the new page join the visual tree
        hub.UpdateLayout();
        var animations = hub.GetVisualDescendants().OfType<ToggleSwitch>()
            .Single(s => s.IsEffectivelyVisible && AutomationProperties.GetName(s) == L10n.T("Animations"));
        animations.RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = Key.Space });
        apply.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!backdrop.IsEffectivelyVisible || !backdrop.Scene.Moving)
            throw new InvalidOperationException("The shared effects should animate on other Settings pages when animations are enabled.");
        hub.Navigate("winter");
        await Task.Delay(150);
        hub.UpdateLayout();

        using var picture = new RenderTargetBitmap(new PixelSize((int)hub.Bounds.Width, (int)hub.Bounds.Height));
        picture.Render(hub);
        picture.Save(Path.Combine(folder, "winter-settings.png"), new PngBitmapEncoderOptions());

        var snow = switches.Single(s => AutomationProperties.GetName(s) == L10n.T("Falling snow"));
        snow.RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = Key.Space });
        switches.Single(s => AutomationProperties.GetName(s) == L10n.T("Santa hat"))
            .RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = Key.Space });
        apply.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (_settings.WinterFeatures.HasFlag(WinterFeature.Snowfall) || _settings.WinterSidebarHat || hat.IsEffectivelyVisible
            || backdrop.Scene is not { Flakes: 0, SnowTrim: true, Lights: true, Moving: false })
            throw new InvalidOperationException("The falling snow, trim, bulbs and sidebar hat switches should work independently.");
        if (!_verityLane.Face.WearsSantaHat)
            throw new InvalidOperationException("The sidebar hat switch must leave Verity's Santa hat on.");

        switches.Single(s => AutomationProperties.GetName(s) == L10n.T("Verity's Santa hat"))
            .RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = Key.Space });
        apply.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (_settings.WinterFeatures.HasFlag(WinterFeature.VerityHat) || _verityIdle.WearsSantaHat
            || _verityCompact.WearsSantaHat || _verityLane.Face.WearsSantaHat)
            throw new InvalidOperationException("Verity's Santa hat switch should turn off the hat in every notch view.");

        var lights = switches.Single(s => AutomationProperties.GetName(s) == L10n.T("Warm string lights"));
        lights.RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = Key.Space });
        apply.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        var trimOnly = backdrop.Scene;
        if (trimOnly is not { Flakes: 0, SnowTrim: true, Lights: false })
            throw new InvalidOperationException("Turning off the light bulbs should leave the snow trim.");

        hub.Close();
        if (backdrop.Scene.Visible) throw new InvalidOperationException("Closing Settings should stop its decorative scene.");
        _hovered = true;
        ApplyState(animate: false);
        if (!_winterVillage.IsVisible || _snowfall?.Scene != trimOnly)
            throw new InvalidOperationException("The expanded notch should pick up the same changes made in Settings.");
    }

    void CheckWeatherLocationWhilePlaying()
    {
        var info = _info;
        bool weatherEnabled = _settings.Weather, mediaEnabled = _settings.MediaControls;
        try
        {
            _info = new MediaInfo { Title = "Playing for the weather check", IsPlaying = true };
            _settings.Weather = _settings.MediaControls = true;
            RefreshHomePlayer();
            ChoosePlace();
            if (!_weatherBox.IsEffectivelyVisible || _mediaPanel.IsVisible)
                throw new InvalidOperationException("The weather location field is hidden behind the media view.");
            EndTyping();
            EndChoosingPlace();
            if (!_mediaPanel.IsVisible || _weatherSetup.IsVisible)
                throw new InvalidOperationException("Closing the location picker did not restore the media view.");
        }
        finally
        {
            EndTyping();
            _settings.Weather = weatherEnabled;
            _settings.MediaControls = mediaEnabled;
            _info = info;
            EndChoosingPlace();
            RefreshMediaUi();
            ShowWeather();
            ApplyState(animate: false);
        }
    }

    static void CheckNotificationRestart()
    {
        var now = DateTimeOffset.UtcNow;
        var yesterday = new SystemNotification(1, "Discord", "Discord", new[] { "Example sender", "Yesterday's message" }, now.AddDays(-1));
        var another = yesterday with { Id = 2 };
        var settings = new WinNotch.AppSettings();
        string? saved = null;
        var inbox = new Inbox(_ => true, settings.ReadToasts, () => saved = System.Text.Json.JsonSerializer.Serialize(settings));
        inbox.StartWatching(now);
        ChatMessage? popped = null;
        inbox.Changed += message => popped = message;
        inbox.Apply(new NotificationSnapshot(null, new Dictionary<string, string>(), null));
        inbox.Apply(new NotificationSnapshot(new[] { yesterday }, null, null));
        if (popped != null || inbox.UnreadCount != 1)
            throw new InvalidOperationException("A late startup toast should count silently.");
        inbox.MarkRead("discord");
        if (saved == null || saved.Contains("Example sender") || saved.Contains("Yesterday's message"))
            throw new InvalidOperationException("The read receipt did not save correctly.");

        var restarted = new Inbox(_ => true, System.Text.Json.JsonSerializer.Deserialize<WinNotch.AppSettings>(saved)!.ReadToasts);
        restarted.StartWatching(now.AddSeconds(1));
        restarted.Changed += message => popped = message;
        restarted.Apply(new NotificationSnapshot(new[] { yesterday, another }, null, null));
        if (popped != null || restarted.UnreadCount != 1 || restarted.Messages[0].Id != another.Id)
            throw new InvalidOperationException("Restarting should keep read Discord notifications dismissed.");

        var incoming = yesterday with { Time = now.AddSeconds(2), Lines = new[] { "Example sender", "New message" } };
        restarted.Apply(new NotificationSnapshot(new[] { incoming, another }, null, null));
        if (popped?.Text != "New message" || restarted.UnreadCount != 2)
            throw new InvalidOperationException("A new Discord notification should pop out when its ID is reused.");
    }

    static string DescribeMotionFrames(List<long> frames)
    {
        if (frames.Count < 2) return "opening frame callbacks: no sample";
        double fps = (frames.Count - 1) / Stopwatch.GetElapsedTime(frames[0], frames[^1]).TotalSeconds;
        var intervals = frames.Zip(frames.Skip(1), (first, next) => Stopwatch.GetElapsedTime(first, next).TotalMilliseconds)
            .OrderBy(ms => ms).ToArray();
        double p90 = intervals[(int)Math.Ceiling(intervals.Length * 0.9) - 1];
        return $"opening frame callbacks: {fps:0.#}/s, 90th percentile interval {p90:0.#} ms ({frames.Count} frames)";
    }

    async Task CheckWideSpringFrameAsync()
    {
        double restingWidth = Width;
        // Put the width spring past its target, as it can be when Jelly opens the notch.
        _wSpring.Snap(_shapeW * 1.25);
        _wSpring.Retarget(_shapeW, 0.34, 0.63);
        _motionRunning = true;
        _motionLastTick = System.Diagnostics.Stopwatch.GetTimestamp();
        StepShape(Stopwatch.GetTimestamp());
        _motionRunning = false;
        // X11 reports the new client size asynchronously after the resize request.
        await Task.Delay(200);
        UpdateLayout();
        CheckNotchWidth();

        double reservedWidth = Width, reservedHeight = Height;
        OnShapeSettled();
        if (Width != reservedWidth || Height != reservedHeight)
            throw new InvalidOperationException("The animated overlay resized at the end of opening.");

        // Drive a complete close without real pointer events interrupting it.
        _hovered = false;
        ApplyState(animate: true);
        var closingSurface = (Width, Height, Position);
        for (int frame = 0; _motionRunning && frame < 240; frame++)
            StepShape(_motionLastTick + Stopwatch.Frequency / 60);
        if (_motionRunning || _shapeAnimating || _state == NotchState.Expanded)
            throw new InvalidOperationException("The closing notch did not settle.");
        if ((Width, Height, Position) != closingSurface)
            throw new InvalidOperationException("The animated overlay resized or moved at the end of closing.");
        if (_hitRegionHeight != _shapeH * _shapeScale * 1.15 + 2 || _hitRegionHeight >= Height)
            throw new InvalidOperationException("The closed notch did not release its reserved input area.");

        _hovered = true;
        double displayWidth = _screenWidth;
        _screenWidth = 400;
        ApplyState(animate: false);
        await Task.Delay(200);
        UpdateLayout();
        CheckNotchWidth();
        if (Width > _screenWidth)
            throw new InvalidOperationException("The notch window is wider than its display.");

        _screenWidth = displayWidth;
        ApplyState(animate: false);
        if (Width != restingWidth)
            throw new InvalidOperationException("The notch window did not return to its resting width.");
    }

    /// <summary>The open notch's content stays put while the shape grows around it: rounding it twice moved it a pixel to
    /// and fro each frame, and the opening notch shook.</summary>
    void CheckOpeningContentSteady()
    {
        _hovered = false;
        ApplyState(animate: false);
        _hovered = true;
        ApplyState(animate: true);
        var centres = new List<double>();
        for (int frame = 0; _motionRunning && frame < 240; frame++)
        {
            StepShape(_motionLastTick + Stopwatch.Frequency / 60);
            UpdateLayout();
            // The view's centre: its own opening scale (top centre) doesn't move it.
            if (_expandedView.TranslatePoint(new Point(_expandedView.Bounds.Width / 2, 0), this) is { } centre)
                centres.Add(centre.X);
        }
        if (centres.Count == 0 || centres.Max() - centres.Min() > 0.01)
            throw new InvalidOperationException(
                $"The open notch's content moved sideways while opening: {string.Join(", ", centres.Distinct().Select(x => x.ToString("0.###")))}.");
        ApplyState(animate: false);
    }

    /// <summary>Verity in the open notch keeps to the free stretches of her row: never on a button. Her row is the tool row,
    /// or with music (the clock, the tool words and the weather then fill the tool row) her seat beside the song's title.</summary>
    async Task CheckVerityPlacementAsync(string folder)
    {
        bool was = _settings.ShowVerity, mediaEnabled = _settings.MediaControls;
        var info = _info;
        _settings.ShowVerity = true;
        try
        {
            _info = null;
            RefreshMediaUi();
            CheckVerityOffButtons("without music");
            UpdateLayout();
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "verity-open.png"));

            _settings.MediaControls = true;
            _info = new MediaInfo { Title = "Playing for Verity", IsPlaying = true };
            RefreshMediaUi();
            CheckVerityOffButtons("with music");
            await Task.Delay(800); // the player fades in
            _hovered = true; // an actual pointer may have left meanwhile
            ApplyState(animate: false);
            UpdateLayout();
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "verity-open-music.png"));
        }
        finally
        {
            _settings.ShowVerity = was;
            _settings.MediaControls = mediaEnabled;
            _info = info;
            RefreshMediaUi();
            ApplyState(animate: false);
        }
    }

    void CheckVerityOffButtons(string when)
    {
        _hovered = true;
        ApplyState(animate: false);
        UpdateLayout();
        var row = VerityFloor;
        if (!_verityLane.Active || _verityLane.Parent != row)
            throw new InvalidOperationException($"Verity isn't on her floor {when}.");
        for (int frame = 0; frame < 30 * 20; frame++)
        {
            _verityLane.Tick(1 / 30.0);
            if (frame < 90 || !_verityLane.Face.IsVisible) continue; // time to hop off a button she started on
            var face = new Rect(_verityLane.Bounds.Left + Canvas.GetLeft(_verityLane.Face), _verityLane.Bounds.Top + Canvas.GetTop(_verityLane.Face),
                _verityLane.Face.Width, _verityLane.Face.Height).Deflate(1);
            foreach (var other in row.Children)
                if (other != _verityLane && other.IsVisible && other.Bounds.Width > 0 && face.Intersects(other.Bounds))
                    throw new InvalidOperationException($"Verity stood on {other.GetType().Name} {when} (her {face}, it {other.Bounds}; row {string.Join(" | ", row.Children.Select(c => $"{c.GetType().Name} {c.IsVisible} {c.Bounds}"))}).");
        }
    }

    /// <summary>The calculator typed and as a keypad, each without and with the scientific keys, a sum under way.</summary>
    async Task SnapshotCalculatorAsync(string folder)
    {
        bool keypad = _settings.CalculatorKeypad, scientific = _settings.CalculatorScientific; // a self-test never saves them
        _calcBox.Text = "sqrt(2) × 3! + 15%";
        foreach (string key in "1 2 + 3 *".Split(' ')) _keypad.Press(key); // × stays lit
        foreach (var (picture, pad, keys) in new[]
                 {
                     ("calculator.png", false, false), ("calculator-scientific.png", false, true),
                     ("calculator-keypad.png", true, false), ("calculator-keypad-scientific.png", true, true),
                 })
        {
            _settings.CalculatorKeypad = pad;
            _settings.CalculatorScientific = keys;
            ShowTool(Tool.Calculator);
            ApplyState(animate: false);
            await Task.Delay(800); // the page fades in
            FreezeForPicture();
            Snapshot(Path.Combine(folder, picture));
        }
        _settings.CalculatorKeypad = keypad;
        _settings.CalculatorScientific = scientific;
        _calcBox.Text = "";
        _keypad.Press("C");
    }

    void CheckReminderListScrolls()
    {
        var due = DateTime.UtcNow.AddDays(1);
        var added = Enumerable.Range(1, 8).Select(i => _reminders.Add($"Test reminder {i}", due.AddMinutes(i))).ToArray();
        try
        {
            ShowTool(Tool.Reminders);
            ApplyState(animate: false);
            UpdateLayout();
            var scroll = (ScrollViewer)_remindersPage.Children[^1];
            if (_reminderRows.Children.Count != _reminders.Items.Count || scroll.Extent.Height <= scroll.Viewport.Height)
                throw new InvalidOperationException("Additional reminders cannot be reached by scrolling.");
            scroll.Offset = new Vector(0, scroll.Extent.Height);
            if (scroll.Offset.Y <= 0)
                throw new InvalidOperationException("The reminder list would not scroll.");
        }
        finally
        {
            foreach (var reminder in added) _reminders.Remove(reminder.Id);
            ShowTool(Tool.None);
            ShowReminderRows();
        }
    }

    async Task SnapshotAiUsageAsync(string folder)
    {
        var now = DateTime.UtcNow;
        var previous = _aiUsage;
        bool enabled = _settings.AiUsage;
        var noSessions = Array.Empty<AiSession>();
        try
        {
            _settings.AiUsage = true;
            var antigravity = new AiUsageSnapshot(AiTool.Antigravity, null, "", null, 0, noSessions)
            {
                IsLimit = true,
                LocalUsage = new AiLocalUsage(102200, 8, 7),
                Limits = new[]
                {
                    new AiUsageLimit(8, 10080, now.AddDays(6)) { Group = "Gemini Models" },
                    new AiUsageLimit(23, 300, now.AddHours(4)) { Group = "Gemini Models" },
                    new AiUsageLimit(50, 10080, now.AddDays(6)) { Group = "Claude and GPT models" },
                    new AiUsageLimit(100, 300, now.AddHours(4)) { Group = "Claude and GPT models" },
                },
            };
            ShowAiUsage(new[]
            {
                new AiUsageSnapshot(AiTool.ClaudeCode, 24, "", now.AddHours(3), 1200, noSessions),
                new AiUsageSnapshot(AiTool.Codex, 15, "", now.AddDays(3), 0, new[] { new AiSession(AiTool.Codex, "WinNotch", null, now) })
                {
                    IsLimit = true, Limits = new[] { new AiUsageLimit(15, 10080, now.AddDays(3)) },
                },
                antigravity,
                new AiUsageSnapshot(AiTool.GeminiCli, null, "", null, 0, noSessions) { LocalUsage = new AiLocalUsage(4800, 0, 1) },
                new AiUsageSnapshot(AiTool.GitHubCopilot, null, "", null, 0, noSessions) { LocalUsage = new AiLocalUsage(9200, 2, 1) },
                new AiUsageSnapshot(AiTool.Pi, null, "", null, 0, noSessions) { LocalUsage = new AiLocalUsage(2600, 1, 1) },
                WithLiveLimits(null, AiTool.Cursor, new[]
                {
                    new AiUsageLimit(42, 10080, now.AddDays(5)) { Label = "Included usage" },
                    new AiUsageLimit(30, 10080, now.AddDays(5)) { Label = "Auto and Composer", Group = "By model" },
                    new AiUsageLimit(12, 10080, now.AddDays(5)) { Label = "API models", Group = "By model" },
                }, now, false, null)!,
            });
            ShowTool(Tool.Ai);
            ApplyState(animate: false);
            await Task.Delay(350);
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "ai-usage.png"));
            var labels = _aiPage.GetVisualDescendants().OfType<TextBlock>().Select(text => text.Text).ToArray();
            if (!labels.Contains(L10n.T("Gemini Models")) || !labels.Contains(L10n.T("Claude and GPT models"))
                || labels.Count(text => text == L10n.T("Weekly limit")) != 3 || labels.Count(text => text == L10n.T("5-hour limit")) != 2
                || !labels.Contains(L10n.Format("{0:0}% used", 100)) || _aiPage.Extent.Height <= _aiPage.Viewport.Height)
                throw new InvalidOperationException("AI usage must display each reported limit and scroll when more providers are present.");
            string quotaProviderTokens = L10n.Format("{0:N0}", 102200);
            if (!labels.Contains(L10n.Format("{0:N0} tokens · 24 h", 4800))
                || labels.Any(text => text?.Contains(quotaProviderTokens, StringComparison.Ordinal) == true))
                throw new InvalidOperationException("The token count belongs in the header only when quota information is unavailable.");
            if (_aiPage.Content is not StackPanel page || page.Children.Skip(1).Count(section => section is StackPanel card
                && card.Children[0] is DockPanel header && header.Children[0] is Grid { Width: 34 }) != _aiUsage.Count
                || _aiPage.GetVisualDescendants().OfType<Holm.App.Controls.NotchButton>().Any())
                throw new InvalidOperationException("AI usage must show an icon for each provider and have no setup or account buttons.");
            var quotaTitle = page.GetVisualDescendants().OfType<TextBlock>().Single(text => text.Text == "Antigravity");
            if (quotaTitle.TranslatePoint(default, page) is { } at)
            {
                _aiPage.Offset = new Vector(0, Math.Max(0, at.Y - 10));
                FreezeForPicture();
                Snapshot(Path.Combine(folder, "ai-usage-antigravity.png"));
            }
            _aiPage.Offset = new Vector(0, _aiPage.Extent.Height);
            if (_aiPage.Offset.Y <= 0) throw new InvalidOperationException("The AI usage page did not scroll.");
            FreezeForPicture();
            Snapshot(Path.Combine(folder, "ai-usage-scrolled.png"));

            _aiPage.Offset = default;
            ShowAiUsage(new[] { antigravity with { IsLimit = false, Limits = Array.Empty<AiUsageLimit>() } });
            var localOnlyPage = (Control)_aiPage.Content!;
            var localOnlyLabels = localOnlyPage.GetVisualDescendants().OfType<TextBlock>().Select(text => text.Text).ToArray();
            if (!localOnlyLabels.Contains(L10n.T("Live limits unavailable")) || localOnlyLabels.Contains(L10n.T("5-hour limit")))
                throw new InvalidOperationException("AI usage must explain unavailable live limits without drawing quota bars from token counts.");
        }
        finally
        {
            _aiPage.Offset = default;
            ShowTool(Tool.None);
            _settings.AiUsage = enabled;
            ShowAiUsage(previous);
        }
    }

    void CheckNotchWidth()
    {
        var left = _backdrop.TranslatePoint(new Point(0, 0), this);
        var right = _backdrop.TranslatePoint(new Point(_backdrop.Width, 0), this);
        if (left is null || right is null || left.Value.X < 0 || right.Value.X > ClientSize.Width ||
            left.Value.X < (Width - _hitRegionWidth) / 2 || right.Value.X > (Width + _hitRegionWidth) / 2)
            throw new InvalidOperationException(
                $"Notch edges at {left?.X:0.##} and {right?.X:0.##}, client width {ClientSize.Width:0.##}, " +
                $"requested width {Width:0.##}, hit region width {_hitRegionWidth:0.##}.");

    }

    void CheckExpandedVolumeFeedback()
    {
        bool statusShown = _statusSection.IsVisible;
        _statusSection.IsVisible = false;
        OnVolumeChanged(0.6f, muted: false);
        if (!_expandedVolumeView.IsVisible || _state != NotchState.Expanded)
            throw new InvalidOperationException("The open notch did not show the volume with Status hidden.");
        _volumeTimer.Stop();
        _volumePeek = false;
        _statusSection.IsVisible = statusShown;
        ApplyState(animate: false);
    }

    void CheckPhoneActionsFit()
    {
        _phoneView.IsVisible = true;
        _phoneStatus.Text = $"Receiving {new string('a', 240)}.jpg · 20%";
        var size = new Size(420, 160);
        foreach (var actions in new[] { _phoneButtons, _phoneAskButtons })
        {
            _phoneButtons.IsVisible = actions == _phoneButtons;
            _phoneAskButtons.IsVisible = actions == _phoneAskButtons;
            // Measure the new set of visible buttons immediately, before the normal layout pass.
            (actions.GetVisualParent() as Grid)?.InvalidateMeasure();
            _phoneView.InvalidateMeasure();
            _phoneView.Measure(size);
            _phoneView.Arrange(new Rect(size));
            var bottom = actions.TranslatePoint(new Point(0, actions.Bounds.Height), _phoneView);
            if (bottom is null || actions.Bounds.Height < 25 || bottom.Value.Y > _phoneView.Bounds.Height + 0.5)
                throw new InvalidOperationException(
                    $"Phone {(actions == _phoneButtons ? "Done/Copy link" : "Accept/Decline")} actions have bounds {actions.Bounds} " +
                    $"and end at {bottom} inside a card with bounds {_phoneView.Bounds}.");
        }
        _phoneStatus.Text = "";
        _phoneButtons.IsVisible = true;
        _phoneAskButtons.IsVisible = false;
        _phoneView.IsVisible = false;
    }

    static void CheckMediaButtonAlignment()
    {
        foreach (var (geometry, width, height) in new[] { (PrevGeo, 21, 15), (NextGeo, 21, 15), (PlayGeo, 18, 20), (PauseGeo, 18, 20) })
        {
            var icon = IconPath(geometry, width, height);
            var button = new Controls.NotchButton(icon);
            var size = new Size(42, 42);
            button.Measure(size);
            button.Arrange(new Rect(size));
            var drawn = icon.RenderedGeometry?.Bounds ?? throw new InvalidOperationException("Media icon geometry is missing.");
            var center = icon.Bounds.Position + (Vector)drawn.Center;
            if (Math.Abs(center.X - size.Width / 2) > 0.1 || Math.Abs(center.Y - size.Height / 2) > 0.1)
                throw new InvalidOperationException($"Media icon is drawn at {center} within a {size} button.");
        }
    }

    /// <summary>What differs between machines rather than systems (the time, the volume) is set alike before a picture.</summary>
    /// <summary>The open picture's pixels just outside the notch, left and right, as A,R,G,B: should be see-through.</summary>
    static string Corners(string folder)
    {
        try
        {
            using var picture = new Bitmap(Path.Combine(folder, "open.png"));
            int stride = picture.PixelSize.Width * 4;
            var pixels = new byte[stride * picture.PixelSize.Height];
            var pin = System.Runtime.InteropServices.GCHandle.Alloc(pixels, System.Runtime.InteropServices.GCHandleType.Pinned);
            try { picture.CopyPixels(new PixelRect(picture.PixelSize), pin.AddrOfPinnedObject(), pixels.Length, stride); }
            finally { pin.Free(); }
            string At(int x, int y)
            {
                int o = y * stride + x * 4;
                return $"({x},{y})={pixels[o + 3]},{pixels[o + 2]},{pixels[o + 1]},{pixels[o]}";
            }
            int h = picture.PixelSize.Height, w = picture.PixelSize.Width;
            return string.Join(" ", At(5, h / 2), At(w - 6, h / 2), At(w / 2, h / 2), At(5, 2));
        }
        catch (Exception ex) { return ex.GetType().Name; }
    }

    void SnapshotNotificationBadges(string folder)
    {
        var strip = new StackPanel { Orientation = Avalonia.Layout.Orientation.Horizontal, Spacing = 4 };
        foreach (var app in WinNotch.Notify.Messengers.All)
            strip.Children.Add(AppLogo(app.Key, BadgeLogoSize));
        strip.Children.Add(UpdateNotificationIcon(BadgeLogoSize));
        foreach (int percent in new[] { 0, 50, 100 })
        {
            var badge = UpdateNotificationIcon(BadgeLogoSize);
            badge.SetProgress(percent);
            strip.Children.Add(badge);
        }
        SnapshotIconStrip(strip, folder, "notification-badges.png");
    }

    static void SnapshotIconStrip(StackPanel strip, string folder, string file)
    {
        strip.Measure(Avalonia.Size.Infinity);
        strip.Arrange(new Rect(strip.DesiredSize));
        using var bitmap = new RenderTargetBitmap(new PixelSize((int)strip.Bounds.Width * 3, (int)strip.Bounds.Height * 3), new Vector(288, 288));
        bitmap.Render(strip);
        bitmap.Save(Path.Combine(folder, file), new PngBitmapEncoderOptions());
    }

    void FreezeForPicture()
    {
        _minute.Stop();
        _idleClock.Text = _clockBig.Text = "09:41";
        // A minute that turned over just before would leave the big clock mid-roll (faded, shifted) in the picture.
        StopTween(_clockBig, "roll");
        StopTween(_clockBig, "roll-fade");
        _clockBig.RenderTransform = null;
        _clockBig.Opacity = 1;
        _dateText.Text = WinNotch.BigClock.FormatDate(new DateTime(2026, 11, 16));
        _volSlider.Value = 0.5;
        _volSlider.Opacity = 1;
        UpdateVolumeIcon(0.5, false);
        UpdateLayout();
    }

    /// <summary>
    /// The notch as drawn, at a scale of 2 on every system so pictures can be laid over each other. The picture is
    /// as high as the notch needs, not as the window is: Windows keeps windows at least 39 px high, which only adds
    /// see-through rows.
    /// </summary>
    void Snapshot(string file)
    {
        const double scale = 2;
        var size = new PixelSize((int)Math.Ceiling(BaseWidth * scale), (int)Math.Ceiling(NeededWindowHeight(_shapeH) * scale));
        using var bitmap = new RenderTargetBitmap(size, new Vector(96 * scale, 96 * scale));
        // The window, not the notch's canvas: a Canvas is 0 px high (it doesn't size to what it holds), and rendering
        // it alone gave empty pictures. The bitmap's size cuts the window to the notch.
        // Without a compositor (a bare X server, as in CI) Avalonia fills the window with its fallback colour, black;
        // the notch is what's compared, so the picture keeps the see-through around it on every system.
        // Avalonia paints it on a part of the window's template, so that part is hidden while the picture is taken.
        var fallback = this.GetVisualDescendants().OfType<Control>().FirstOrDefault(c => c.Name == "PART_TransparencyFallback");
        var shown = fallback?.IsVisible ?? false;
        if (fallback != null) fallback.IsVisible = false;
        bitmap.Render(this);
        if (fallback != null) fallback.IsVisible = shown;
        bitmap.Save(file, new PngBitmapEncoderOptions());
    }

    /// <summary>With HOLM_SELFTEST_HUB=page also a picture of the Holm window on that page (hub.png), to see a design.</summary>
    async Task SnapshotHubAsync(string folder)
    {
        if (Environment.GetEnvironmentVariable("HOLM_SELFTEST_HUB") is not { Length: > 0 } page) return;
        ShowHub(page);
        await Task.Delay(1500);
        if (_settingsWindow is not { } hub) return;
        using var bitmap = new RenderTargetBitmap(new PixelSize((int)hub.Bounds.Width, (int)hub.Bounds.Height));
        bitmap.Render(hub);
        bitmap.Save(Path.Combine(folder, "hub.png"), new PngBitmapEncoderOptions());
    }
}

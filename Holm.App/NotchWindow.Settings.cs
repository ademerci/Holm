using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using WinNotch;

namespace Holm.App;

/// <summary>
/// Settings… in the right-click menu opens the on/off switches in a window of their own (SettingsWindow), as in the
/// WPF app (MainWindow.Settings.cs): the same groups, icons and words, for the features this app has so far.
/// Customize › Bounce picks how much the springs swing while Bouncy motion is on.
/// </summary>
public sealed partial class NotchWindow
{
    static readonly (string Name, double Level)[] BounceLevels = { ("Subtle", 0.5), ("Normal", 1), ("Lively", Spring.MaxBounce) };

    SettingsWindow? _settingsWindow;

    SettingsSwitch Switch(string header, string glyph, string? help, Func<AppSettings, bool> get, Action<bool> set, string? actionLabel = null, Action? runAction = null)
        => new(header, glyph, help, () => get(_settings), set, get(new AppSettings()), actionLabel, runAction);

    SettingsSwitch[] StartPageSwitches() => new[]
    {
        Switch(L10n.T("Media controls"), "\uE8D6", null, s => s.MediaControls, on =>
        {
            _settings.MediaControls = on;
            _settings.Save();
            if (!on) { CancelSleep(); _callPause.Reset(); }
            RefreshMediaUi();
            ShowSleep();
            ShowSky();
            ApplyState(animate: true);
        }),
        Switch(L10n.T("Show Focumon"), "\uE7FC", L10n.T("Requires the Focumon browser extension."),
            s => s.Focumon, SetFocumon),
        Switch(L10n.T("AI usage"), "", L10n.T("Limits and recent activity for supported AI tools."), s => s.AiUsage, on =>
        {
            _settings.AiUsage = on;
            _settings.Save();
            StartAiUsage();
            if (on) _ = RefreshAiUsageAsync();
        }) with { Icon = AiUsageIcon },
        Switch(L10n.T("Calculator keypad"), "", L10n.T("The calculator as a keypad, as on a phone: a big number over round keys, × before +, and = again repeats the last step. Off, you type the sum."),
            s => s.CalculatorKeypad, on => SetCalculatorLayout(s => s.CalculatorKeypad = on)),
        Switch(L10n.T("Scientific calculator"), "", L10n.T("More keys in the calculator: √, x², xʸ, 1/x, π, brackets, sin, cos, tan (in radians), ln, log and n!."),
            s => s.CalculatorScientific, on => SetCalculatorLayout(s => s.CalculatorScientific = on)),
    };

    List<SettingsGroup> SettingsGroups()
    {
        void Save() => _settings.Save();
        var groups = new List<SettingsGroup>
        {
            new("general", L10n.T("General"), "", Color.FromRgb(0x63, 0x63, 0x66), "", new[]
            {
                Switch(L10n.T("Animations"), "", null, s => s.Animations,
                    on => { _settings.Animations = on; Save(); ApplyState(animate: false); }),
                Switch(L10n.T("Bouncy motion"), "", L10n.T("Adjust the bounce under Customize › Bounce."),
                    s => s.Bounce, on => { _settings.Bounce = on; Save(); ApplyBounce(); }),
                Switch("shi lwk jelly", "", L10n.T("Adds a jelly wobble."),
                    s => s.Jelly, on => { _settings.Jelly = on; Save(); ApplyBounce(); }) with { Secret = "jelly" },
                Switch("Verity", "", L10n.T("Click to pet, drag to throw, right-click to feed."),
                    s => s.ShowVerity, SwitchVerity),
                Switch(L10n.T("Verity in the closed notch"), "", null,
                    s => s.VerityInClosedNotch, on => { _settings.VerityInClosedNotch = on; Save(); ApplyState(animate: true); }),
                Switch(L10n.T("Equalizer follows the music"), "", L10n.T("Reads volume without recording audio."),
                    s => s.ReactiveEqualizer, on => { _settings.ReactiveEqualizer = on; Save(); UpdateEqualizer(); }),
                Switch(L10n.T("Synced lyrics"), "\uEC4F", L10n.T("Shows time-synced lyrics in the open player when available. Sends the current track title and artist to lrclib.net."),
                    s => s.Lyrics, SetLyrics),
                Switch(L10n.T("Drag notch position"), "\uE7C2", L10n.T("Drag the top edge left or right."),
                    s => s.Draggable, on => { FinishPositionDrag(); _settings.Draggable = on; Save(); }, L10n.T("Reset Position"), ResetNotchPosition),
                Switch(L10n.T("Minimize when idle"), "\uE921", null, s => s.MiniIdle,
                    on => { _settings.MiniIdle = on; Save(); ApplyState(animate: true); }),
                Switch(L10n.T("AI usage rings"), "", L10n.T("Requires AI usage on the Start page."),
                    s => s.AiRings, on => { _settings.AiRings = on; Save(); ApplyState(animate: true); }) with { Icon = AiUsageIcon },
                // Not a setting of the file: the system's own sign-in list, so its default is "off".
                new SettingsSwitch(OperatingSystem.IsWindows() ? L10n.T("Start with Windows") : L10n.T("Start at sign-in"), "",
                    null, () => _autostart.IsEnabled,
                    on => _autostart.Set(on), false),
                Switch(L10n.T("Keyboard shortcut opens and closes the notch"), "\uE765",
                    L10n.Format("Press {0} anywhere to open or close the notch. Reserves {0} across all apps.", Shortcut),
                    s => s.HotKey, SetHotKey, L10n.T("Change…"), ChangeShortcut),
                Switch(L10n.T("Hide the notch"), "\uE8F8",
                    L10n.Format("Hides the notch and its pop-outs until you press {0}.", Shortcut),
                    s => s.HideNotch, SetHideNotch),
                Switch(L10n.T("Minimize over browser tabs"), "\uE774", L10n.T("Keeps tabs clickable in maximized browsers."),
                    s => s.HideOverBrowsers, on => { _settings.HideOverBrowsers = on; Save(); WatchFullscreen(); }),
            }),
            WinterSettings(),
            new("popouts", L10n.T("Pop-outs"), "\uEA8F", Color.FromRgb(0xFF, 0x9F, 0x0A), "", PopoutSwitches()),
            new("privacy", L10n.T("Calls and privacy"), "\uE72E", Color.FromRgb(0x34, 0xC7, 0x59), "", new[]
            {
                Switch(L10n.T("Calls"), "\uE717", L10n.T("Shows call duration and a mute button."), s => s.Calls, SetCalls),
                Switch(L10n.T("Pause music during calls"), "\uE769", L10n.T("Resumes playback after the call."), s => s.PauseForCalls, SetPauseForCalls),
                Switch(L10n.T("Microphone and camera dot"), "\uE720", L10n.T("Lights up while either sensor is in use."), s => s.Privacy, SetPrivacy),
                Switch(L10n.T("Dictation with Handy"), "\uE720", L10n.T("Shows when Handy listens. Works offline."),
                    s => s.Dictation, SetDictation),
                Switch(L10n.T("VPN indicator"), "\uE72E", null, s => s.Vpn, SetVpn),
                Switch(L10n.T("Record clipboard history"), "", L10n.T("Stores 20 recent items. Switching off clears them."), s => s.ClipboardHistory, SetClipboardHistory),
                Switch(L10n.T("Clear copied passwords after 30 s"), "\uE8D7", L10n.T("Private clipboard entries are skipped. Pictures stay in temp storage until cleared or Holm restarts."),
                    s => s.ClearPasswords, SetClearPasswords),
                Switch(L10n.T("Authenticator (2FA)"), TotpGlyph, L10n.T("2FA codes in the open notch and clipboard offer for copied 2FA keys. Stored encrypted on this computer."),
                    s => s.Totp, SetTotp),
            }),
            new("beam", "Beam", "\uE724", Color.FromRgb(0x0A, 0x84, 0xFF), L10n.T("Share with friends, nearby devices or your phone."), new[]
            {
                Switch(L10n.T("Beam (drop files on the notch)"), "\uE724", L10n.T("Enables friends and chat. Checks the clipboard for codes only, without saving or sending its contents."),
                    s => s.Beam, SetBeam),
                Switch(L10n.T("Beam in the tool bar"), "", null,
                    s => !HomeLayout.Read(s).IsToolHidden(HomeLayout.Beam), on =>
                    {
                        HomeLayout.Read(_settings).HideTool(HomeLayout.Beam, !on).Write(_settings);
                        Save();
                        ApplyHomeLayout();
                    }),
                Switch(L10n.T("Send folders as ZIP"), "\uE8B7", null, s => s.SendFolders, on => { _settings.SendFolders = on; Save(); }),
                Switch(L10n.T("Send later when a friend is offline"), "\uE823", null, s => s.SendLater, SetSendLater),
            }),
            new("friends", L10n.T("Friends"), "\uE716", Color.FromRgb(0xFF, 0x37, 0x5F), "", new[]
            {
                Switch(L10n.T("Share my activity"), "\uE716", L10n.T("Shares music, games, calls and timers with friends."),
                    s => s.ShareActivity, SetShareActivity),
                Switch(L10n.T("Chat pop-outs"), "\uE8BD", null, s => s.ChatPopups, on => { _settings.ChatPopups = on; Save(); }),
                Switch(L10n.T("Waves from friends"), "\uE716", null, s => s.Waves, on => { _settings.Waves = on; Save(); }),
                Switch(L10n.T("Achievement pop-outs"), "\uE734", null, s => s.AchievementPopups, on => { _settings.AchievementPopups = on; Save(); }),
            }),
            new("weather", L10n.T("Weather"), "\uE706", Color.FromRgb(0x32, 0xAD, 0xE6), "", WeatherSwitches()),
        };
        return groups;
    }

    void OpenSettings() => ShowHub(SettingsGroups()[0].Key);

    /// <summary>Opens the Holm window on a page: a friends page ("chat", "add", …) or a group of settings.</summary>
    void ShowHub(string page)
    {
        // The notch closes first, so it can't hide the window.
        CloseFromInside();
        if (_settingsWindow != null)
        {
            if (_settingsWindow.WindowState == WindowState.Minimized)
                _settingsWindow.WindowState = WindowState.Normal;
            _settingsWindow.Navigate(page);
            _settingsWindow.Activate();
            return;
        }
        var appAssembly = typeof(NotchWindow).Assembly;
        string version = appAssembly.GetName().Version?.ToString(3) ?? "";
        string? island = appAssembly.GetCustomAttributes<AssemblyMetadataAttribute>()
            .FirstOrDefault(attribute => attribute.Key == "ReleaseIsland")?.Value;
        string versionLabel = string.IsNullOrEmpty(island) ? version : $"{version} • {island}";
        _settingsWindow = new SettingsWindow(_platform, SettingsGroups(), versionLabel, () => _settings.Animations, HubPages(), page,
            new ProfileEditor(FriendsService.AccountName(), CurrentProfile, ApplyProfile, AvatarColors, AvatarColor),
            () => MeCard(CurrentProfile()),
            new[] { new HubPage(StartPage.Key, "\uE8A9", L10n.T("Start page"), L10n.T("Arrange sections and tools."), BuildStartPage),
                new HubPage("language", "", L10n.T("Language"), L10n.T("The language Holm speaks."), LanguagePage, Top: true),
                new HubPage("design", "", L10n.T("Design"), L10n.T("Theme and accent colour."), DesignPage),
                new HubPage("lock", LockGlyph, L10n.T("Settings lock"), L10n.T("Protect Holm Settings with a password"), BuildSettingsLockPage),
                new HubPage("updates", "\uE896", L10n.T("Updates"), "", UpdatesPage) },
            new[] { new HubPage("totp", TotpGlyph, L10n.T("Authenticator"), L10n.T("Two-factor codes, screen QR scanner and backup import"), BuildTotpSettingsPage),
                new HubPage("network", "\uE701", "Wi-Fi", L10n.T("Speed test and connection details"), () => new NetworkPage(CurrentLink, TrySetClipboardAsync)),
                new HubPage("color", EyedropperGlyph, L10n.T("Color picker"), L10n.T("Pick a color from the screen and copy its hex code"), BuildColorPickerPage) },
            BuildAccountPage,
            _settings.SettingsLockEnabled && !string.IsNullOrEmpty(_settings.SettingsLockHash)
                ? pw => SettingsLock.Verify(_settings.SettingsLockHash, pw)
                : null);
        if ((Screens.Primary ?? (Screens.All.Count > 0 ? Screens.All[0] : null)) is { } screen)
            _settingsWindow.Height = Math.Min(740, screen.WorkingArea.Height / screen.Scaling - 24);
        _settingsWindow.Closed += (_, _) => { _settingsWindow = null; GifCache.ReleaseDecoded(); UpdateStreamMask(); HandMemoryBackSoon(); };
        _settingsWindow.Opened += (_, _) => KeepOutOfStream();
        _settingsWindow.Show();
        UpdateWinter();
        _settingsWindow.Activate();
    }

    List<SettingsSwitch> PopoutSwitches()
    {
        var list = new List<SettingsSwitch>
        {
            Switch(MutePopOutsLabel, "\uE74F", L10n.T("Unread counts stay visible."), s => s.MutePopOuts, SetMutePopOuts),
            Switch(L10n.T("Downloads"), "\uE896", null, s => s.Downloads, SetDownloads),
            Switch(L10n.T("Screenshots"), "\uE722", null, s => s.Screenshots, SetScreenshots),
            Switch(L10n.T("Copy text from screenshots"), "\uE8D2", OperatingSystem.IsWindows() ? L10n.T("Uses Windows OCR.") : L10n.T("Requires Tesseract."),
                s => s.ScreenshotText, on => { _settings.ScreenshotText = on; Save(); }),
            Switch(L10n.T("Caps Lock hint"), "\uE765", null, s => s.CapsLock, SetCapsLock),
            Switch(L10n.T("All notifications in the notch"), "\uE7E7", L10n.T("Use Do Not Disturb to hide duplicate system banners."),
                s => s.AllNotifications, SetAllNotifications),
            Switch(L10n.T("Teams notifications"), "\uE74F", L10n.T("Requires all notifications. Off mutes Microsoft Teams in the notch."),
                s => s.TeamsPopups, on => { _settings.TeamsPopups = on; Save(); }),
            Switch(L10n.T("Spotify notifications"), "\uE8D6", L10n.T("Requires all notifications. Off by default so track changes don't pop out."),
                s => s.SpotifyPopups, on => { _settings.SpotifyPopups = on; Save(); }),
            Switch(L10n.T("Messages in closed notch"), "\uE8BD", L10n.T("Show unread messenger badges on the closed notch. Off shows them only when open."),
                s => s.ClosedNotchMessages, on => { _settings.ClosedNotchMessages = on; Save(); RefreshMessages(); ApplyState(animate: true); }),
        };
        if (_mediaKeys.IsSupported)
            list.Add(Switch(L10n.T("Volume and media only in the notch"), "\uE995", L10n.T("Replaces the system volume and media pop-ups."),
                s => s.NotchOnlyPopups, SetNotchOnlyPopups));
        list.AddRange(new[]
        {
            Switch(L10n.T("Low disk space warning"), "\uEDA2", null, s => s.DiskWarning, SetDiskWarning),
            Switch(L10n.T("USB drives"), "\uE88E", L10n.T("Open or eject a connected drive."), s => s.UsbDrives, SetUsbDrives),
            Switch(L10n.T("Internet connection lost"), "\uE701", null, s => s.Connectivity, SetConnectivity),
        });
        return list;
        void Save() => _settings.Save();
    }

    List<SettingsSwitch> WeatherSwitches()
    {
        var list = new List<SettingsSwitch>();
        if (_location.IsSupported)
            list.Add(Switch(L10n.T("Set up weather using approximate location"), "\uE81D", L10n.T("If no city is set, sends rounded coordinates to Open-Meteo once."),
                s => s.WeatherAutoLocation, SetWeatherAutoLocation));
        list.Add(Switch(L10n.T("Sky colours"), "\uE790", L10n.T("Matches the time and weather when music is idle."),
            s => s.SkyColors, SetSkyColors));
        return list;
    }

    // ───────────── memory ─────────────

    /// <summary>A while after the notch rests (started, closed, music stopped), Holm hands unused memory back, as the WPF app.</summary>
    DispatcherTimer? _trimTimerField;
    DispatcherTimer _trimTimer => _trimTimerField ??= OneShot(6000, () => { if (!_hovered && _settingsWindow == null) _platform.TrimMemory(); });
    DispatcherTimer? _handBack;

    static DispatcherTimer OneShot(double ms, Action act)
    {
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
        timer.Tick += (_, _) => { timer.Stop(); act(); };
        return timer;
    }

    /// <summary>
    /// The Holm window closed. Its pictures and the decoded GIFs of its chats would otherwise stay in memory; they go,
    /// and a moment later Holm hands the memory back to the system.
    /// </summary>
    void HandMemoryBackSoon()
    {
        _handBack ??= OneShot(5000, HandMemoryBack);
        _handBack.Stop();
        _handBack.Start();
    }

    void HandMemoryBack()
    {
        if (_settingsWindow != null) return; // opened again meanwhile
        GC.Collect();
        GC.WaitForPendingFinalizers(); // the pictures' memory goes with their finalizers
        GC.Collect();
        if (!_hovered) _platform.TrimMemory();
    }

    void ApplyBounce()
    {
        Spring.Bounce = _settings.Bounce ? _settings.BounceLevel : 0;
        Spring.Jelly = _settings.Jelly;
        if (!Spring.Jelly)
        {
            _dragLean.Snap(0);
            _dragSkew.AngleX = 0;
        }
    }

    /// <summary>Customize › Bounce: Subtle, Normal or Lively, while Bouncy motion is on.</summary>
    void FillBounceMenu(MenuItem menu)
    {
        menu.Items.Clear();
        menu.IsEnabled = _settings.Bounce;
        foreach (var (name, level) in BounceLevels)
        {
            var item = new MenuItem { Header = L10n.T(name), ToggleType = MenuItemToggleType.Radio, IsChecked = Math.Abs(_settings.BounceLevel - level) < 0.01 };
            item.Click += (_, _) =>
            {
                _settings.BounceLevel = level;
                _settings.Save();
                ApplyBounce();
            };
            menu.Items.Add(item);
        }
    }

    HubView BuildSettingsLockPage() => new SettingsLockPage(
        () => _settings.SettingsLockEnabled && !string.IsNullOrEmpty(_settings.SettingsLockHash),
        pw => SettingsLock.Verify(_settings.SettingsLockHash, pw),
        newPw =>
        {
            _settings.SettingsLockHash = SettingsLock.Hash(newPw);
            _settings.SettingsLockEnabled = true;
            _settings.Save();
        },
        () =>
        {
            _settings.SettingsLockEnabled = false;
            _settings.SettingsLockHash = null;
            _settings.Save();
        });

    sealed class SettingsLockPage : HubView
    {
        readonly Func<bool> _isEnabled;
        readonly Func<string, bool> _verify;
        readonly Action<string> _setPassword;
        readonly Action _disable;
        readonly StackPanel _body = new() { Spacing = 14 };

        public SettingsLockPage(Func<bool> isEnabled, Func<string, bool> verify, Action<string> setPassword, Action disable)
        {
            _isEnabled = isEnabled;
            _verify = verify;
            _setPassword = setPassword;
            _disable = disable;
            Child = HubTheme.Scroller(_body);
            Refresh();
        }

        void Refresh(string? notice = null)
        {
            _body.Children.Clear();
            bool enabled = _isEnabled();

            _body.Children.Add(new TextBlock
            {
                Text = L10n.T("Require a password each time Holm Settings is opened on this computer (off by default). This locks the Settings window only; it does not encrypt settings.json on disk."),
                FontSize = 13, Foreground = HubTheme.Dim, TextWrapping = TextWrapping.Wrap,
            });

            if (!string.IsNullOrEmpty(notice))
                _body.Children.Add(new TextBlock { Text = notice, FontSize = 13, Foreground = HubTheme.Green, TextWrapping = TextWrapping.Wrap });

            if (!enabled)
            {
                var stack = new StackPanel { Spacing = 10 };
                stack.Children.Add(new TextBlock { Text = L10n.T("Status: Off"), FontSize = 14, FontWeight = FontWeight.SemiBold, Foreground = HubTheme.Dim });
                var pw1 = HubTheme.Field(L10n.T("New password")); pw1.PasswordChar = '•';
                var pw2 = HubTheme.Field(L10n.T("Confirm password")); pw2.PasswordChar = '•';
                var err = new TextBlock { FontSize = 12, Foreground = HubTheme.Red, IsVisible = false, TextWrapping = TextWrapping.Wrap };
                void Enable()
                {
                    string a = pw1.Text ?? "", b = pw2.Text ?? "";
                    if (a.Length < 4) { err.Text = L10n.T("Use at least 4 characters."); err.IsVisible = true; return; }
                    if (a != b) { err.Text = L10n.T("Passwords do not match."); err.IsVisible = true; return; }
                    _setPassword(a);
                    Refresh(L10n.T("Settings lock enabled. It will ask for your password next time you open Settings."));
                }
                pw2.KeyDown += (_, e) => { if (e.Key == Key.Enter) { e.Handled = true; Enable(); } };
                var enableBtn = HubTheme.Action(L10n.T("Enable password lock"), primary: true);
                enableBtn.HorizontalAlignment = HorizontalAlignment.Left;
                enableBtn.Click += (_, _) => Enable();
                stack.Children.Add(pw1);
                stack.Children.Add(pw2);
                stack.Children.Add(err);
                stack.Children.Add(enableBtn);
                _body.Children.Add(CardBox(stack));
            }
            else
            {
                var changeStack = new StackPanel { Spacing = 10 };
                changeStack.Children.Add(new TextBlock { Text = L10n.T("Status: Locked with password"), FontSize = 14, FontWeight = FontWeight.SemiBold, Foreground = HubTheme.Green });
                var curPw = HubTheme.Field(L10n.T("Current password")); curPw.PasswordChar = '•';
                var newPw1 = HubTheme.Field(L10n.T("New password")); newPw1.PasswordChar = '•';
                var newPw2 = HubTheme.Field(L10n.T("Confirm new password")); newPw2.PasswordChar = '•';
                var err = new TextBlock { FontSize = 12, Foreground = HubTheme.Red, IsVisible = false, TextWrapping = TextWrapping.Wrap };
                var btns = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                void Change()
                {
                    if (!_verify(curPw.Text ?? "")) { err.Text = L10n.T("Current password is incorrect."); err.IsVisible = true; return; }
                    string a = newPw1.Text ?? "", b = newPw2.Text ?? "";
                    if (a.Length < 4) { err.Text = L10n.T("Use at least 4 characters."); err.IsVisible = true; return; }
                    if (a != b) { err.Text = L10n.T("New passwords do not match."); err.IsVisible = true; return; }
                    _setPassword(a);
                    Refresh(L10n.T("Password updated."));
                }
                newPw2.KeyDown += (_, e) => { if (e.Key == Key.Enter) { e.Handled = true; Change(); } };
                var updateBtn = HubTheme.Action(L10n.T("Change password"), primary: true);
                updateBtn.Click += (_, _) => Change();
                var disableBtn = HubTheme.Action(L10n.T("Disable lock"), primary: false);
                disableBtn.Click += (_, _) =>
                {
                    if (!_verify(curPw.Text ?? "")) { err.Text = L10n.T("Enter your current password to disable the lock."); err.IsVisible = true; return; }
                    _disable();
                    Refresh(L10n.T("Settings lock disabled."));
                };
                btns.Children.Add(updateBtn);
                btns.Children.Add(disableBtn);
                changeStack.Children.Add(curPw);
                changeStack.Children.Add(newPw1);
                changeStack.Children.Add(newPw2);
                changeStack.Children.Add(err);
                changeStack.Children.Add(btns);
                _body.Children.Add(CardBox(changeStack));
            }
        }

        static Border CardBox(Control child) => new()
        {
            Background = HubTheme.Card,
            BorderBrush = HubTheme.Edge,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(HubTheme.Round(12)),
            Padding = new Thickness(14),
            Child = child,
        };
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using Holm.App.Controls;
using Holm.Platform;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The authenticator in the open notch: a tile per service with the current code, the next one and the seconds left;
/// a click copies the current code. Codes are added in Settings › Authenticator (snip a QR code on the screen,
/// paste a key or link, import a backup), or from the offer that appears when you copy a 2FA link or key. The
/// entries are sealed on this PC (TotpStore) and never leave it.
/// </summary>
public sealed partial class NotchWindow
{
    const string TotpGlyph = "\uE8D7";

    TotpStore _totp = null!;
    NotchButton _totpToolBtn = null!;
    readonly StackPanel _totpPage = new() { IsVisible = false };
    readonly StackPanel _totpRows = new() { Spacing = 4 };
    readonly TextBlock _totpEmpty = new()
    {
        Text = L10n.T("No authenticator codes yet."),
        FontSize = 12.5, Foreground = Faint, Margin = new Thickness(2, 4, 2, 6),
    };
    readonly DispatcherTimer _totpTick = new() { Interval = TimeSpan.FromSeconds(1) };
    readonly List<TotpTile> _totpTiles = new();
    string? _copiedTotpId;
    long _copiedTotpUntil;
    string? _lastCopiedTotpCode;
    string? _lastSuggestedTotpSecret;
    bool _scanningQr;

    /// <summary>A tile's words, kept so the seconds tick without rebuilding the page (a click would otherwise miss).</summary>
    sealed record TotpTile(TotpEntry Entry, TextBlock Remaining, TextBlock Next, TextBlock Code);

    void InitTotp(IPlatformServices platform)
    {
        // Sealed with the system's own user protection (DPAPI, or the per-user key on Linux), like the friends key.
        _totp = new TotpStore(Path.Combine(Diag.Folder, "totp.json"), platform.Identity.Protect, platform.Identity.Unprotect);
        _totp.Changed += () => Dispatcher.UIThread.Post(() =>
        {
            if (_tool != Tool.Totp) return;
            ShowTotpPage();
            if (_state == NotchState.Expanded) ApplyState(animate: true); // the rows changed the page's height
        });
        _totpTick.Tick += (_, _) =>
        {
            if (_tool != Tool.Totp) _totpTick.Stop();
            else if (_state == NotchState.Expanded) UpdateTotpTiles();
        };
    }

    Control BuildTotpPage()
    {
        var header = new Grid { Margin = new Thickness(2, 0, 0, 6), ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        header.Children.Add(new TextBlock { Text = L10n.T("Authenticator"), FontSize = 11, Foreground = Dim, VerticalAlignment = VerticalAlignment.Center });
        var manageBtn = new NotchButton(new TextBlock { Text = "+", FontSize = 14, FontWeight = FontWeight.SemiBold, Foreground = Dim })
        {
            Width = 24, Height = 24, HorizontalAlignment = HorizontalAlignment.Right,
        };
        ToolTip.SetTip(manageBtn, L10n.T("Add or import 2FA codes in Settings"));
        manageBtn.Click += () => ShowHub("totp");
        Grid.SetColumn(manageBtn, 1);
        header.Children.Add(manageBtn);

        _totpPage.Children.Add(header);
        _totpPage.Children.Add(_totpEmpty);
        _totpPage.Children.Add(new ScrollViewer
        {
            MaxHeight = 230,
            VerticalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Hidden,
            Content = _totpRows,
        });
        return _totpPage;
    }

    void SetTotp(bool on)
    {
        _settings.Totp = on;
        _settings.Save();
        FollowClipboard();
        RefreshToolBar();
    }

    /// <summary>Lays the tiles out (two to a row) and starts the one-second tick while the page is open.</summary>
    void ShowTotpPage()
    {
        _totpRows.Children.Clear();
        _totpTiles.Clear();
        var entries = _totp.Active;
        _totpEmpty.IsVisible = entries.Count == 0;
        if (entries.Count == 0)
        {
            _totpTick.Stop();
            var addRow = NotchButton.Row(new TextBlock
            {
                Text = L10n.T("Add a QR code or key in Settings…"),
                FontSize = 12.5, Foreground = Look.Accent, Margin = new Thickness(4, 2),
            });
            addRow.Click += () => ShowHub("totp");
            _totpRows.Children.Add(addRow);
        }
        else
        {
            for (int i = 0; i < entries.Count; i += 2)
            {
                var pair = new Grid { ColumnDefinitions = new ColumnDefinitions("*,6,*") };
                pair.Children.Add(BuildTotpTile(entries[i]));
                if (i + 1 < entries.Count)
                {
                    var rightTile = BuildTotpTile(entries[i + 1]);
                    Grid.SetColumn(rightTile, 2);
                    pair.Children.Add(rightTile);
                }
                _totpRows.Children.Add(pair);
            }
            UpdateTotpTiles();
            if (!_totpTick.IsEnabled && _tool == Tool.Totp) _totpTick.Start();
        }
    }

    Control BuildTotpTile(TotpEntry entry)
    {
        var content = new StackPanel { Spacing = 2, Margin = new Thickness(4, 3) };

        var top = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        top.Children.Add(new TextBlock
        {
            Text = entry.DisplayTitle,
            FontSize = 12, FontWeight = FontWeight.Medium,
            Foreground = Dim,
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Margin = new Thickness(0, 0, 6, 0),
        });
        var remaining = new TextBlock { FontSize = 10, Foreground = Faint, VerticalAlignment = VerticalAlignment.Center };
        Grid.SetColumn(remaining, 1);
        top.Children.Add(remaining);
        content.Children.Add(top);

        // The code to come, small above the current one: never what a click copies.
        var next = new TextBlock { FontSize = 10, FontFamily = Fonts.Mono, Foreground = Faint };
        content.Children.Add(next);
        var code = new TextBlock { FontSize = 21, FontWeight = FontWeight.Bold, FontFamily = Fonts.Mono, Foreground = Look.Ink, MinHeight = 28, VerticalAlignment = VerticalAlignment.Center };
        content.Children.Add(code);

        _totpTiles.Add(new TotpTile(entry, remaining, next, code));
        var tile = NotchButton.Row(content);
        ToolTip.SetTip(tile, string.IsNullOrWhiteSpace(entry.Account)
            ? L10n.T("Click to copy the current code")
            : entry.Account + " · " + L10n.T("Click to copy the current code"));
        tile.Click += () => _ = CopyTotpCodeAsync(entry);
        return tile;
    }

    /// <summary>Brings every tile's code and countdown up to the second.</summary>
    void UpdateTotpTiles()
    {
        long nowMs = Environment.TickCount64;
        foreach (var tile in _totpTiles)
        {
            var (code, nextCode, rem, _) = TotpCode.Generate(tile.Entry);
            bool copied = _copiedTotpId == tile.Entry.Id && nowMs < _copiedTotpUntil;
            tile.Remaining.Text = $"{rem}s";
            tile.Remaining.Foreground = rem <= 5 ? RedBrush : Faint;
            tile.Next.Text = L10n.Format("Next {0}", TotpCode.Format(nextCode));
            tile.Code.Text = copied ? L10n.T("Copied") : TotpCode.Format(code);
            tile.Code.FontSize = copied ? 15 : 21;
            tile.Code.FontFamily = copied ? Look.Font : Fonts.Mono;
            tile.Code.Foreground = copied ? GreenBrush : (rem <= 5 ? RedBrush : Look.Ink);
        }
    }

    async Task CopyTotpCodeAsync(TotpEntry entry)
    {
        string code = TotpCode.Generate(entry).Code; // the code of this very second, not the one the tile showed
        _lastCopiedTotpCode = code;
        if (await TrySetClipboardAsync(code))
        {
            _copiedTotpId = entry.Id;
            _copiedTotpUntil = Environment.TickCount64 + 1400;
            if (_tool == Tool.Totp) UpdateTotpTiles();
        }
    }

    HubView BuildTotpSettingsPage() => new TotpSettingsPage(_totp, ScanQrFromScreenAsync,
        async code => { _lastCopiedTotpCode = code; return await TrySetClipboardAsync(code); });

    /// <summary>
    /// Reads the screen once and lets you drag a box over a QR code (Esc cancels). The Holm window steps aside
    /// meanwhile so what's under it can be scanned too.
    /// </summary>
    async Task<QrSnipResult> ScanQrFromScreenAsync()
    {
        if (_scanningQr) return new QrSnipResult(QrSnipStatus.Cancelled);
        _scanningQr = true;
        var hub = _settingsWindow;
        hub?.Hide();
        try
        {
            await Task.Delay(240); // let the window leave the screen before it is read
            var screen = ChosenScreen() ?? Screens.Primary ?? (Screens.All.Count > 0 ? Screens.All[0] : null);
            if (screen == null) return new QrSnipResult(QrSnipStatus.CaptureFailed);
            var bounds = screen.Bounds;
            var shot = await _screen.CaptureAsync(bounds.X, bounds.Y, bounds.Width, bounds.Height);
            if (shot == null || shot.Width <= 0 || shot.Height <= 0) return new QrSnipResult(QrSnipStatus.CaptureFailed);
            var snip = new QrSnipWindow(shot, bounds, screen.Scaling);
            var done = new TaskCompletionSource<QrSnipResult>();
            snip.Done += result => done.TrySetResult(result);
            snip.Show();
            return await done.Task;
        }
        finally
        {
            _scanningQr = false;
            if (hub != null && hub == _settingsWindow) { hub.Show(); hub.Activate(); }
        }
    }

    /// <summary>
    /// Called when the clipboard changes: a 2FA link (otpauth://, a Google Authenticator export) or a setup key that
    /// was copied is offered for the authenticator. Looked at on this PC only; never kept, sent or logged.
    /// </summary>
    async Task CheckClipboardForTotpAsync()
    {
        if (!_settings.Totp || _busy || _taskVisible || _hiddenForFullscreen || HiddenByChoice || Clipboard is not { } clipboard) return;
        try
        {
            if (await PrivacyOfClipboardAsync(clipboard) != ClipPrivacy.Keep) return; // a password: not ours to read
            if (await clipboard.TryGetTextAsync() is not { } text) return;
            if (text == _lastCopiedTotpCode) return;

            var detected = TotpParser.DetectInClipboard(text);
            if (detected == null || detected.Count == 0) return;

            var fresh = detected.Where(e => !_totp.HasSecret(e.Secret)).ToList();
            if (fresh.Count == 0) return;

            string fingerprint = fresh[0].Secret;
            if (fingerprint == _lastSuggestedTotpSecret) return;
            _lastSuggestedTotpSecret = fingerprint;

            string title = fresh.Count == 1 ? L10n.Format("Add {0} to Authenticator?", fresh[0].DisplayTitle) : L10n.Format("Import {0} 2FA codes?", fresh.Count);
            string detail = fresh.Count == 1 ? L10n.T("2FA key found on the clipboard") : L10n.T("Google Authenticator export found on the clipboard");
            ShowTask(TotpGlyph, ShareBlue, title, detail, null,
                (L10n.T("Add"), () =>
                {
                    var added = _totp.AddMany(fresh);
                    HideTask();
                    string message = added.Count == 0
                        ? (_totp.LastError == "full" ? L10n.Format("You can store up to {0} codes", TotpStore.MaxEntries) : L10n.T("Couldn't save the code securely"))
                        : added.Count == 1 ? L10n.Format("Added {0}", added[0].DisplayTitle) : L10n.Format("Added {0} codes", added.Count);
                    ShowPeek(TotpGlyph, message, "", null);
                }),
                (L10n.T("Not now"), HideTask));
            _taskHide.Interval = TimeSpan.FromSeconds(18);
            _taskHide.Start();
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            Diag.Log("Authenticator clipboard: " + ex.GetType().Name); // never what was on the clipboard
        }
    }
}

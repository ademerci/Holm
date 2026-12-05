using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;
using Avalonia.Threading;
using WinNotch;

namespace Holm.App;

/// <summary>
/// Settings › Authenticator: manage TOTP codes, snip a QR code right from the screen, paste a secret or otpauth://
/// link, or import a Google Authenticator / Aegis / 2FAS backup. Secrets stay sealed on this computer.
/// </summary>
sealed class TotpSettingsPage : HubView
{
    const int MaxImportBytes = 4_000_000;

    readonly TotpStore _store;
    readonly Func<Task<QrSnipResult>> _scanScreenQr;
    readonly Func<string, Task<bool>> _copy;

    readonly StackPanel _list = new() { Spacing = 8 };
    readonly List<EntryRow> _rows = new();
    readonly TextBox _titleBox = HubTheme.Field(L10n.T("Title (e.g. GitHub, Google)"));
    readonly TextBox _secretBox = HubTheme.Field(L10n.T("Secret key, otpauth:// link, or Google Authenticator export"));
    readonly TextBlock _status = new()
    {
        FontSize = 12, Foreground = HubTheme.Dim, Margin = new Thickness(2, 6, 0, 0),
        TextWrapping = TextWrapping.Wrap, IsVisible = false,
    };
    readonly Border _unreadableBanner;
    readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromSeconds(1) };

    /// <summary>Live text fields of one row, updated every second without rebuilding the buttons under the pointer.</summary>
    sealed record EntryRow(TotpEntry Entry, TextBlock Next, TextBlock Code, TextBlock Remaining);

    public TotpSettingsPage(TotpStore store, Func<Task<QrSnipResult>> scanScreenQr, Func<string, Task<bool>> copy)
    {
        _store = store;
        _scanScreenQr = scanScreenQr;
        _copy = copy;

        var root = new StackPanel { Spacing = 14 };

        _unreadableBanner = Card(new TextBlock
        {
            Text = L10n.T("Previously saved authenticator codes couldn't be unlocked on this computer. They were kept aside so nothing is lost."),
            FontSize = 12, Foreground = HubTheme.Red, TextWrapping = TextWrapping.Wrap,
        });
        _unreadableBanner.IsVisible = _store.Unreadable;
        root.Children.Add(_unreadableBanner);

        // ── Quick actions: Scan QR on screen + Import backup file ──
        var actionBar = new WrapPanel { Orientation = Orientation.Horizontal };
        var scanBtn = HubTheme.Action(L10n.T("Scan QR on screen"), primary: true);
        scanBtn.Margin = new Thickness(0, 0, 8, 8);
        scanBtn.Click += async (_, _) =>
        {
            scanBtn.IsEnabled = false;
            try { await ScanFromScreenAsync(); }
            finally { scanBtn.IsEnabled = true; }
        };
        var importFileBtn = HubTheme.Action(L10n.T("Import file (Google Auth / Aegis / 2FAS)"));
        importFileBtn.Margin = new Thickness(0, 0, 8, 8);
        importFileBtn.Click += async (_, _) => await ImportFromFileAsync();
        actionBar.Children.Add(scanBtn);
        actionBar.Children.Add(importFileBtn);

        var addCard = new StackPanel { Spacing = 8 };
        addCard.Children.Add(new TextBlock { Text = L10n.T("Add authenticator code"), FontSize = 14, FontWeight = FontWeight.SemiBold });
        addCard.Children.Add(new TextBlock
        {
            Text = L10n.T("Snip any QR code on your screen (including Google Authenticator export QR codes), paste a secret key or otpauth:// link, or import a backup file."),
            FontSize = 12, Foreground = HubTheme.Dim, TextWrapping = TextWrapping.Wrap,
        });
        addCard.Children.Add(actionBar);

        var manualRow = new Grid { ColumnDefinitions = new ColumnDefinitions("180,8,*,8,Auto") };
        manualRow.Children.Add(_titleBox);
        Grid.SetColumn(_secretBox, 2);
        manualRow.Children.Add(_secretBox);
        var addBtn = HubTheme.Action(L10n.T("Add"));
        addBtn.Click += (_, _) => AddFromInputs();
        Grid.SetColumn(addBtn, 4);
        manualRow.Children.Add(addBtn);
        _secretBox.KeyDown += (_, e) => { if (e.Key == Key.Enter) { e.Handled = true; AddFromInputs(); } };
        addCard.Children.Add(manualRow);
        addCard.Children.Add(_status);

        root.Children.Add(Card(addCard));

        // ── Saved codes list ──
        var listHeader = new DockPanel { Margin = new Thickness(2, 4, 2, 0) };
        listHeader.Children.Add(new TextBlock { Text = L10n.T("Your codes"), FontSize = 14, FontWeight = FontWeight.SemiBold });
        var sealedNote = new TextBlock
        {
            Text = L10n.T("Encrypted on this computer"),
            FontSize = 11.5, Foreground = HubTheme.Green,
            HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center,
        };
        DockPanel.SetDock(sealedNote, Dock.Right);
        listHeader.Children.Add(sealedNote);
        root.Children.Add(listHeader);
        root.Children.Add(_list);

        Child = HubTheme.Scroller(root);

        _store.Changed += OnStoreChanged;
        _timer.Tick += (_, _) => UpdateCodes();
        RebuildList();
    }

    static Border Card(Control child) => new()
    {
        Background = HubTheme.Card,
        BorderBrush = HubTheme.Line,
        BorderThickness = new Thickness(1),
        CornerRadius = new CornerRadius(HubTheme.Round(12)),
        Padding = new Thickness(14),
        Child = child,
    };

    void OnStoreChanged() => Dispatcher.UIThread.Post(RebuildList);

    void ShowStatus(string text, bool isError = false)
    {
        _status.Text = text;
        _status.Foreground = isError ? HubTheme.Red : HubTheme.Green;
        _status.IsVisible = true;
    }

    async Task ScanFromScreenAsync()
    {
        var result = await _scanScreenQr();
        switch (result.Status)
        {
            case QrSnipStatus.Cancelled:
                return;
            case QrSnipStatus.CaptureFailed:
                ShowStatus(L10n.T("Couldn't read the screen right now."), isError: true);
                return;
            case QrSnipStatus.NoQr:
                ShowStatus(L10n.T("No QR code found in the selected area."), isError: true);
                return;
            case QrSnipStatus.Decoded when !string.IsNullOrWhiteSpace(result.Text):
                ImportRawText(result.Text, _titleBox.Text);
                return;
            default:
                ShowStatus(L10n.T("No QR code found in the selected area."), isError: true);
                return;
        }
    }

    async Task ImportFromFileAsync()
    {
        if (TopLevel.GetTopLevel(this)?.StorageProvider is not { } storage) return;
        var files = await storage.OpenFilePickerAsync(new FilePickerOpenOptions
        {
            Title = L10n.T("Import authenticator backup (JSON or otpauth:// text)"),
            AllowMultiple = false,
            FileTypeFilter = new[]
            {
                new FilePickerFileType(L10n.T("Authenticator exports")) { Patterns = new[] { "*.json", "*.txt", "*.uri", "*.2fas" } },
                FilePickerFileTypes.All,
            },
        });
        if (files.Count == 0) return;
        try
        {
            await using var stream = await files[0].OpenReadAsync();
            if (stream.CanSeek && stream.Length > MaxImportBytes)
            {
                ShowStatus(L10n.T("That file is too large to be an authenticator backup."), isError: true);
                return;
            }
            using var ms = new MemoryStream();
            var buf = new byte[16384];
            int total = 0, read;
            while ((read = await stream.ReadAsync(buf)) > 0)
            {
                total += read;
                if (total > MaxImportBytes)
                {
                    ShowStatus(L10n.T("That file is too large to be an authenticator backup."), isError: true);
                    return;
                }
                ms.Write(buf, 0, read);
            }
            ms.Position = 0;
            using var reader = new StreamReader(ms, Encoding.UTF8, detectEncodingFromByteOrderMarks: true);
            string content = reader.ReadToEnd();
            ImportRawText(content, null);
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            ShowStatus(L10n.Format("Couldn't read file: {0}", ex.Message), isError: true);
        }
    }

    void AddFromInputs()
    {
        string raw = (_secretBox.Text ?? "").Trim();
        if (raw.Length == 0)
        {
            ShowStatus(L10n.T("Enter a secret key or otpauth:// link."), isError: true);
            return;
        }
        ImportRawText(raw, _titleBox.Text);
    }

    void ImportRawText(string raw, string? fallbackTitle)
    {
        var parsed = TotpParser.ParseAny(raw, fallbackTitle);
        if (parsed.Count == 0)
        {
            ShowStatus(L10n.T("Couldn't recognize a TOTP secret, otpauth:// link, or backup export."), isError: true);
            return;
        }
        if (parsed.Count == 1)
        {
            if (!string.IsNullOrWhiteSpace(fallbackTitle)) parsed[0].Title = fallbackTitle.Trim();
            var saved = _store.Add(parsed[0]);
            if (saved != null)
            {
                _titleBox.Text = "";
                _secretBox.Text = "";
                ShowStatus(L10n.Format("Added {0}.", saved.DisplayTitle));
            }
            else
            {
                ShowStoreError();
            }
            return;
        }
        var added = _store.AddMany(parsed);
        if (added.Count > 0)
        {
            _titleBox.Text = "";
            _secretBox.Text = "";
            ShowStatus(L10n.Format("Imported {0} authenticator codes.", added.Count));
        }
        else if (_store.LastError != null)
        {
            ShowStoreError();
        }
        else
        {
            ShowStatus(L10n.T("All codes in that export are already in Holm."));
        }
    }

    void ShowStoreError()
    {
        if (_store.LastError == "full")
            ShowStatus(L10n.Format("You can store up to {0} codes.", TotpStore.MaxEntries), isError: true);
        else
            ShowStatus(L10n.T("Couldn't save the code securely."), isError: true);
    }

    void RebuildList()
    {
        _unreadableBanner.IsVisible = _store.Unreadable;
        _list.Children.Clear();
        _rows.Clear();
        var entries = _store.Active;
        if (entries.Count == 0)
        {
            _timer.Stop();
            _list.Children.Add(Card(new TextBlock
            {
                Text = L10n.T("No authenticator codes yet. Scan a QR code on your screen or paste a setup key above."),
                Foreground = HubTheme.Dim, FontSize = 13, TextWrapping = TextWrapping.Wrap,
            }));
            return;
        }

        foreach (var entry in entries)
        {
            var e = entry;
            var row = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto,Auto,Auto") };

            var left = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            left.Children.Add(new TextBlock { Text = e.DisplayTitle, FontSize = 14, FontWeight = FontWeight.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis });
            if (!string.IsNullOrWhiteSpace(e.Account))
                left.Children.Add(new TextBlock { Text = e.Account, FontSize = 11.5, Foreground = HubTheme.Dim, TextTrimming = TextTrimming.CharacterEllipsis });
            row.Children.Add(left);

            var nextText = new TextBlock
            {
                FontSize = 10.5, FontFamily = Fonts.Mono, Foreground = HubTheme.Faint,
                HorizontalAlignment = HorizontalAlignment.Right,
            };
            var codeText = new TextBlock
            {
                FontSize = 20, FontWeight = FontWeight.Bold, FontFamily = Fonts.Mono, Foreground = Look.Ink,
                HorizontalAlignment = HorizontalAlignment.Right,
            };
            var remText = new TextBlock
            {
                FontSize = 11.5, Foreground = HubTheme.Faint,
                VerticalAlignment = VerticalAlignment.Center, Width = 28,
            };

            var codeStack = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center, Spacing = 8, Margin = new Thickness(12, 0) };
            var codeCol = new StackPanel { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Center };
            codeCol.Children.Add(nextText);
            codeCol.Children.Add(codeText);
            codeStack.Children.Add(codeCol);
            codeStack.Children.Add(remText);
            Grid.SetColumn(codeStack, 1);
            row.Children.Add(codeStack);

            var copyBtn = HubTheme.Action(L10n.T("Copy"));
            copyBtn.Margin = new Thickness(0, 0, 6, 0);
            copyBtn.Click += async (_, _) =>
            {
                string fresh = TotpCode.Generate(e).Code;
                if (await _copy(fresh)) ShowStatus(L10n.Format("Copied code for {0}.", e.DisplayTitle));
                else ShowStatus(L10n.T("Clipboard busy, try again"), isError: true);
            };
            Grid.SetColumn(copyBtn, 2);
            row.Children.Add(copyBtn);

            var delBtn = HubTheme.Action(L10n.T("Delete"));
            delBtn.Click += (_, _) =>
            {
                if (_store.Delete(e.Id)) ShowStatus(L10n.Format("Removed {0}.", e.DisplayTitle));
                else ShowStoreError();
            };
            Grid.SetColumn(delBtn, 3);
            row.Children.Add(delBtn);

            _rows.Add(new EntryRow(e, nextText, codeText, remText));
            _list.Children.Add(Card(row));
        }

        UpdateCodes();
        if (!_timer.IsEnabled) _timer.Start();
    }

    void UpdateCodes()
    {
        foreach (var row in _rows)
        {
            var (code, nextCode, rem, _) = TotpCode.Generate(row.Entry);
            row.Next.Text = L10n.Format("Next {0}", TotpCode.Format(nextCode));
            row.Code.Text = TotpCode.Format(code);
            row.Code.Foreground = rem <= 5 ? HubTheme.Red : Look.Ink;
            row.Remaining.Text = $"{rem}s";
            row.Remaining.Foreground = rem <= 5 ? HubTheme.Red : HubTheme.Faint;
        }
    }

    public override void Detach()
    {
        _timer.Stop();
        _store.Changed -= OnStoreChanged;
    }
}

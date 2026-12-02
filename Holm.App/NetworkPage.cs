using System;
using System.IO;
using System.Net.Http;
using System.Net.NetworkInformation;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The Wi-Fi page of the Holm window (the WPF app's NetworkPage; SpeedTest and NetworkInfo linked): a speed test that
/// runs when you press Start, and the connection's details (network, signal, addresses, gateway, DNS). A value is
/// copied with a click. Leaving the page stops a test that's running.
/// </summary>
internal sealed class NetworkPage : HubView
{
    readonly Func<NetworkLink?> _link;
    readonly Func<string, Task<bool>> _copy;
    readonly TextBlock _big = new() { Text = "–", FontSize = 40, FontWeight = FontWeight.SemiBold };
    readonly TextBlock _phase = new() { FontSize = 12, Foreground = HubTheme.Dim, Margin = new Thickness(0, 2, 0, 0) };
    readonly TextBlock _ping = Value(), _down = Value(), _up = Value();
    readonly TextBlock _via = new() { FontSize = 11, Foreground = HubTheme.Faint, Margin = new Thickness(0, 14, 0, 0), TextWrapping = TextWrapping.Wrap };
    readonly Button _go = HubTheme.Action(L10n.T("Start"), primary: true);
    readonly StackPanel _rows = new();
    readonly DispatcherTimer _settle = new() { Interval = TimeSpan.FromSeconds(1) };
    CancellationTokenSource? _cancel;
    SpeedProgress? _last;
    bool _detached;

    public NetworkPage(Func<NetworkLink?> link, Func<string, Task<bool>> copy)
    {
        _link = link;
        _copy = copy;
        var content = new StackPanel();

        // ── the speed test ──
        var test = new StackPanel();
        var top = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        var number = new StackPanel { Orientation = Orientation.Horizontal };
        number.Children.Add(_big);
        number.Children.Add(new TextBlock { Text = "Mbps", FontSize = 14, Foreground = HubTheme.Dim, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(8, 0, 0, 9) });
        var words = new StackPanel();
        words.Children.Add(number);
        words.Children.Add(_phase);
        top.Children.Add(words);
        _go.Padding = new Thickness(22, 7, 22, 7);
        _go.VerticalAlignment = VerticalAlignment.Center;
        _go.Click += (_, _) => { if (_cancel != null) _cancel.Cancel(); else _ = RunAsync(); };
        Grid.SetColumn(_go, 1);
        top.Children.Add(_go);
        test.Children.Add(top);
        var stats = new UniformGrid { Columns = 3, Margin = new Thickness(0, 18, 0, 0) };
        stats.Children.Add(Stat("Ping", _ping));
        stats.Children.Add(Stat("Download", _down));
        stats.Children.Add(Stat("Upload", _up));
        test.Children.Add(stats);
        test.Children.Add(_via);
        content.Children.Add(Card(test));

        // ── the connection ──
        var caption = HubTheme.Caption(L10n.T("Connection"));
        caption.Margin = new Thickness(4, 22, 0, 8);
        content.Children.Add(caption);
        content.Children.Add(Card(_rows, new Thickness(18, 6, 18, 6)));
        content.Children.Add(new TextBlock
        {
            Text = L10n.T("Read from this computer. Click a value to copy it."), FontSize = 11, Foreground = HubTheme.Faint, Margin = new Thickness(4, 8, 0, 0),
        });
        Child = HubTheme.Scroller(content);

        _settle.Tick += (_, _) => { _settle.Stop(); ShowDetails(); };
        Show(null, L10n.T("Measures ping, download and upload in about 15 seconds."));
        NetworkChange.NetworkAddressChanged += OnAddressChanged;
        ShowDetails();
    }

    public override void Detach()
    {
        _detached = true;
        NetworkChange.NetworkAddressChanged -= OnAddressChanged;
        _settle.Stop();
        _cancel?.Cancel();
    }

    void OnAddressChanged(object? sender, EventArgs e) => Dispatcher.UIThread.Post(() =>
    {
        if (_detached) return;
        _settle.Stop();
        _settle.Start();
    });

    async void ShowDetails()
    {
        var (link, details) = await Task.Run(() =>
        {
            var link = _link();
            return (link, NetworkInfo.Read(link?.AdapterId));
        });
        if (_detached) return;
        _rows.Children.Clear();
        var rows = NetworkInfo.Rows(link, details);
        if (rows.Count == 0)
        {
            _rows.Children.Add(new TextBlock { Text = L10n.T("Not connected to a network."), Foreground = HubTheme.Dim, Margin = new Thickness(0, 10, 0, 10) });
            return;
        }
        for (int i = 0; i < rows.Count; i++)
        {
            if (i > 0) _rows.Children.Add(new Border { Height = 1, Background = HubTheme.Line });
            _rows.Children.Add(Row(rows[i].Label, rows[i].Value));
        }
    }

    async Task RunAsync()
    {
        using var cancel = new CancellationTokenSource();
        _cancel = cancel;
        _go.Content = L10n.T("Stop");
        var progress = new Progress<SpeedProgress>(p => { if (_cancel == cancel) Show(p, null); });
        try
        {
            _last = await SpeedTest.RunAsync(progress, cancel.Token);
            Show(_last, null);
        }
        catch (OperationCanceledException) when (cancel.IsCancellationRequested)
        {
            if (!_detached) Show(_last, L10n.T("Stopped."));
        }
        catch (Exception ex) when (ex is HttpRequestException or IOException or OperationCanceledException)
        {
            Diag.Log("Speed test: " + ex.GetType().Name);
            Show(_last, L10n.T("The test server couldn't be reached. Check the connection and try again."));
        }
        finally
        {
            _cancel = null;
            _go.Content = _last == null ? L10n.T("Start") : L10n.T("Again");
        }
    }

    /// <summary>The big number is what's being measured now, or the download once it's done.</summary>
    void Show(SpeedProgress? p, string? note)
    {
        _ping.Text = p?.PingMs is { } ping ? SpeedTest.FormatPing(ping) + " ms" : "–";
        _down.Text = p?.DownMbps is { } down && p.Phase != SpeedPhase.Download ? SpeedTest.FormatMbps(down) + " Mbps" : "–";
        _up.Text = p?.UpMbps is { } up && p.Phase == SpeedPhase.Done ? SpeedTest.FormatMbps(up) + " Mbps" : "–";
        double? big = p?.Phase switch
        {
            SpeedPhase.Download or SpeedPhase.Done => p.DownMbps,
            SpeedPhase.Upload => p.UpMbps,
            _ => null,
        };
        _big.Text = big is { } value ? SpeedTest.FormatMbps(value) : "–";
        _phase.Text = note ?? p?.Phase switch
        {
            SpeedPhase.Ping => L10n.T("Measuring ping…"),
            SpeedPhase.Download => L10n.T("Measuring download…"),
            SpeedPhase.Upload => L10n.T("Measuring upload…"),
            SpeedPhase.Done => "Download",
            _ => "",
        };
        _via.Text = p?.PublicIp == null && p?.Server == null ? L10n.T("Runs against Cloudflare's public speed test. Uses up to ~600 MB on a very fast line.")
            : L10n.T("Via Cloudflare") + (p!.Server is { } s ? $" ({s})" : "") + (p.PublicIp is { } ip ? " · public IP " + ip : "");
    }

    static TextBlock Value() => new() { Text = "–", FontSize = 17, FontWeight = FontWeight.SemiBold, Margin = new Thickness(0, 2, 0, 0) };

    static Control Stat(string label, TextBlock value)
    {
        var stack = new StackPanel();
        stack.Children.Add(new TextBlock { Text = label, FontSize = 12, Foreground = HubTheme.Dim });
        stack.Children.Add(value);
        return stack;
    }

    static Border Card(Control child, Thickness? padding = null) => new()
    {
        Background = HubTheme.Card, CornerRadius = new CornerRadius(12), Padding = padding ?? new Thickness(18), Child = child,
    };

    /// <summary>A label and its value; clicking the value copies it.</summary>
    Control Row(string label, string value)
    {
        var grid = new Grid { Margin = new Thickness(0, 9, 0, 9), Background = Brushes.Transparent, Cursor = new Cursor(StandardCursorType.Hand), ColumnDefinitions = new ColumnDefinitions("150,*") };
        ToolTip.SetTip(grid, L10n.T("Click to copy"));
        var name = new TextBlock { Text = label, Foreground = HubTheme.Dim };
        grid.Children.Add(name);
        var text = new TextBlock { Text = value, TextWrapping = TextWrapping.Wrap };
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        grid.PointerReleased += async (_, _) =>
        {
            if (!await _copy(value)) return; // the clipboard is busy
            name.Text = L10n.T("Copied");
            name.Foreground = HubTheme.Green;
            DispatcherTimer.RunOnce(() => { name.Text = label; name.Foreground = HubTheme.Dim; }, TimeSpan.FromSeconds(1.5));
        };
        return grid;
    }
}

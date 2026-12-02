using System;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;

namespace Holm.App;

/// <summary>
/// The colour picker in the Holm window's tools, beside Wi-Fi: Pick a color hides the window, the next click on the
/// screen picks a pixel (Esc cancels), and its hex code goes on the clipboard and shows here with its colour.
/// </summary>
internal sealed class ColorPickerPage : HubView
{
    readonly Func<Task<(string? Hex, Color Color)>> _pick;
    readonly Border _swatch = new() { Width = 56, Height = 56, CornerRadius = new CornerRadius(12), BorderBrush = HubTheme.Line, BorderThickness = new Thickness(1) };
    readonly TextBlock _hex = new() { Text = "–", FontSize = 28, FontWeight = FontWeight.SemiBold };
    readonly TextBlock _note = new() { FontSize = 12, Foreground = HubTheme.Dim, Margin = new Thickness(0, 2, 0, 0), TextWrapping = TextWrapping.Wrap };
    readonly Button _go = HubTheme.Action(L10n.T("Pick a color"), primary: true);

    public ColorPickerPage(Func<Task<(string? Hex, Color Color)>> pick, (string Hex, Color Color)? last)
    {
        _pick = pick;
        var top = new Grid { ColumnDefinitions = new ColumnDefinitions("Auto,*,Auto") };
        _swatch.VerticalAlignment = VerticalAlignment.Center;
        top.Children.Add(_swatch);
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(16, 0, 12, 0) };
        words.Children.Add(_hex);
        words.Children.Add(_note);
        Grid.SetColumn(words, 1);
        top.Children.Add(words);
        _go.Padding = new Thickness(22, 7, 22, 7);
        _go.VerticalAlignment = VerticalAlignment.Center;
        _go.Click += async (_, _) =>
        {
            _go.IsEnabled = false;
            try { if (await _pick() is ({ } hex, var color)) Show(hex, color); }
            finally { _go.IsEnabled = true; }
        };
        Grid.SetColumn(_go, 2);
        top.Children.Add(_go);

        var content = new StackPanel();
        content.Children.Add(new Border { Background = HubTheme.Card, CornerRadius = new CornerRadius(12), Padding = new Thickness(18), Child = top });
        content.Children.Add(new TextBlock
        {
            Text = L10n.T("Pick a color from the screen (Esc cancels)"), FontSize = 11, Foreground = HubTheme.Faint, Margin = new Thickness(4, 8, 0, 0),
        });
        Child = HubTheme.Scroller(content);

        if (last is { } shown) Show(shown.Hex, shown.Color);
        else
        {
            _swatch.Background = HubTheme.Hover;
            _note.Text = L10n.T("The hex code goes on the clipboard.");
        }
    }

    void Show(string hex, Color color)
    {
        _swatch.Background = new SolidColorBrush(color);
        _hex.Text = hex;
        _note.Text = L10n.T("Copied to the clipboard");
    }
}

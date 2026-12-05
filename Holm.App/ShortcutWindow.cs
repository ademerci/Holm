using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Holm.Platform;

namespace Holm.App;

/// <summary>
/// "Press the new shortcut": records one key combination for the notch (Settings › General › Change). Esc cancels.
/// Takes Ctrl, Alt, Shift and Win with a letter, a digit, F1–F12 or Space; an F-key may stand alone.
/// </summary>
sealed class ShortcutWindow : Window
{
    readonly TaskCompletionSource<HotKeyCombo?> _result = new();
    readonly TextBlock _shown, _hint;

    ShortcutWindow(HotKeyCombo current)
    {
        Title = L10n.T("Keyboard shortcut");
        Width = 380;
        SizeToContent = SizeToContent.Height;
        CanResize = false;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Background = HubTheme.Raised;
        Foreground = Look.Ink;
        FontFamily = Look.Font;
        Fonts.ApplyRendering(this);
        var stack = new StackPanel { Margin = new Thickness(22), Spacing = 10 };
        stack.Children.Add(new TextBlock { Text = L10n.T("Press the new shortcut"), FontSize = 17, FontWeight = FontWeight.SemiBold });
        stack.Children.Add(new TextBlock
        {
            Text = L10n.T("It opens and closes the notch from anywhere. Ctrl, Alt or Win with a letter, a digit, F1–F12 or Space. Esc cancels."),
            Foreground = HubTheme.Dim, FontSize = 12.5, TextWrapping = TextWrapping.Wrap,
        });
        _shown = new TextBlock { Text = current.ToString(), FontSize = 26, FontWeight = FontWeight.SemiBold, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 10, 0, 4) };
        stack.Children.Add(_shown);
        _hint = new TextBlock { Text = L10n.T("Now: ") + current, Foreground = HubTheme.Dim, FontSize = 12, HorizontalAlignment = HorizontalAlignment.Center };
        stack.Children.Add(_hint);
        Content = stack;
        Closed += (_, _) => _result.TrySetResult(null);
    }

    public static async Task<HotKeyCombo?> AskAsync(Window? owner, HotKeyCombo current)
    {
        var window = new ShortcutWindow(current);
        if (owner != null && owner.IsVisible) await window.ShowDialog(owner);
        else window.Show();
        return await window._result.Task;
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        e.Handled = true;
        if (e.Key == Key.Escape) { Close(); return; }
        string? key = e.Key switch
        {
            >= Key.A and <= Key.Z => e.Key.ToString(),
            >= Key.D0 and <= Key.D9 => ((int)(e.Key - Key.D0)).ToString(),
            >= Key.F1 and <= Key.F12 => e.Key.ToString(),
            Key.Space => "Space",
            _ => null,
        };
        var mods = HotKeyModifiers.None;
        if (e.KeyModifiers.HasFlag(KeyModifiers.Control)) mods |= HotKeyModifiers.Ctrl;
        if (e.KeyModifiers.HasFlag(KeyModifiers.Alt)) mods |= HotKeyModifiers.Alt;
        if (e.KeyModifiers.HasFlag(KeyModifiers.Shift)) mods |= HotKeyModifiers.Shift;
        if (e.KeyModifiers.HasFlag(KeyModifiers.Meta)) mods |= HotKeyModifiers.Win;
        if (key == null) { _shown.Text = Preview(mods) + "…"; return; } // only modifiers so far
        var combo = new HotKeyCombo(mods, key);
        _shown.Text = combo.ToString();
        if (!combo.IsValid)
        {
            _hint.Text = L10n.T("Add Ctrl, Alt or Win (or use an F-key)");
            _hint.Foreground = HubTheme.Red;
            return;
        }
        _result.TrySetResult(combo);
        Close();
    }

    static string Preview(HotKeyModifiers mods) => mods == HotKeyModifiers.None ? "" : new HotKeyCombo(mods, "A").ToString()[..^1];
}

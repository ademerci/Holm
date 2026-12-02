using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;

namespace Holm.App;

/// <summary>
/// Settings › Language: its own page in the sidebar, so it's found without knowing it once sat under Design.
/// Holm reads the language at start, so the page offers to restart.
/// </summary>
public sealed partial class NotchWindow
{
    sealed class LanguageView : HubView { }

    HubView LanguagePage()
    {
        var content = new StackPanel { Spacing = 6 };
        var restart = RestartBanner();
        content.Children.Add(restart);
        var list = new StackPanel { Spacing = 6 };
        content.Children.Add(list);

        void Fill()
        {
            list.Children.Clear();
            foreach (var entry in L10n.Languages)
            {
                bool chosen = entry.Code == _settings.Language;
                var row = new DockPanel();
                var check = HubTheme.Glyph("", 13, HubTheme.Accent);
                check.IsVisible = chosen;
                check.VerticalAlignment = VerticalAlignment.Center;
                DockPanel.SetDock(check, Dock.Right);
                row.Children.Add(check);
                row.Children.Add(new TextBlock
                {
                    Text = entry.Code == "system" ? L10n.T(entry.Label) : entry.Label, VerticalAlignment = VerticalAlignment.Center,
                    FontWeight = chosen ? FontWeight.SemiBold : FontWeight.Normal,
                });
                var item = new Border
                {
                    Background = chosen ? HubTheme.Selected : HubTheme.Card, CornerRadius = new CornerRadius(HubTheme.Round(10)),
                    Padding = new Thickness(14, 11), Cursor = new Cursor(StandardCursorType.Hand), Child = row,
                };
                if (!chosen)
                {
                    item.PointerEntered += (_, _) => item.Background = HubTheme.Hover;
                    item.PointerExited += (_, _) => item.Background = HubTheme.Card;
                }
                item.PointerReleased += (_, _) =>
                {
                    if (chosen) return;
                    _settings.Language = entry.Code;
                    _settings.Save();
                    restart.IsVisible = true;
                    Fill();
                };
                list.Children.Add(item);
            }
        }
        Fill();

        return new LanguageView { Child = HubTheme.Scroller(content) };
    }
}

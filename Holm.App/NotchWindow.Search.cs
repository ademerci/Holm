using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using Holm.App.Controls;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The search tool: type what you want to look up, press Enter, and the results open in your browser with the
/// search engine picked under the field. Nothing is sent before Enter, and the typed words aren't kept.
/// </summary>
public sealed partial class NotchWindow
{
    readonly StackPanel _searchPage = new() { IsVisible = false };
    readonly TextBox _searchBox = NotchTextBox();
    readonly TextBlock _searchPlaceholder = Placeholder(L10n.T("Search the web"));
    readonly TextBlock _searchHint = new() { FontSize = 11, Foreground = Dim, Margin = new Thickness(4, 6, 0, 4), TextTrimming = TextTrimming.CharacterEllipsis };
    readonly List<(string Id, NotchButton Button, IBrush Fill)> _searchEngines = new();
    NotchButton _searchToolBtn = null!;

    Control BuildSearchPage()
    {
        _searchBox.MaxLength = 500;
        _searchBox.TextChanged += (_, _) => _searchPlaceholder.IsVisible = string.IsNullOrEmpty(_searchBox.Text);
        _searchBox.AddHandler(KeyDownEvent, (_, e) =>
        {
            if (e.Key != Key.Enter) return;
            e.Handled = true;
            RunSearch();
        }, RoutingStrategies.Tunnel);
        AllowTyping(_searchBox);
        var field = new Grid();
        field.Children.Add(_searchBox);
        field.Children.Add(_searchPlaceholder);

        var engines = new WrapPanel { Margin = new Thickness(-3, 8, 0, 0) };
        foreach (var engine in WebSearch.Engines)
        {
            var button = NotchButton.Pill();
            button.Label = engine.Name;
            button.Margin = new Thickness(3);
            button.Click += () => PickSearchEngine(engine.Id);
            _searchEngines.Add((engine.Id, button, button.Rest));
            engines.Children.Add(button);
        }

        _searchPage.Children.Add(PageTitle(L10n.T("Search")));
        _searchPage.Children.Add(field);
        _searchPage.Children.Add(engines);
        _searchPage.Children.Add(_searchHint);
        return _searchPage;
    }

    void ShowSearchPage()
    {
        _searchPlaceholder.IsVisible = string.IsNullOrEmpty(_searchBox.Text);
        string chosen = WebSearch.Find(_settings.SearchEngine).Id;
        foreach (var (id, button, rest) in _searchEngines)
        {
            bool on = id == chosen; // in the accent, as the calculator's lit key
            button.Rest = on ? Look.Accent : rest;
            ((TextBlock)button.Child!).Foreground = on ? Look.OnAccent : Look.Ink;
        }
        _searchHint.Text = L10n.Format("Enter opens {0} in your browser", WebSearch.Find(chosen).Name);
    }

    void PickSearchEngine(string id)
    {
        _settings.SearchEngine = id;
        _settings.Save();
        ShowSearchPage();
        if (_typing) _searchBox.Focus();
    }

    void RunSearch()
    {
        if (WebSearch.Url(_settings.SearchEngine, _searchBox.Text) is not { } url) return;
        try { _shell.Open(url); }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            _searchHint.Text = L10n.T("No browser to open the results");
            return;
        }
        _searchBox.Text = "";
        CloseFromInside(); // the browser comes to the front with the results
    }
}

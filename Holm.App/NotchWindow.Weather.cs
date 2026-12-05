using System;
using System.Collections.Generic;
using System.Net.Http;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using Holm.Platform;
using WinNotch;

namespace Holm.App;

/// <summary>
/// The weather where you say you are (the WPF app's MainWindow.Weather.cs, with its Weather.cs linked): the
/// temperature and a symbol in the idle notch, the sky and the next hour's rain beside the clock in the open notch.
/// From Open-Meteo, at most every 30 minutes, for a city you type or approximate system location where supported.
/// </summary>
public sealed partial class NotchWindow
{
    static string WeatherPlaceLabel(string place) => place == "Approximate location" ? L10n.T("Approximate location") : place;


    ILocationPlatform _location = null!;
    WeatherNow? _weather;
    DateTime? _weatherAt;
    readonly DispatcherTimer _weatherTick = new() { Interval = Weather.Every };
    bool _fetchingWeather, _choosingPlace, _locatingWeather, _locationAttempted, _weatherClosed;
    CancellationTokenSource? _locationCancel, _placeSearch, _placeSuggest;
    IReadOnlyList<WeatherPlace> _weatherSuggestions = Array.Empty<WeatherPlace>();
    readonly List<(Border Row, TextBlock Name)> _weatherSuggestRows = new();
    int _weatherSuggestIndex = -1;

    void InitWeather(IPlatformServices platform) => _location = platform.Location;

    readonly StackPanel _idleWeather = new() { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center, IsVisible = false };
    readonly Border _idleWeatherIcon = new() { VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock _idleWeatherText = new() { FontSize = 11, FontWeight = FontWeight.SemiBold, Foreground = Dim, Margin = new Thickness(4, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };

    readonly StackPanel _weatherLine = new() { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(12, 2, 0, 0), Background = Brushes.Transparent, Cursor = new Cursor(StandardCursorType.Hand), IsVisible = false };
    readonly Border _weatherIconHost = new() { VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock _weatherTemp = new Holm.App.Controls.DotTextBlock { FontFamily = DisplayFont, FontSize = 26, FontWeight = FontWeight.Light, Margin = new Thickness(8, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center };
    readonly TextBlock _weatherText = new() { FontSize = 11, Foreground = Dim, HorizontalAlignment = HorizontalAlignment.Right, MaxWidth = 230, TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(0, 1, 0, 0) };
    readonly TextBlock _rainText = new() { FontSize = 11, Foreground = Look.Pick(Dim, Brush("#FF64D2FF")), HorizontalAlignment = HorizontalAlignment.Right, MaxWidth = 230, TextTrimming = TextTrimming.CharacterEllipsis, Margin = new Thickness(0, 1, 0, 0) };
    readonly TextBlock _weatherAdd = new() { Text = "+ " + L10n.T("Weather"), FontSize = 11, Foreground = Faint, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(12, 6, 0, 0), Cursor = new Cursor(StandardCursorType.Hand), IsVisible = false };
    readonly StackPanel _weatherSetup = new() { Margin = new Thickness(0, 10, 0, 0), IsVisible = false };
    readonly TextBox _weatherBox = NotchTextBox();
    readonly TextBlock _weatherPlaceholder = Placeholder(L10n.T("Your city, for the weather"));
    readonly TextBlock _weatherHint = new() { Text = L10n.T("Type a city to see suggestions"), FontSize = 11, Foreground = Dim, Margin = new Thickness(4, 6, 0, 0), TextTrimming = TextTrimming.CharacterEllipsis };
    readonly StackPanel _weatherSuggestList = new() { Spacing = 2 };
    readonly Border _weatherSuggestBox = new()
    {
        Margin = new Thickness(0, 6, 0, 0),
        Padding = new Thickness(4),
        CornerRadius = new CornerRadius(Look.Pick(3, 10)),
        Background = Look.InkA(0x12),
        BorderBrush = Look.InkA(0x1C),
        BorderThickness = new Thickness(1),
        IsVisible = false,
    };

    /// <summary>Builds the weather's parts and puts them beside the idle clock and the open notch's clock.</summary>
    void BuildWeather(Grid clockHeader)
    {
        _idleWeather.Children.Add(_idleWeatherIcon);
        _idleWeather.Children.Add(_idleWeatherText);
        _idleView.Children.Add(_idleWeather);

        var top = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
        top.Children.Add(_weatherIconHost);
        top.Children.Add(_weatherTemp);
        _weatherLine.Children.Add(top);
        _weatherLine.Children.Add(_weatherText);
        _weatherLine.Children.Add(_rainText);
        ToolTip.SetTip(_weatherLine, L10n.T("Change the place"));
        ToolTip.SetTip(_weatherAdd, L10n.T("Show the weather for your city"));
        Grid.SetColumn(_weatherLine, 1);
        Grid.SetColumn(_weatherAdd, 1);
        clockHeader.Children.Add(_weatherLine);
        clockHeader.Children.Add(_weatherAdd);
        _weatherLine.PointerReleased += ChoosePlaceOnClick;
        _weatherAdd.PointerReleased += ChoosePlaceOnClick;

        _weatherBox.MaxLength = 80;
        _weatherBox.TextChanged += (_, _) =>
        {
            _weatherPlaceholder.IsVisible = string.IsNullOrEmpty(_weatherBox.Text);
            if (_choosingPlace) _ = SuggestPlacesAsync(_weatherBox.Text ?? "");
        };
        _weatherBox.AddHandler(KeyDownEvent, (_, e) =>
        {
            if (e.Key == Key.Down && _weatherSuggestions.Count > 0)
            {
                e.Handled = true;
                SetWeatherSuggestHighlight((_weatherSuggestIndex + 1) % _weatherSuggestions.Count);
                return;
            }
            if (e.Key == Key.Up && _weatherSuggestions.Count > 0)
            {
                e.Handled = true;
                SetWeatherSuggestHighlight(_weatherSuggestIndex <= 0 ? _weatherSuggestions.Count - 1 : _weatherSuggestIndex - 1);
                return;
            }
            if (e.Key != Key.Enter) return;
            e.Handled = true;
            if (_weatherSuggestions.Count > 0 && _weatherSuggestIndex >= 0 && _weatherSuggestIndex < _weatherSuggestions.Count)
                ApplyPlace(_weatherSuggestions[_weatherSuggestIndex]);
            else if (_weatherSuggestions.Count > 0)
                ApplyPlace(_weatherSuggestions[0]);
            else
                _ = SearchPlaceAsync();
        }, RoutingStrategies.Tunnel);
        AllowTyping(_weatherBox);
        var field = new Grid();
        field.Children.Add(_weatherBox);
        field.Children.Add(_weatherPlaceholder);
        _weatherSuggestBox.Child = _weatherSuggestList;
        _weatherSetup.Children.Add(field);
        _weatherSetup.Children.Add(_weatherSuggestBox);
        _weatherSetup.Children.Add(_weatherHint);
        _clockPanel.Children.Add(_weatherSetup);

        _weatherTick.Tick += (_, _) => _ = RefreshWeatherAsync();
    }

    void StartWeather()
    {
        _weatherTick.Stop();
        ShowWeather();
        if (!_settings.Weather) { _locationCancel?.Cancel(); return; }
        if (_settings.WeatherLatitude == null || _settings.WeatherLongitude == null)
        {
            _ = LocateWeatherAsync();
            return;
        }
        _weatherTick.Start();
        _ = RefreshWeatherAsync();
    }

    async Task LocateWeatherAsync()
    {
        if (_weatherClosed || !_location.IsSupported || !_settings.Weather || !_settings.WeatherAutoLocation || _locatingWeather
            || _locationAttempted || _choosingPlace || (_settings.WeatherLatitude != null && _settings.WeatherLongitude != null)) return;
        _locationAttempted = true;
        _locatingWeather = true;
        using var cancel = new CancellationTokenSource(TimeSpan.FromSeconds(12));
        _locationCancel = cancel;
        ShowWeather();
        try
        {
            var place = await _location.TryGetApproximateAsync(cancel.Token);
            cancel.Token.ThrowIfCancellationRequested();
            if (place is not { } found || _weatherClosed || !_settings.Weather || !_settings.WeatherAutoLocation || _choosingPlace) return;
            _settings.WeatherPlace = found.Label;
            _settings.WeatherLatitude = found.Latitude;
            _settings.WeatherLongitude = found.Longitude;
            _settings.Save();
            StartWeather();
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            Diag.Log("Approximate weather location: " + ex.GetType().Name);
        }
        finally
        {
            _locationCancel = null;
            _locatingWeather = false;
            if (!_weatherClosed) ShowWeather();
        }
    }

    void SetWeatherAutoLocation(bool on)
    {
        _settings.WeatherAutoLocation = on;
        _settings.Save();
        if (!on) _locationCancel?.Cancel();
        else { _locationAttempted = false; StartWeather(); }
    }

    /// <summary>Asks Open-Meteo, unless it was asked less than 30 minutes ago (for this place).</summary>
    async Task RefreshWeatherAsync()
    {
#if DEBUG
        // HOLM_DEV_WEATHER="18.4,61,1": a temperature, a WMO code and day (1) or night (0), without asking anyone.
        if (Environment.GetEnvironmentVariable("HOLM_DEV_WEATHER") is { Length: > 0 } dev && dev.Split(',') is { Length: 3 } parts)
        {
            _weather = new WeatherNow(double.Parse(parts[0], System.Globalization.CultureInfo.InvariantCulture), int.Parse(parts[1]), parts[2] == "1", 20, 0.4);
            _weatherAt = DateTime.UtcNow;
            ShowWeather();
            return;
        }
#endif
        if (!_settings.Weather || _fetchingWeather || _settings.WeatherLatitude is not { } lat || _settings.WeatherLongitude is not { } lon) return;
        if (!Weather.Due(_weatherAt, DateTime.UtcNow)) return;
        _fetchingWeather = true;
        ShowWeather();
        try
        {
            using var cancel = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            var now = await Weather.NowAsync(lat, lon, cancel.Token);
            if (_settings.WeatherLatitude != lat || _settings.WeatherLongitude != lon) return;
            _weatherAt = DateTime.UtcNow;
            if (now != null) _weather = now;
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or JsonException or InvalidOperationException or KeyNotFoundException or FormatException)
        {
            Diag.Log("Weather: " + ex.GetType().Name);
            _weatherAt = DateTime.UtcNow - Weather.Every + TimeSpan.FromMinutes(5); // try again in five minutes, not at once
        }
        finally { _fetchingWeather = false; }
        // Hours old is no weather to show.
        if (_weatherAt is { } at && _weather != null && DateTime.UtcNow - at > TimeSpan.FromHours(3)) _weather = null;
        ShowWeather();
    }

    void ShowWeather()
    {
        var weather = _settings.Weather ? _weather : null;
        _idleWeather.IsVisible = weather != null;
        _idleClock.IsVisible = weather == null; // the weather takes the clock's place
        _weatherLine.IsVisible = weather != null && !_choosingPlace;
        _weatherSetup.IsVisible = _settings.Weather && _choosingPlace;
        _weatherAdd.IsVisible = _settings.Weather && !_choosingPlace && weather == null;
        _weatherAdd.Text = _locatingWeather ? L10n.T("Finding approximate location…")
            : _settings.WeatherLatitude == null ? (_locationAttempted ? L10n.T("Choose weather city") : "+ " + L10n.T("Weather"))
            : _fetchingWeather ? L10n.T("Loading weather…") : L10n.T("Weather unavailable · will retry"); // a place is saved: the fetch failed, not the city
        if (weather != null)
        {
            var kind = weather.RainNote != null ? WeatherKind.Rain : weather.Kind;
            _idleWeatherIcon.Child = WeatherIcons.Make(kind, weather.IsDay, 12, Dim);
            _idleWeatherText.Text = weather.Degrees;
            _weatherIconHost.Child = WeatherIcons.Make(weather.Kind, weather.IsDay, 24, Look.Ink);
            _weatherTemp.Text = weather.Degrees;
            _weatherText.Text = $"{L10n.T(weather.Summary)} · {WeatherPlaceLabel((_settings.WeatherPlace ?? "").Split(',')[0])}"; // the city is enough here
            _rainText.Text = weather.RainNote ?? "";
            _rainText.IsVisible = weather.RainNote != null;
        }
        RefreshHomePlayer();
        RefreshMediaWeather();
        UpdateWinter();
        if (_state == NotchState.Expanded) ApplyState(animate: true);
    }

    void ChoosePlaceOnClick(object? sender, PointerReleasedEventArgs e)
    {
        if (e.InitialPressMouseButton != MouseButton.Left) return;
        e.Handled = true;
        ChoosePlace();
    }

    void ChoosePlace()
    {
        _locationCancel?.Cancel();
        _placeSearch?.Cancel(); // a search from an earlier visit must not save a place later
        _placeSearch = null;
        ClearWeatherSuggestions();
        ShowTool(Tool.None);
        _choosingPlace = true;
        _weatherBox.Text = "";
        _weatherHint.Text = _settings.WeatherPlace is { } place ? L10n.T("Now: ") + WeatherPlaceLabel(place) : L10n.T("Type a city to see suggestions");
        ShowWeather();
        BeginTyping(_weatherBox);
    }

    void ApplyPlace(WeatherPlace place)
    {
        _placeSearch?.Cancel();
        _placeSearch = null;
        ClearWeatherSuggestions();
        _settings.WeatherPlace = place.Label;
        _settings.WeatherLatitude = place.Latitude;
        _settings.WeatherLongitude = place.Longitude;
        _settings.Save();
        _choosingPlace = false;
        _weather = null;
        _weatherAt = null; // a new place is asked about at once
        EndTyping();
        StartWeather();
    }

    void ClearWeatherSuggestions()
    {
        _placeSuggest?.Cancel();
        _placeSuggest?.Dispose();
        _placeSuggest = null;
        _weatherSuggestions = Array.Empty<WeatherPlace>();
        _weatherSuggestRows.Clear();
        _weatherSuggestIndex = -1;
        _weatherSuggestList.Children.Clear();
        bool wasVisible = _weatherSuggestBox.IsVisible;
        _weatherSuggestBox.IsVisible = false;
        if (wasVisible && _state == NotchState.Expanded) ApplyState(animate: true);
    }

    async Task SuggestPlacesAsync(string raw)
    {
        _placeSuggest?.Cancel();
        _placeSuggest?.Dispose();
        _placeSuggest = null;

        string name = raw.Trim();
        if (name.Length < 2)
        {
            ClearWeatherSuggestions();
            return;
        }

        var cts = new CancellationTokenSource();
        _placeSuggest = cts;
        try
        {
            await Task.Delay(250, cts.Token);
            if (_weatherClosed || _placeSuggest != cts || !_choosingPlace) return;
            var results = await Weather.SuggestAsync(name, cts.Token, count: 5);
            if (_weatherClosed || _placeSuggest != cts || !_choosingPlace) return;
            _weatherSuggestions = results;
            _weatherSuggestIndex = results.Count > 0 ? 0 : -1;
            RenderWeatherSuggestions();
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) when (ex is HttpRequestException or JsonException or InvalidOperationException or KeyNotFoundException or FormatException)
        {
            Diag.Log("Weather suggestions: " + ex.GetType().Name);
        }
    }

    void RenderWeatherSuggestions()
    {
        _weatherSuggestList.Children.Clear();
        _weatherSuggestRows.Clear();
        if (_weatherSuggestions.Count == 0)
        {
            bool wasVisible = _weatherSuggestBox.IsVisible;
            _weatherSuggestBox.IsVisible = false;
            if (wasVisible && _state == NotchState.Expanded) ApplyState(animate: true);
            return;
        }
        for (int i = 0; i < _weatherSuggestions.Count; i++)
        {
            var place = _weatherSuggestions[i];
            int idx = i;
            bool active = idx == _weatherSuggestIndex;
            string detail = place.Label.Length > place.Name.Length && place.Label.StartsWith(place.Name + ", ", StringComparison.Ordinal)
                ? place.Label[(place.Name.Length + 2)..]
                : "";

            var nameBlock = new TextBlock
            {
                Text = place.Name,
                FontSize = 12,
                FontWeight = active ? FontWeight.SemiBold : FontWeight.Normal,
                Foreground = Look.Ink,
                VerticalAlignment = VerticalAlignment.Center,
            };
            var textRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            textRow.Children.Add(nameBlock);
            if (detail.Length > 0)
            {
                textRow.Children.Add(new TextBlock
                {
                    Text = detail,
                    FontSize = 11,
                    Foreground = Dim,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                    VerticalAlignment = VerticalAlignment.Center,
                });
            }

            var row = new Border
            {
                Padding = new Thickness(8, 5),
                CornerRadius = new CornerRadius(Look.Pick(3, 7)),
                Background = active ? Look.InkA(0x20) : Brushes.Transparent,
                Cursor = new Cursor(StandardCursorType.Hand),
                Child = textRow,
            };
            row.PointerEntered += (_, _) => SetWeatherSuggestHighlight(idx);
            row.PointerPressed += (_, e) =>
            {
                if (e.GetCurrentPoint(row).Properties.IsLeftButtonPressed)
                {
                    e.Handled = true;
                    ApplyPlace(place);
                }
            };
            _weatherSuggestRows.Add((row, nameBlock));
            _weatherSuggestList.Children.Add(row);
        }
        _weatherSuggestBox.IsVisible = true;
        if (_state == NotchState.Expanded) ApplyState(animate: true);
    }

    void SetWeatherSuggestHighlight(int index)
    {
        if (_weatherSuggestIndex == index) return;
        if (_weatherSuggestIndex >= 0 && _weatherSuggestIndex < _weatherSuggestRows.Count)
        {
            var (prevRow, prevName) = _weatherSuggestRows[_weatherSuggestIndex];
            prevRow.Background = Brushes.Transparent;
            prevName.FontWeight = FontWeight.Normal;
        }
        _weatherSuggestIndex = index;
        if (index >= 0 && index < _weatherSuggestRows.Count)
        {
            var (row, name) = _weatherSuggestRows[index];
            row.Background = Look.InkA(0x20);
            name.FontWeight = FontWeight.SemiBold;
        }
    }

    async Task SearchPlaceAsync()
    {
        string name = (_weatherBox.Text ?? "").Trim();
        if (name.Length == 0 || _placeSearch != null) return; // one search at a time
        _weatherHint.Text = L10n.T("Looking for ") + name + "…";
        using var cancel = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        _placeSearch = cancel;
        try
        {
            var place = await Weather.FindAsync(name, cancel.Token);
            if (_placeSearch != cancel || !_choosingPlace) return; // Esc or closing meanwhile: save nothing
            if (place == null) { _weatherHint.Text = L10n.Format("No place called “{0}” – check the spelling or try a larger town nearby", name); return; }
            ApplyPlace(place);
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or JsonException or InvalidOperationException or KeyNotFoundException or FormatException)
        {
            Diag.Log("Weather place: " + ex.GetType().Name);
            if (_choosingPlace && _placeSearch == cancel) _weatherHint.Text = L10n.T("Can't reach the weather service – try again");
        }
        finally { if (_placeSearch == cancel) _placeSearch = null; }
    }

    /// <summary>Leaving the place field without a new city keeps the old one.</summary>
    void EndChoosingPlace()
    {
        if (!_choosingPlace) return;
        _placeSearch?.Cancel();
        _placeSearch = null;
        ClearWeatherSuggestions();
        _choosingPlace = false;
        ShowWeather();
    }

    /// <summary>Customize › Weather: on or off, and the place.</summary>
    void FillWeatherMenu(MenuItem menu)
    {
        menu.Items.Clear();
        var on = new MenuItem { Header = L10n.T("Show the weather"), ToggleType = MenuItemToggleType.CheckBox, IsChecked = _settings.Weather };
        on.Click += (_, _) =>
        {
            _settings.Weather = !_settings.Weather;
            _settings.Save();
            StartWeather();
        };
        menu.Items.Add(on);
        var place = new MenuItem { Header = _settings.WeatherPlace is { } name ? L10n.Format("Place: {0}…", WeatherPlaceLabel(name)) : L10n.T("Choose the place…"), IsEnabled = _settings.Weather };
        place.Click += (_, _) =>
        {
            SetExpanded(true);
            ChoosePlace();
        };
        menu.Items.Add(place);
        if (_location.IsSupported)
        {
            var automatic = new MenuItem { Header = L10n.T("Use approximate location"), IsEnabled = _settings.Weather && !_locatingWeather };
            ToolTip.SetTip(automatic, L10n.T("Sends rounded coordinates to Open-Meteo once."));
            automatic.Click += async (_, _) =>
            {
                _settings.WeatherAutoLocation = true;
                _settings.WeatherPlace = null;
                _settings.WeatherLatitude = _settings.WeatherLongitude = null;
                _weather = null;
                _weatherAt = null;
                _settings.Save();
                _locationAttempted = false;
                _choosingPlace = false;
                RefreshMediaUi();
                await LocateWeatherAsync();
            };
            menu.Items.Add(automatic);
        }
        menu.Items.Add(new MenuItem { Header = L10n.T("From Open-Meteo, every 30 minutes"), IsEnabled = false });
    }
}

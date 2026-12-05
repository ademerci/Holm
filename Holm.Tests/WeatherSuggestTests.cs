using WinNotch;
using Xunit;

namespace WinNotch.Tests;

public sealed class WeatherSuggestTests
{
    [Fact]
    public void ParsePlaces_ReturnsDistinctSuggestionsInOrder()
    {
        const string json = """
        {
          "results": [
            { "name": "Bern", "admin1": "Bern", "country": "Switzerland", "latitude": 46.948, "longitude": 7.447 },
            { "name": "Bern", "admin1": "Bern", "country": "Switzerland", "latitude": 46.949, "longitude": 7.448 },
            { "name": "Bern", "admin1": "Kansas", "country": "United States", "latitude": 39.962, "longitude": -95.972 },
            { "name": "Bernau", "admin1": "Brandenburg", "country": "Germany", "latitude": 52.679, "longitude": 13.587 }
          ]
        }
        """;

        var places = Weather.ParsePlaces(json);
        Assert.Equal(3, places.Count);
        Assert.Equal("Bern, Switzerland", places[0].Label);
        Assert.Equal("Bern, Kansas, United States", places[1].Label);
        Assert.Equal("Bernau, Brandenburg, Germany", places[2].Label);
    }

    [Fact]
    public void GeocodeUrl_SupportsCustomCountAndClamps()
    {
        Assert.Contains("count=1&", Weather.GeocodeUrl("Zurich"));
        Assert.Contains("count=5&", Weather.GeocodeUrl("Zurich", 5));
        Assert.Contains("count=10&", Weather.GeocodeUrl("Zurich", 99));
        Assert.Contains("count=1&", Weather.GeocodeUrl("Zurich", 0));
    }
}

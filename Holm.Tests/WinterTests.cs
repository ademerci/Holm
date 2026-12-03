using System;
using System.Text.Json;
using Xunit;

namespace WinNotch.Tests;

public class WinterTests
{
    static readonly DateTime December = new(2026, 12, 12);

    [Fact]
    public void SettingsWithoutWinterFieldsUseTheDefaults()
    {
        var settings = JsonSerializer.Deserialize<AppSettings>("{}")!;
        Assert.Equal("classic", Designs.Current(settings).Id);
        Assert.Equal(Winter.Defaults, settings.WinterFeatures);
        Assert.True(settings.WinterSidebarHat);
        Assert.Null(settings.WinterSleighSeen);
    }

    [Fact]
    public void TheDesignAndItsIndividualChoicesRoundTrip()
    {
        var settings = new AppSettings
        {
            Design = Winter.DesignId,
            WinterFeatures = WinterFeature.Sleigh | WinterFeature.TimerCandle,
            WinterSidebarHat = false,
            WinterSleighSeen = new DateOnly(2026, 12, 24),
        };
        var restored = JsonSerializer.Deserialize<AppSettings>(JsonSerializer.Serialize(settings))!;
        Assert.Equal(Winter.DesignId, Designs.Current(restored).Id);
        Assert.Equal(settings.WinterFeatures, Winter.Active(restored.WinterFeatures, December));
        Assert.False(restored.WinterSidebarHat);
        Assert.Equal(settings.WinterSleighSeen, restored.WinterSleighSeen);
    }

    [Fact]
    public void PreviousTestBuildSettingsKeepWinterToggles()
    {
        var settings = JsonSerializer.Deserialize<AppSettings>("""{"WinterMode":1,"WinterFeatures":50}""")!;
        Assert.Equal(WinterFeature.SnowTrim | WinterFeature.VerityHat, Winter.Active(settings.WinterFeatures, December));
        Assert.True(settings.WinterSidebarHat);
    }

    [Fact]
    public void DecemberHonorsTheIndividualSwitches()
    {
        Assert.Equal(WinterFeature.None, Winter.Active(WinterFeature.None, December));
        Assert.Equal(WinterFeature.SnowTrim, Winter.Active(WinterFeature.SnowTrim, December));
        Assert.Equal(Winter.Defaults, Winter.Active(Winter.Defaults, December));
    }

    [Fact]
    public void NewYearEffectsEndAfterTheFirstMinute()
    {
        var midnight = new DateTime(2027, 1, 1);
        Assert.Equal(WinterFeature.NewYearCountdown | WinterFeature.MidnightSparkle,
            Winter.Active(Winter.Defaults, midnight));
        Assert.Equal(WinterFeature.None, Winter.Active(Winter.Defaults, midnight.AddMinutes(1)));
        Assert.Equal(WinterFeature.None, Winter.Active(Winter.Defaults, new DateTime(2026, 11, 30, 23, 59, 59)));
    }

    [Fact]
    public void WeatherMatchingUsesTheExistingConditionsAndHasAnOfflineFallback()
    {
        Assert.Equal(44, Winter.Flakes(useWeather: true, null));
        Assert.Equal(44, Winter.Flakes(useWeather: true, WeatherKind.Snow));
        Assert.Equal(19, Winter.Flakes(useWeather: true, WeatherKind.Cloudy));
        Assert.Equal(11, Winter.Flakes(useWeather: true, WeatherKind.Clear));
        Assert.Equal(44, Winter.Flakes(useWeather: false, WeatherKind.Clear));
    }
}

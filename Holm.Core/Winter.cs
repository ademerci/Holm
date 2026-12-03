using System;

namespace WinNotch;

[Flags]
internal enum WinterFeature
{
    None = 0,
    Snowfall = 1 << 0,
    SnowTrim = 1 << 1,
    LocalWeather = 1 << 2,
    Lights = 1 << 3,
    // Bit 4 belonged to the winter palette in the first test build.
    VerityHat = 1 << 5, // Reuses Verity's winter outfit switch from earlier test builds.
    PawPrints = 1 << 6,
    Snowball = 1 << 7,
    Village = 1 << 8,
    NewYearCountdown = 1 << 9,
    MidnightSparkle = 1 << 10,
    Sleigh = 1 << 11,
    MediaColors = 1 << 12,
    FrostedProgress = 1 << 13,
    BeamRibbon = 1 << 14,
    TimerCandle = 1 << 15,
}

internal static class Winter
{
    public const string DesignId = "festive";

    public const WinterFeature Defaults = WinterFeature.Snowfall | WinterFeature.SnowTrim | WinterFeature.LocalWeather
        | WinterFeature.Lights | WinterFeature.VerityHat | WinterFeature.PawPrints | WinterFeature.Snowball
        | WinterFeature.Village | WinterFeature.NewYearCountdown | WinterFeature.MidnightSparkle | WinterFeature.Sleigh
        | WinterFeature.MediaColors | WinterFeature.FrostedProgress | WinterFeature.BeamRibbon | WinterFeature.TimerCandle;

    public static WinterFeature Active(WinterFeature features, DateTime now)
    {
        features &= Defaults;
        if (now.Month == 12) return features;
        if (now.Month == 1 && now.Day == 1 && now.TimeOfDay < TimeSpan.FromMinutes(1))
            return features & (WinterFeature.NewYearCountdown | WinterFeature.MidnightSparkle);
        return WinterFeature.None;
    }

    public const int MaxFlakes = 44;

    /// <summary>Clear weather still gives a light flurry. Missing weather keeps the normal snowfall.</summary>
    public static int Flakes(bool useWeather, WeatherKind? kind) => (useWeather ? kind : null) switch
    {
        WeatherKind.Snow or null => MaxFlakes,
        WeatherKind.Cloudy or WeatherKind.Fog => 19,
        _ => 11,
    };
}

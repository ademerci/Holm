use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

use crate::system::weather::WeatherKind;

/// Bitmask flags controlling seasonal winter visuals and New Year effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WinterFeature(pub u32);

impl WinterFeature {
    pub const NONE: Self = Self(0);
    pub const SNOWFALL: Self = Self(1 << 0);
    pub const SNOW_TRIM: Self = Self(1 << 1);
    pub const LOCAL_WEATHER: Self = Self(1 << 2);
    pub const LIGHTS: Self = Self(1 << 3);
    // Bit 4 belonged to the winter palette in the first test build.
    pub const VERITY_HAT: Self = Self(1 << 5);
    pub const PAW_PRINTS: Self = Self(1 << 6);
    pub const SNOWBALL: Self = Self(1 << 7);
    pub const VILLAGE: Self = Self(1 << 8);
    pub const NEW_YEAR_COUNTDOWN: Self = Self(1 << 9);
    pub const MIDNIGHT_SPARKLE: Self = Self(1 << 10);
    pub const SLEIGH: Self = Self(1 << 11);
    pub const MEDIA_COLORS: Self = Self(1 << 12);
    pub const FROSTED_PROGRESS: Self = Self(1 << 13);
    pub const BEAM_RIBBON: Self = Self(1 << 14);
    pub const TIMER_CANDLE: Self = Self(1 << 15);

    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & Winter::DEFAULTS.0)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for WinterFeature {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for WinterFeature {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for WinterFeature {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for WinterFeature {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

/// Seasonal winter feature gating, defaults, and snowfall flake counts.
pub struct Winter;

impl Winter {
    pub const DESIGN_ID: &'static str = "festive";

    pub const DEFAULTS: WinterFeature = WinterFeature(
        WinterFeature::SNOWFALL.0
            | WinterFeature::SNOW_TRIM.0
            | WinterFeature::LOCAL_WEATHER.0
            | WinterFeature::LIGHTS.0
            | WinterFeature::VERITY_HAT.0
            | WinterFeature::PAW_PRINTS.0
            | WinterFeature::SNOWBALL.0
            | WinterFeature::VILLAGE.0
            | WinterFeature::NEW_YEAR_COUNTDOWN.0
            | WinterFeature::MIDNIGHT_SPARKLE.0
            | WinterFeature::SLEIGH.0
            | WinterFeature::MEDIA_COLORS.0
            | WinterFeature::FROSTED_PROGRESS.0
            | WinterFeature::BEAM_RIBBON.0
            | WinterFeature::TIMER_CANDLE.0,
    );

    pub const MAX_FLAKES: usize = 44;

    /// Returns which winter features are active at local time `now`.
    pub fn active(features: WinterFeature, now: DateTime) -> WinterFeature {
        let masked = features & Self::DEFAULTS;
        if now.month() == 12 {
            return masked;
        }
        if now.month() == 1 && now.day() == 1 && now.hour() == 0 && now.minute() == 0 {
            return masked & (WinterFeature::NEW_YEAR_COUNTDOWN | WinterFeature::MIDNIGHT_SPARKLE);
        }
        WinterFeature::NONE
    }

    /// Clear weather still gives a light flurry. Missing weather keeps the normal snowfall.
    pub fn flakes(use_weather: bool, kind: Option<WeatherKind>) -> usize {
        let resolved = if use_weather { kind } else { None };
        match resolved {
            Some(WeatherKind::Snow) | None => Self::MAX_FLAKES,
            Some(WeatherKind::Cloudy | WeatherKind::Fog) => 19,
            Some(_) => 11,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::Designs;

    fn december() -> DateTime {
        jiff::civil::date(2026, 12, 12).at(0, 0, 0, 0)
    }

    #[test]
    fn defaults_value_matches_csharp_bitmask() {
        assert_eq!(Winter::DEFAULTS.bits(), 0xFFEF);
        assert_eq!(Winter::DESIGN_ID, "festive");
        assert_eq!(Designs::find(Some(Winter::DESIGN_ID), &[]).id, "festive");
    }

    #[test]
    fn winter_features_round_trip_and_previous_test_build_bitmask() {
        let chosen = WinterFeature::SLEIGH | WinterFeature::TIMER_CANDLE;
        let json = serde_json::to_string(&chosen).unwrap();
        let restored: WinterFeature = serde_json::from_str(&json).unwrap();
        assert_eq!(Winter::active(restored, december()), chosen);

        // Previous test build value 50 = bit 1 (SnowTrim=2) | bit 4 (old palette=16) | bit 5 (VerityHat=32)
        let legacy: WinterFeature = serde_json::from_str("50").unwrap();
        assert_eq!(
            Winter::active(legacy, december()),
            WinterFeature::SNOW_TRIM | WinterFeature::VERITY_HAT
        );
    }

    #[test]
    fn december_honors_the_individual_switches() {
        let dec = december();
        assert_eq!(Winter::active(WinterFeature::NONE, dec), WinterFeature::NONE);
        assert_eq!(
            Winter::active(WinterFeature::SNOW_TRIM, dec),
            WinterFeature::SNOW_TRIM
        );
        assert_eq!(Winter::active(Winter::DEFAULTS, dec), Winter::DEFAULTS);
    }

    #[test]
    fn new_year_effects_end_after_the_first_minute() {
        let midnight = jiff::civil::date(2027, 1, 1).at(0, 0, 0, 0);
        assert_eq!(
            Winter::active(Winter::DEFAULTS, midnight),
            WinterFeature::NEW_YEAR_COUNTDOWN | WinterFeature::MIDNIGHT_SPARKLE
        );
        let at_00_00_59 = jiff::civil::date(2027, 1, 1).at(0, 0, 59, 999_999_999);
        assert_eq!(
            Winter::active(Winter::DEFAULTS, at_00_00_59),
            WinterFeature::NEW_YEAR_COUNTDOWN | WinterFeature::MIDNIGHT_SPARKLE
        );
        let after_one_min = jiff::civil::date(2027, 1, 1).at(0, 1, 0, 0);
        assert_eq!(
            Winter::active(Winter::DEFAULTS, after_one_min),
            WinterFeature::NONE
        );
        let nov_end = jiff::civil::date(2026, 11, 30).at(23, 59, 59, 0);
        assert_eq!(Winter::active(Winter::DEFAULTS, nov_end), WinterFeature::NONE);
    }

    #[test]
    fn weather_matching_uses_existing_conditions_and_offline_fallback() {
        assert_eq!(Winter::flakes(true, None), 44);
        assert_eq!(Winter::flakes(true, Some(WeatherKind::Snow)), 44);
        assert_eq!(Winter::flakes(true, Some(WeatherKind::Cloudy)), 19);
        assert_eq!(Winter::flakes(true, Some(WeatherKind::Fog)), 19);
        assert_eq!(Winter::flakes(true, Some(WeatherKind::Clear)), 11);
        assert_eq!(Winter::flakes(false, Some(WeatherKind::Clear)), 44);
    }
}

//! Seasonal Winter & New Year state controller (`Holm.App/NotchWindow.Winter.cs`).
//!
//! `Snowfall`, `SantaHat`, and `VerityWinter` controls live in `crates/holm-ui` (`@ui-l10n-render`);
//! this module maintains all `WinterFeature` bitmask state, `SleighSeen`, countdown text, icy
//! media/progress color math, and switch metadata, with `// WIRE_WINTER` markers for post-merge
//! visual widget mounting.

use holm_core::settings::AppSettings;
use holm_core::system::weather::WeatherKind;
use holm_core::winter::{Winter, WinterFeature};
use holm_ui::display_list::Color32;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use crate::state::NotchState;

/// Color constants matching `Holm.App/WinterArt.cs` for `MediaColors` & `BeamRibbon`.
pub const WINTER_ICE_COLOR: Color32 = Color32(0xFF9E_D8FF);
pub const WINTER_RIBBON_COLOR: Color32 = Color32(0xFFE0_3B3B);

/// Blends an album art accent toward cool winter ice (`WinterArt.IcyAccent`).
#[inline]
pub fn icy_accent_color(accent: Color32) -> Color32 {
    let r = (((accent.r() as u16) * 65 + (WINTER_ICE_COLOR.r() as u16) * 35) / 100) as u8;
    let g = (((accent.g() as u16) * 65 + (WINTER_ICE_COLOR.g() as u16) * 35) / 100) as u8;
    let b = (((accent.b() as u16) * 65 + (WINTER_ICE_COLOR.b() as u16) * 35) / 100) as u8;
    Color32::from_rgba(r, g, b, accent.a())
}

/// Snapshot passed to Settings shell / Notch snowfall (`WinterScene` parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WinterSceneState {
    pub flakes: usize,
    pub animate: bool,
    pub snow_trim: bool,
    pub lights: bool,
    pub sleigh: bool,
    pub sparkle: bool,
}

impl WinterSceneState {
    pub fn visible(self) -> bool {
        self.flakes > 0 || self.snow_trim || self.lights || self.sleigh || self.sparkle
    }
}

/// Metadata entry for the 15 `WinterFeature` switches inside `Settings › Winter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinterSwitchSpec {
    pub title: &'static str,
    pub glyph: char,
    pub help: &'static str,
    pub feature: WinterFeature,
}

pub const WINTER_FEATURE_SWITCHES_BEFORE_HAT: &[WinterSwitchSpec] = &[
    WinterSwitchSpec {
        title: "Falling snow",
        glyph: '\u{E708}',
        help: "Snow drifts inside Settings and the expanded notch, including during playback.",
        feature: WinterFeature::SNOWFALL,
    },
    WinterSwitchSpec {
        title: "Snow along the bottom",
        glyph: '\u{E708}',
        help: "A thin layer of snow along the bottom of Settings and the open notch.",
        feature: WinterFeature::SNOW_TRIM,
    },
    WinterSwitchSpec {
        title: "Match local weather",
        glyph: '\u{E706}',
        help: "Adjust falling snow to the weather Holm already shows.",
        feature: WinterFeature::LOCAL_WEATHER,
    },
    WinterSwitchSpec {
        title: "Warm string lights",
        glyph: '\u{E734}',
        help: "Steady amber lights along the top edges of Settings and the open notch.",
        feature: WinterFeature::LIGHTS,
    },
];

pub const WINTER_FEATURE_SWITCHES_AFTER_HAT: &[WinterSwitchSpec] = &[
    WinterSwitchSpec {
        title: "Verity's Santa hat",
        glyph: '\u{E734}',
        help: "Put a Santa hat on Verity when Verity is enabled.",
        feature: WinterFeature::VERITY_HAT,
    },
    WinterSwitchSpec {
        title: "Verity's paw prints",
        glyph: '\u{E76E}',
        help: "Verity leaves little tracks when animations are enabled.",
        feature: WinterFeature::PAW_PRINTS,
    },
    WinterSwitchSpec {
        title: "Verity's snowball",
        glyph: '\u{E76E}',
        help: "Pet Verity to toss a tiny snowball when animations are enabled.",
        feature: WinterFeature::SNOWBALL,
    },
    WinterSwitchSpec {
        title: "Winter village",
        glyph: '\u{E734}',
        help: "Light up a row of tiny houses below the clock.",
        feature: WinterFeature::VILLAGE,
    },
    WinterSwitchSpec {
        title: "New Year's countdown",
        glyph: '\u{E916}',
        help: "Count down to local midnight on December 31.",
        feature: WinterFeature::NEW_YEAR_COUNTDOWN,
    },
    WinterSwitchSpec {
        title: "Midnight sparkle",
        glyph: '\u{E734}',
        help: "Show a short sparkle at the start of January 1.",
        feature: WinterFeature::MIDNIGHT_SPARKLE,
    },
    WinterSwitchSpec {
        title: "Christmas Eve sleigh",
        glyph: '\u{E734}',
        help: "A sleigh crosses the first time you open the notch on December 24.",
        feature: WinterFeature::SLEIGH,
    },
    WinterSwitchSpec {
        title: "Winter music colors",
        glyph: '\u{E790}',
        help: "Blend the album art's accent with an icy tint.",
        feature: WinterFeature::MEDIA_COLORS,
    },
    WinterSwitchSpec {
        title: "Frosted progress bar",
        glyph: '\u{E8D6}',
        help: "Add a rim of frost to the expanded player's seek bar.",
        feature: WinterFeature::FROSTED_PROGRESS,
    },
    WinterSwitchSpec {
        title: "Beam transfer ribbon",
        glyph: '\u{E724}',
        help: "Turn the Beam transfer progress bar into a festive ribbon.",
        feature: WinterFeature::BEAM_RIBBON,
    },
    WinterSwitchSpec {
        title: "Timer candle",
        glyph: '\u{E916}',
        help: "Show a small candle on Holm timers and Focumon focus sessions.",
        feature: WinterFeature::TIMER_CANDLE,
    },
];

/// Tracks seasonal winter runtime state (`_shownWinter`, sleigh timer, New Year countdown).
#[derive(Debug, Default)]
pub struct WinterController {
    pub self_test_winter_now: Option<DateTime>,
    pub shown: WinterFeature,
    pub sleigh_until: Option<DateTime>,
    pub beam_transfer_progress: bool,
    pub shared_scene: WinterSceneState,
    pub notch_scene: WinterSceneState,
    pub village_visible: bool,
    pub countdown_visible: bool,
    pub countdown_text: String,
    pub media_colors_changed: bool,
    pub timer_candle_changed: bool,
    pub beam_ribbon_changed: bool,
}

impl WinterController {
    pub fn now(&self) -> DateTime {
        if let Some(dt) = self.self_test_winter_now {
            return dt;
        }
        jiff::Timestamp::now().to_zoned(TimeZone::system()).datetime()
    }

    pub fn effects_allowed(&self, selftest_mode: bool) -> bool {
        !selftest_mode || self.self_test_winter_now.is_some()
    }

    pub fn features_at(
        &self,
        settings: &AppSettings,
        selftest_mode: bool,
        now: DateTime,
    ) -> WinterFeature {
        if self.effects_allowed(selftest_mode) {
            Winter::active(WinterFeature::from_bits_truncate(settings.winter_features), now)
        } else {
            WinterFeature::NONE
        }
    }

    pub fn show_winter_hat(&self, settings: &AppSettings, selftest_mode: bool) -> bool {
        self.show_winter_hat_at(settings, selftest_mode, self.now())
    }

    pub fn show_winter_hat_at(
        &self,
        settings: &AppSettings,
        selftest_mode: bool,
        now: DateTime,
    ) -> bool {
        self.effects_allowed(selftest_mode) && now.month() == 12 && settings.winter_sidebar_hat
    }

    /// Refreshes all winter effect flags & returns `true` if clock height changed.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh(
        &mut self,
        settings: &mut AppSettings,
        selftest_mode: bool,
        now: DateTime,
        state: NotchState,
        opened: bool,
        hidden_for_fullscreen: bool,
        weather_kind: Option<WeatherKind>,
    ) -> bool {
        let active = self.features_at(settings, selftest_mode, now);
        let changed = WinterFeature(active.bits() ^ self.shown.bits());
        self.shown = active;

        self.media_colors_changed = changed.contains(WinterFeature::MEDIA_COLORS)
            || changed.contains(WinterFeature::FROSTED_PROGRESS);
        self.timer_candle_changed = changed.contains(WinterFeature::TIMER_CANDLE);
        self.beam_ribbon_changed = changed.contains(WinterFeature::BEAM_RIBBON);

        let visible = opened && !hidden_for_fullscreen;
        let expanded = visible && state == NotchState::Expanded;

        let village = active.contains(WinterFeature::VILLAGE);
        let new_years_eve = now.month() == 12 && now.day() == 31;
        let new_years_day = now.month() == 1 && now.day() == 1;
        let countdown = active.contains(WinterFeature::NEW_YEAR_COUNTDOWN)
            && (new_years_eve || new_years_day);
        let clock_resized =
            self.village_visible != village || self.countdown_visible != countdown;
        self.village_visible = village;
        self.countdown_visible = countdown;
        if countdown {
            self.countdown_text = if new_years_eve {
                format!("New Year in {}", winter_time_remaining(now))
            } else {
                "Happy New Year!".to_string()
            };
        }

        let sleigh_day =
            now.month() == 12 && now.day() == 24 && active.contains(WinterFeature::SLEIGH);
        if !expanded || !sleigh_day {
            self.sleigh_until = None;
        }
        let today_iso = format_iso_date(now.date());
        if expanded && sleigh_day && settings.winter_sleigh_seen.as_deref() != Some(&today_iso) {
            settings.winter_sleigh_seen = Some(today_iso);
            settings.save();
            if let Ok(until) = now.checked_add(jiff::Span::new().seconds(6)) {
                self.sleigh_until = Some(until);
            }
        }

        let flakes = if active.contains(WinterFeature::SNOWFALL) {
            Winter::flakes(
                active.contains(WinterFeature::LOCAL_WEATHER),
                if settings.weather { weather_kind } else { None },
            )
        } else {
            0
        };
        let shared = WinterSceneState {
            flakes,
            animate: settings.animations,
            snow_trim: active.contains(WinterFeature::SNOW_TRIM),
            lights: active.contains(WinterFeature::LIGHTS),
            sleigh: false,
            sparkle: false,
        };
        self.shared_scene = shared;
        self.notch_scene = if expanded {
            WinterSceneState {
                sleigh: self.sleigh_until.is_some_and(|u| now < u),
                sparkle: new_years_day
                    && now.second() < 10
                    && active.contains(WinterFeature::MIDNIGHT_SPARKLE),
                ..shared
            }
        } else {
            WinterSceneState::default()
        };

        // `NotchWindow` forwards `notch_scene` to `NotchShape::snowfall` after this refresh.
        clock_resized
    }

    pub fn media_uses_ice(&self) -> bool {
        self.shown.contains(WinterFeature::MEDIA_COLORS)
    }

    pub fn progress_frosted(&self) -> bool {
        self.shown.contains(WinterFeature::FROSTED_PROGRESS)
    }

    pub fn timer_candle(&self) -> bool {
        self.shown.contains(WinterFeature::TIMER_CANDLE)
    }

    pub fn verity_hat(&self) -> bool {
        self.shown.contains(WinterFeature::VERITY_HAT)
    }

    pub fn verity_paw_prints(&self) -> bool {
        self.shown.contains(WinterFeature::PAW_PRINTS)
    }

    pub fn verity_snowball(&self) -> bool {
        self.shown.contains(WinterFeature::SNOWBALL)
    }

    pub fn task_progress_color(&self, default_blue: Color32) -> Color32 {
        if self.beam_transfer_progress && self.shown.contains(WinterFeature::BEAM_RIBBON) {
            WINTER_RIBBON_COLOR
        } else {
            default_blue
        }
    }
}

fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

pub fn winter_time_remaining(now: DateTime) -> String {
    let secs_today = (now.hour() as i64) * 3600 + (now.minute() as i64) * 60 + (now.second() as i64);
    let left_secs = (86_400 - secs_today).max(0);
    let h = left_secs / 3600;
    let m = (left_secs % 3600) / 60;
    let s = left_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winter_controller_gates_december_new_year_and_sleigh_once_per_day() {
        let mut settings = AppSettings::default();
        let mut ctrl = WinterController::default();

        // July: inactive
        let jul = jiff::civil::date(2026, 7, 15).at(12, 0, 0, 0);
        assert_eq!(ctrl.features_at(&settings, false, jul), WinterFeature::NONE);
        assert!(!ctrl.show_winter_hat_at(&settings, false, jul));
        // December: hat enabled by default
        let dec11 = jiff::civil::date(2026, 12, 11).at(12, 0, 0, 0);
        assert!(ctrl.show_winter_hat_at(&settings, false, dec11));

        // Selftest without self_test_winter_now suppresses winter effects
        let dec24 = jiff::civil::date(2026, 12, 24).at(18, 0, 0, 0);
        assert_eq!(ctrl.features_at(&settings, true, dec24), WinterFeature::NONE);

        // Dec 24 expanded: triggers sleigh once and stores date
        ctrl.self_test_winter_now = Some(dec24);
        let resized = ctrl.refresh(&mut settings, true, dec24, NotchState::Expanded, true, false, None);
        assert!(resized);
        assert!(ctrl.notch_scene.sleigh);
        assert_eq!(settings.winter_sleigh_seen.as_deref(), Some("2026-12-24"));

        // Dec 31: New Year's countdown
        let nye = jiff::civil::date(2026, 12, 31).at(23, 58, 45, 0);
        ctrl.refresh(&mut settings, false, nye, NotchState::Expanded, true, false, None);
        assert!(ctrl.countdown_visible);
        assert_eq!(ctrl.countdown_text, "New Year in 00:01:15");
    }
}

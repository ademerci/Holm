use std::collections::HashSet;

use jiff::civil::{DateTime, Weekday};

use crate::settings::AppSettings;

/// Display placement math for the collapsed/expanded notch window.
pub struct NotchPlacement;

impl NotchPlacement {
    pub const WIDTH_PADDING: f64 = 2.0;

    pub fn fit_scale(scale: f64, shape_width: f64, available_width: f64) -> f64 {
        scale.min((available_width - Self::WIDTH_PADDING).max(1.0) / shape_width)
    }

    pub fn left(left: i32, right: i32, width: i32, position: Option<f64>) -> i32 {
        let fraction = match position {
            Some(v) if v.is_finite() => v.clamp(0.0, 1.0),
            _ => 0.5,
        };
        let x = (left as f64 + (right - left) as f64 * fraction - width as f64 / 2.0)
            .round_ties_even() as i32;
        x.clamp(left, left.max(right - width))
    }

    pub fn fraction(left: i32, right: i32, width: i32, x: i32) -> f64 {
        ((x as f64 + width as f64 / 2.0 - left as f64) / (right - left).max(1) as f64)
            .clamp(0.0, 1.0)
    }
}

/// The open notch's start page arrangement: sections top-to-bottom, hidden sections,
/// swapped two-column sections, and tool order/visibility in the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeLayout {
    pub sections: Vec<String>,
    pub hidden: Vec<String>,
    pub swapped: Vec<String>,
    pub tool_order: Vec<String>,
    pub hidden_tools: Vec<String>,
}

impl HomeLayout {
    // Section IDs
    pub const TOOLS: &'static str = "tools";
    pub const MAIN: &'static str = "main";
    pub const TODAY: &'static str = "today";
    pub const LIVE: &'static str = "live";
    pub const SHELF: &'static str = "shelf";
    pub const STATUS: &'static str = "status";

    // Tool IDs
    pub const NOTES: &'static str = "notes";
    pub const REMINDERS: &'static str = "reminders";
    pub const CALCULATOR: &'static str = "calculator";
    pub const SEARCH: &'static str = "search";
    pub const CHATS: &'static str = "chats";
    pub const TOTP: &'static str = "totp";
    pub const CLIPBOARD: &'static str = "clipboard";
    pub const MIXER: &'static str = "mixer";
    pub const AI: &'static str = "ai";
    pub const COLOR_PICKER: &'static str = "color";
    pub const BEAM: &'static str = "beam";
    pub const SETTINGS: &'static str = "settings";

    pub const USUAL_SECTIONS: &'static [&'static str] = &[
        Self::TOOLS,
        Self::MAIN,
        Self::TODAY,
        Self::LIVE,
        Self::SHELF,
        Self::STATUS,
    ];

    pub const USUAL_TOOLS: &'static [&'static str] = &[
        Self::NOTES,
        Self::REMINDERS,
        Self::CALCULATOR,
        Self::SEARCH,
        Self::CHATS,
        Self::TOTP,
        Self::CLIPBOARD,
        Self::MIXER,
        Self::AI,
        Self::COLOR_PICKER,
        Self::BEAM,
        Self::SETTINGS,
    ];

    pub const CAN_HIDE: &'static [&'static str] = &[Self::TOOLS, Self::TODAY, Self::STATUS];
    pub const CAN_SWAP: &'static [&'static str] = &[Self::MAIN, Self::TODAY, Self::STATUS];

    pub fn usual() -> Self {
        Self {
            sections: Self::USUAL_SECTIONS.iter().map(|s| (*s).to_string()).collect(),
            hidden: Vec::new(),
            swapped: Vec::new(),
            tool_order: Self::USUAL_TOOLS.iter().map(|s| (*s).to_string()).collect(),
            hidden_tools: Vec::new(),
        }
    }

    pub fn is_hidden(&self, section: &str) -> bool {
        self.hidden.iter().any(|s| s == section)
    }

    pub fn is_swapped(&self, section: &str) -> bool {
        self.swapped.iter().any(|s| s == section)
    }

    pub fn is_tool_hidden(&self, tool: &str) -> bool {
        self.hidden_tools.iter().any(|t| t == tool)
    }

    pub fn is_usual(&self) -> bool {
        self.sections.iter().map(String::as_str).eq(Self::USUAL_SECTIONS.iter().copied())
            && self.hidden.is_empty()
            && self.swapped.is_empty()
            && self.tool_order.iter().map(String::as_str).eq(Self::USUAL_TOOLS.iter().copied())
            && self.hidden_tools.is_empty()
    }

    pub fn read(settings: &AppSettings) -> Self {
        Self::from_parts(
            &settings.home_sections,
            &settings.home_hidden,
            &settings.home_swapped,
            &settings.home_tools,
            &settings.home_hidden_tools,
        )
    }

    pub fn from_parts(
        home_sections: &[String],
        home_hidden: &[String],
        home_swapped: &[String],
        home_tools: &[String],
        home_hidden_tools: &[String],
    ) -> Self {
        Self {
            sections: Self::arrange(home_sections, Self::USUAL_SECTIONS),
            hidden: Self::only(home_hidden, Self::CAN_HIDE),
            swapped: Self::only(home_swapped, Self::CAN_SWAP),
            tool_order: Self::arrange(home_tools, Self::USUAL_TOOLS),
            hidden_tools: Self::only(home_hidden_tools, Self::USUAL_TOOLS),
        }
    }

    pub fn write(&self, settings: &mut AppSettings) {
        settings.home_sections = if self
            .sections
            .iter()
            .map(String::as_str)
            .eq(Self::USUAL_SECTIONS.iter().copied())
        {
            Vec::new()
        } else {
            self.sections.clone()
        };
        settings.home_hidden = self.hidden.clone();
        settings.home_swapped = self.swapped.clone();
        settings.home_tools = if self
            .tool_order
            .iter()
            .map(String::as_str)
            .eq(Self::USUAL_TOOLS.iter().copied())
        {
            Vec::new()
        } else {
            self.tool_order.clone()
        };
        settings.home_hidden_tools = self.hidden_tools.clone();
    }

    pub fn move_section(&self, section: &str, index: isize) -> Self {
        Self {
            sections: Self::move_to(&self.sections, section, index),
            hidden: self.hidden.clone(),
            swapped: self.swapped.clone(),
            tool_order: self.tool_order.clone(),
            hidden_tools: self.hidden_tools.clone(),
        }
    }

    pub fn move_tool(&self, tool: &str, index: isize) -> Self {
        Self {
            sections: self.sections.clone(),
            hidden: self.hidden.clone(),
            swapped: self.swapped.clone(),
            tool_order: Self::move_to(&self.tool_order, tool, index),
            hidden_tools: self.hidden_tools.clone(),
        }
    }

    pub fn hide_tool(&self, tool: &str, hide: bool) -> Self {
        Self {
            sections: self.sections.clone(),
            hidden: self.hidden.clone(),
            swapped: self.swapped.clone(),
            tool_order: self.tool_order.clone(),
            hidden_tools: Self::set(&self.hidden_tools, tool, hide, Self::USUAL_TOOLS),
        }
    }

    pub fn hide(&self, section: &str, hide: bool) -> Self {
        Self {
            sections: self.sections.clone(),
            hidden: Self::set(&self.hidden, section, hide, Self::CAN_HIDE),
            swapped: self.swapped.clone(),
            tool_order: self.tool_order.clone(),
            hidden_tools: self.hidden_tools.clone(),
        }
    }

    pub fn swap(&self, section: &str, swap: bool) -> Self {
        Self {
            sections: self.sections.clone(),
            hidden: self.hidden.clone(),
            swapped: Self::set(&self.swapped, section, swap, Self::CAN_SWAP),
            tool_order: self.tool_order.clone(),
            hidden_tools: self.hidden_tools.clone(),
        }
    }

    /// Normalizes a saved order: keeps known unique entries in their saved order, and inserts
    /// missing entries right after the entry preceding them in `usual` (or at 0).
    pub fn arrange(saved: &[String], usual: &[&str]) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        for name in saved {
            if usual.contains(&name.as_str()) && !order.iter().any(|x| x == name) {
                order.push(name.clone());
            }
        }
        for (i, &u) in usual.iter().enumerate() {
            if !order.iter().any(|x| x == u) {
                let insert_at = if i == 0 {
                    0
                } else {
                    order
                        .iter()
                        .position(|x| x == usual[i - 1])
                        .map(|idx| idx + 1)
                        .unwrap_or(0)
                };
                order.insert(insert_at, u.to_string());
            }
        }
        order
    }

    pub fn only(saved: &[String], allowed: &[&str]) -> Vec<String> {
        let set: HashSet<&str> = saved.iter().map(String::as_str).collect();
        allowed
            .iter()
            .filter(|&&a| set.contains(a))
            .map(|&a| a.to_string())
            .collect()
    }

    fn set(names: &[String], name: &str, on: bool, allowed: &[&str]) -> Vec<String> {
        let mut updated: Vec<String> = names
            .iter()
            .filter(|n| n.as_str() != name)
            .cloned()
            .collect();
        if on {
            updated.push(name.to_string());
        }
        Self::only(&updated, allowed)
    }

    pub fn move_to(order: &[String], name: &str, index: isize) -> Vec<String> {
        if !order.iter().any(|n| n == name) {
            return order.to_vec();
        }
        let mut moved: Vec<String> = order
            .iter()
            .filter(|n| n.as_str() != name)
            .cloned()
            .collect();
        let idx = index.clamp(0, moved.len() as isize) as usize;
        moved.insert(idx, name.to_string());
        moved
    }
}

/// Weather classification shared by `Weather` and `Sky`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkyColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl SkyColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkyLook {
    pub left: SkyColor,
    pub right: SkyColor,
    pub stars: bool,
    pub name: &'static str,
}

/// Sky glow palette and greeting logic for the open notch.
pub struct Sky;

impl Sky {
    pub fn sky_for(hour: u32, weather: Option<WeatherKind>, is_day: Option<bool>) -> SkyLook {
        let day = is_day.unwrap_or((7..19).contains(&hour));
        let phase = if !day {
            "night"
        } else if hour < 9 {
            "dawn"
        } else if hour >= 17 {
            "dusk"
        } else {
            "day"
        };

        match weather {
            Some(WeatherKind::Rain | WeatherKind::Drizzle | WeatherKind::Thunder) => {
                if day {
                    return SkyLook {
                        left: SkyColor::new(0x3E, 0x6E, 0xB8),
                        right: SkyColor::new(0x5A, 0x7F, 0xA8),
                        stars: false,
                        name: "rain",
                    };
                }
                return SkyLook {
                    left: SkyColor::new(0x26, 0x3A, 0x78),
                    right: SkyColor::new(0x3A, 0x4E, 0x80),
                    stars: false,
                    name: "rain at night",
                };
            }
            Some(WeatherKind::Snow) => {
                return SkyLook {
                    left: SkyColor::new(0x8F, 0xBC, 0xF5),
                    right: SkyColor::new(0xC9, 0xDD, 0xF7),
                    stars: !day,
                    name: if day { "snow" } else { "snow at night" },
                };
            }
            Some(WeatherKind::Fog) => {
                return SkyLook {
                    left: SkyColor::new(0x70, 0x7C, 0x8C),
                    right: SkyColor::new(0x8A, 0x92, 0x9C),
                    stars: false,
                    name: "fog",
                };
            }
            _ => {}
        }

        let clouds = matches!(weather, Some(WeatherKind::Cloudy));
        match phase {
            "dawn" => SkyLook {
                left: SkyColor::new(0xFF, 0x8A, 0x5C),
                right: SkyColor::new(0xE8, 0x5C, 0x9A),
                stars: false,
                name: "dawn",
            },
            "dusk" => SkyLook {
                left: SkyColor::new(0xFF, 0x7A, 0x2F),
                right: SkyColor::new(0xB0, 0x36, 0x8E),
                stars: false,
                name: "dusk",
            },
            "night" => SkyLook {
                left: SkyColor::new(0x3A, 0x3F, 0xC8),
                right: SkyColor::new(0x6A, 0x3C, 0xB0),
                stars: !clouds,
                name: "night",
            },
            _ if clouds => SkyLook {
                left: SkyColor::new(0x55, 0x80, 0xC0),
                right: SkyColor::new(0x7D, 0x93, 0xB0),
                stars: false,
                name: "clouds",
            },
            _ => SkyLook {
                left: SkyColor::new(0x2F, 0x86, 0xFF),
                right: SkyColor::new(0xB8, 0x96, 0x32),
                stars: false,
                name: "day",
            },
        }
    }

    pub fn sky_for_datetime(
        local: DateTime,
        weather: Option<WeatherKind>,
        is_day: Option<bool>,
    ) -> SkyLook {
        Self::sky_for(local.hour() as u32, weather, is_day)
    }

    pub fn greeting(hour: u32, name: Option<&str>) -> String {
        Self::greeting_with(hour, name, |s| s.to_string())
    }

    pub fn greeting_with(
        hour: u32,
        name: Option<&str>,
        translate: impl FnOnce(&str) -> String,
    ) -> String {
        let hello = match hour {
            5..12 => "Good morning",
            12..18 => "Good afternoon",
            18..23 => "Good evening",
            _ => "Hello, night owl",
        };
        let greeting = translate(hello);
        match Self::first_name(name) {
            Some(first) if (5..23).contains(&hour) => format!("{greeting}, {first}"),
            _ => greeting,
        }
    }

    pub fn greeting_datetime(local: DateTime, name: Option<&str>) -> String {
        Self::greeting(local.hour() as u32, name)
    }

    pub fn greeting_datetime_with(
        local: DateTime,
        name: Option<&str>,
        translate: impl FnOnce(&str) -> String,
    ) -> String {
        Self::greeting_with(local.hour() as u32, name, translate)
    }

    pub fn first_name(name: Option<&str>) -> Option<String> {
        let first = name
            .unwrap_or("")
            .trim()
            .split(' ')
            .find(|part| !part.is_empty())
            .unwrap_or("");
        let len = first.chars().count();
        if (1..=20).contains(&len)
            && first
                .chars()
                .all(|c| c.is_alphabetic() || c == '-' || c == '\'')
        {
            Some(first.to_string())
        } else {
            None
        }
    }
}

/// Formatting, styles, and colour choices for the full-notch clock view.
pub struct BigClock;

impl BigClock {
    pub const STYLE_LIGHT: &'static str = "light";
    pub const STYLE_BOLD: &'static str = "bold";
    pub const STYLE_MONO: &'static str = "mono";

    pub const COLOR_WHITE: &'static str = "white";
    pub const COLOR_SKY: &'static str = "sky";
    pub const COLOR_AMBER: &'static str = "amber";
    pub const COLOR_CYAN: &'static str = "cyan";
    pub const COLOR_GREEN: &'static str = "green";
    pub const COLOR_ROSE: &'static str = "rose";

    pub const COLOR_KEYS: &'static [&'static str] = &[
        Self::COLOR_WHITE,
        Self::COLOR_SKY,
        Self::COLOR_AMBER,
        Self::COLOR_CYAN,
        Self::COLOR_GREEN,
        Self::COLOR_ROSE,
    ];

    pub fn normalize_style(style: Option<&str>) -> &'static str {
        match style.map(str::to_lowercase).as_deref() {
            Some(Self::STYLE_BOLD) => Self::STYLE_BOLD,
            Some(Self::STYLE_MONO) => Self::STYLE_MONO,
            _ => Self::STYLE_LIGHT,
        }
    }

    pub fn next_style(current: Option<&str>) -> &'static str {
        match Self::normalize_style(current) {
            Self::STYLE_LIGHT => Self::STYLE_BOLD,
            Self::STYLE_BOLD => Self::STYLE_MONO,
            _ => Self::STYLE_LIGHT,
        }
    }

    pub fn style_label(style: Option<&str>) -> &'static str {
        match Self::normalize_style(style) {
            Self::STYLE_BOLD => "Bold",
            Self::STYLE_MONO => "Mono",
            _ => "Light",
        }
    }

    pub fn normalize_color(color: Option<&str>) -> &'static str {
        let key = color.unwrap_or("").trim().to_lowercase();
        for &k in Self::COLOR_KEYS {
            if k == key {
                return k;
            }
        }
        Self::COLOR_WHITE
    }

    pub fn format_time(local: DateTime) -> String {
        format!("{:02}:{:02}", local.hour(), local.minute())
    }

    pub fn format_seconds(local: DateTime) -> String {
        format!(":{:02}", local.second())
    }

    /// Formats `"dddd, MMMM d"` in `en-US` (e.g., `"Friday, November 27"`).
    pub fn format_date(local: DateTime) -> String {
        Self::format_date_with(local, false, "en")
    }

    /// Formats the date with optional compact form and language code (`en`, `de`, `gsw`, `es`, `it`, `fr`).
    pub fn format_date_with(local: DateTime, compact: bool, lang: &str) -> String {
        let iso = lang
            .split(['-', '_'])
            .next()
            .unwrap_or("en")
            .trim()
            .to_ascii_lowercase();
        let w_idx = match local.weekday() {
            Weekday::Monday => 0,
            Weekday::Tuesday => 1,
            Weekday::Wednesday => 2,
            Weekday::Thursday => 3,
            Weekday::Friday => 4,
            Weekday::Saturday => 5,
            Weekday::Sunday => 6,
        };
        let m_idx = (local.month() as usize).saturating_sub(1).min(11);
        let day = local.day();

        match iso.as_str() {
            "de" | "gsw" => {
                const W_FULL: [&str; 7] = [
                    "Montag",
                    "Dienstag",
                    "Mittwoch",
                    "Donnerstag",
                    "Freitag",
                    "Samstag",
                    "Sonntag",
                ];
                const W_SHORT: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
                const M_FULL: [&str; 12] = [
                    "Januar",
                    "Februar",
                    "März",
                    "April",
                    "Mai",
                    "Juni",
                    "Juli",
                    "August",
                    "September",
                    "Oktober",
                    "November",
                    "Dezember",
                ];
                const M_SHORT: [&str; 12] = [
                    "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov",
                    "Dez",
                ];
                if compact {
                    format!("{}, {}. {}", W_SHORT[w_idx], day, M_SHORT[m_idx])
                } else {
                    format!("{}, {}. {}", W_FULL[w_idx], day, M_FULL[m_idx])
                }
            }
            "es" => {
                const W_FULL: [&str; 7] = [
                    "lunes",
                    "martes",
                    "miércoles",
                    "jueves",
                    "viernes",
                    "sábado",
                    "domingo",
                ];
                const W_SHORT: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
                const M_FULL: [&str; 12] = [
                    "enero",
                    "febrero",
                    "marzo",
                    "abril",
                    "mayo",
                    "junio",
                    "julio",
                    "agosto",
                    "septiembre",
                    "octubre",
                    "noviembre",
                    "diciembre",
                ];
                const M_SHORT: [&str; 12] = [
                    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov",
                    "dic",
                ];
                if compact {
                    format!("{}, {} {}", W_SHORT[w_idx], day, M_SHORT[m_idx])
                } else {
                    format!("{}, {} de {}", W_FULL[w_idx], day, M_FULL[m_idx])
                }
            }
            "it" => {
                const W_FULL: [&str; 7] = [
                    "lunedì",
                    "martedì",
                    "mercoledì",
                    "giovedì",
                    "venerdì",
                    "sabato",
                    "domenica",
                ];
                const W_SHORT: [&str; 7] = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"];
                const M_FULL: [&str; 12] = [
                    "gennaio",
                    "febbraio",
                    "marzo",
                    "aprile",
                    "maggio",
                    "giugno",
                    "luglio",
                    "agosto",
                    "settembre",
                    "ottobre",
                    "novembre",
                    "dicembre",
                ];
                const M_SHORT: [&str; 12] = [
                    "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov",
                    "dic",
                ];
                if compact {
                    format!("{} {} {}", W_SHORT[w_idx], day, M_SHORT[m_idx])
                } else {
                    format!("{} {} {}", W_FULL[w_idx], day, M_FULL[m_idx])
                }
            }
            "fr" => {
                const W_FULL: [&str; 7] = [
                    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
                ];
                const W_SHORT: [&str; 7] =
                    ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
                const M_FULL: [&str; 12] = [
                    "janvier",
                    "février",
                    "mars",
                    "avril",
                    "mai",
                    "juin",
                    "juillet",
                    "août",
                    "septembre",
                    "octobre",
                    "novembre",
                    "décembre",
                ];
                const M_SHORT: [&str; 12] = [
                    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.",
                    "oct.", "nov.", "déc.",
                ];
                if compact {
                    format!("{} {} {}", W_SHORT[w_idx], day, M_SHORT[m_idx])
                } else {
                    format!("{} {} {}", W_FULL[w_idx], day, M_FULL[m_idx])
                }
            }
            _ => {
                const W_FULL: [&str; 7] = [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                ];
                const W_SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                const M_FULL: [&str; 12] = [
                    "January",
                    "February",
                    "March",
                    "April",
                    "May",
                    "June",
                    "July",
                    "August",
                    "September",
                    "October",
                    "November",
                    "December",
                ];
                const M_SHORT: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                if compact {
                    format!("{}, {} {}", W_SHORT[w_idx], M_SHORT[m_idx], day)
                } else {
                    format!("{}, {} {}", W_FULL[w_idx], M_FULL[m_idx], day)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_stays_on_the_selected_display() {
        let cases = [
            (0, 1920, 560, None, 680),
            (-1920, 0, 560, Some(0.5), -1240),
            (0, 1920, 560, Some(0.0), 0),
            (0, 1920, 560, Some(1.0), 1360),
            (0, 400, 560, Some(0.9), 0),
            (0, 1920, 840, Some(0.75), 1020),
        ];
        for (left, right, width, pos, expected) in cases {
            assert_eq!(NotchPlacement::left(left, right, width, pos), expected);
        }
    }

    #[test]
    fn scale_keeps_the_shape_inside_the_display() {
        let cases = [
            (1.3, 540.0, 607.0, 605.0),
            (1.5, 700.0, 400.0, 398.0),
            (1.25, 540.0, 1920.0, 675.0),
        ];
        for (scale, shape_w, avail_w, expected) in cases {
            let actual = NotchPlacement::fit_scale(scale, shape_w, avail_w) * shape_w;
            assert!((actual - expected).abs() < 1e-8);
        }
    }

    #[test]
    fn saved_position_survives_restart_and_invalid_falls_back_to_centre() {
        let pos = NotchPlacement::fraction(-1920, 0, 560, -900);
        let mut s = AppSettings {
            draggable: true,
            notch_position: Some(pos),
            ..Default::default()
        };
        s.draggable = false;
        let json = serde_json::to_string(&s).unwrap();
        let reloaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert!(!reloaded.draggable);
        assert_eq!(NotchPlacement::left(-1920, 0, 560, reloaded.notch_position), -900);
        assert_eq!(NotchPlacement::left(-1920, 0, 560, None), -1240);
        assert_eq!(NotchPlacement::left(0, 1920, 560, Some(f64::NAN)), 680);
        assert_eq!(NotchPlacement::left(0, 1920, 560, Some(f64::INFINITY)), 680);
    }

    #[test]
    fn until_you_change_it_the_start_page_is_the_usual_one() {
        let layout = HomeLayout::read(&AppSettings::default());
        assert!(layout.is_usual());
        assert_eq!(
            layout.sections,
            ["tools", "main", "today", "live", "shelf", "status"]
        );
        assert_eq!(
            layout.tool_order,
            [
                "notes",
                "reminders",
                "calculator",
                "search",
                "chats",
                "totp",
                "clipboard",
                "mixer",
                "ai",
                "color",
                "beam",
                "settings"
            ]
        );
        assert!(layout.hidden.is_empty());
        assert!(layout.swapped.is_empty());
        assert!(layout.hidden_tools.is_empty());
    }

    #[test]
    fn the_usual_layout_is_saved_as_nothing() {
        let mut settings = AppSettings {
            home_sections: vec!["status".into()],
            home_hidden: vec!["today".into()],
            home_swapped: vec!["main".into()],
            home_tools: vec!["beam".into()],
            home_hidden_tools: vec!["beam".into()],
            ..Default::default()
        };
        HomeLayout::usual().write(&mut settings);
        assert!(settings.home_sections.is_empty());
        assert!(settings.home_hidden.is_empty());
        assert!(settings.home_swapped.is_empty());
        assert!(settings.home_tools.is_empty());
        assert!(settings.home_hidden_tools.is_empty());
    }

    #[test]
    fn a_layout_survives_saving_and_reading_and_tools_hide_cleanly() {
        let mut settings = AppSettings::default();
        let layout = HomeLayout::usual()
            .move_section(HomeLayout::STATUS, 0)
            .hide(HomeLayout::TODAY, true)
            .swap(HomeLayout::MAIN, true)
            .move_tool(HomeLayout::SETTINGS, 0)
            .hide_tool(HomeLayout::SETTINGS, true);
        layout.write(&mut settings);

        let json = serde_json::to_string(&settings).unwrap();
        let reloaded_settings: AppSettings = serde_json::from_str(&json).unwrap();
        let reloaded = HomeLayout::read(&reloaded_settings);
        assert_eq!(
            reloaded.sections,
            ["status", "tools", "main", "today", "live", "shelf"]
        );
        assert!(reloaded.is_hidden(HomeLayout::TODAY));
        assert!(reloaded.is_swapped(HomeLayout::MAIN));
        assert_eq!(reloaded.tool_order[0], "settings");
        assert_eq!(reloaded.tool_order.len(), HomeLayout::USUAL_TOOLS.len());
        assert!(reloaded.is_tool_hidden(HomeLayout::SETTINGS));

        let unhidden = reloaded.hide_tool(HomeLayout::SETTINGS, false);
        assert!(!unhidden.is_tool_hidden(HomeLayout::SETTINGS));
        assert_eq!(unhidden.tool_order[0], "settings");
    }

    #[test]
    fn moving_a_section_puts_it_at_its_place_among_the_others() {
        let cases = [
            ("main", 0, "main,tools,today,live,shelf,status"),
            ("tools", 5, "main,today,live,shelf,status,tools"),
            ("tools", 99, "main,today,live,shelf,status,tools"),
            ("status", -3, "status,tools,main,today,live,shelf"),
            ("today", 3, "tools,main,live,today,shelf,status"),
            ("live", 3, "tools,main,today,live,shelf,status"),
            ("nothing", 0, "tools,main,today,live,shelf,status"),
        ];
        for (sec, idx, expected) in cases {
            let l = HomeLayout::usual().move_section(sec, idx);
            assert_eq!(l.sections.join(","), expected);
        }
    }

    #[test]
    fn saved_order_is_made_whole_and_legacy_phone_dropped() {
        let s: AppSettings = serde_json::from_str(
            r#"{"HomeSections":["status","bogus","main","status","tools"]}"#,
        )
        .unwrap();
        assert_eq!(
            HomeLayout::read(&s).sections,
            ["status", "main", "today", "live", "shelf", "tools"]
        );

        assert_eq!(
            HomeLayout::arrange(
                &["status".into(), "tools".into(), "main".into(), "live".into()],
                HomeLayout::USUAL_SECTIONS
            ),
            ["status", "tools", "main", "today", "live", "shelf"]
        );
        assert_eq!(
            HomeLayout::arrange(&["status".into(), "main".into()], HomeLayout::USUAL_SECTIONS),
            ["tools", "status", "main", "today", "live", "shelf"]
        );

        let legacy: AppSettings = serde_json::from_str(
            r#"{"HomeTools":["beam","phone","notes","phone"],"HomeHiddenTools":["phone","beam"]}"#,
        )
        .unwrap();
        let l = HomeLayout::read(&legacy);
        assert!(!l.tool_order.contains(&"phone".to_string()));
        assert!(!l.hidden_tools.contains(&"phone".to_string()));
        assert_eq!(l.tool_order.len(), HomeLayout::USUAL_TOOLS.len());
        let unique: HashSet<&str> = l.tool_order.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), HomeLayout::USUAL_TOOLS.len());
        assert_eq!(&l.tool_order[..3], ["beam", "settings", "notes"]);
        assert_eq!(l.hidden_tools, ["beam"]);
    }

    #[test]
    fn restored_and_older_color_picker_positions_match_csharp() {
        let s1: AppSettings = serde_json::from_str(
            r#"{"HomeTools":["settings","notes","reminders","calculator","search","chats","clipboard","mixer","ai","beam"]}"#,
        )
        .unwrap();
        let l1 = HomeLayout::read(&s1);
        assert_eq!(l1.tool_order[0], "settings");
        assert_eq!(&l1.tool_order[l1.tool_order.len() - 3..], ["ai", "color", "beam"]);
        assert!(!l1.is_tool_hidden(HomeLayout::COLOR_PICKER));

        let s2: AppSettings = serde_json::from_str(
            r#"{"HomeTools":["color","notes","reminders","calculator","search","chats","clipboard","mixer","ai","beam"],"HomeHiddenTools":["color"]}"#,
        )
        .unwrap();
        let l2 = HomeLayout::read(&s2);
        assert_eq!(l2.tool_order[0], "color");
        assert_eq!(l2.tool_order.last().unwrap(), "settings");
        assert!(l2.is_tool_hidden(HomeLayout::COLOR_PICKER));
    }

    #[test]
    fn hide_and_swap_respect_allowed_sections() {
        let mut all_hidden = HomeLayout::usual();
        for &sec in HomeLayout::USUAL_SECTIONS {
            all_hidden = all_hidden.hide(sec, true);
        }
        assert_eq!(all_hidden.hidden, ["tools", "today", "status"]);

        let mut all_swapped = HomeLayout::usual();
        for &sec in HomeLayout::USUAL_SECTIONS {
            all_swapped = all_swapped.swap(sec, true);
        }
        assert_eq!(all_swapped.swapped, ["main", "today", "status"]);

        let back = HomeLayout::usual()
            .move_section(HomeLayout::STATUS, 0)
            .move_section(HomeLayout::STATUS, 5)
            .move_tool(HomeLayout::AI, 0)
            .move_tool(HomeLayout::AI, 8);
        assert!(back.is_usual());
    }

    #[test]
    fn sky_palettes_and_greetings_match_csharp() {
        assert_eq!(Sky::sky_for(8, None, None).name, "dawn");
        assert_eq!(Sky::sky_for(12, None, None).name, "day");
        assert_eq!(Sky::sky_for(17, None, None).name, "dusk");
        let night = Sky::sky_for(23, None, None);
        assert_eq!(night.name, "night");
        assert!(night.stars);

        let cloudy_night = Sky::sky_for(23, Some(WeatherKind::Cloudy), None);
        assert!(!cloudy_night.stars);

        let rain_day = Sky::sky_for(12, Some(WeatherKind::Thunder), Some(true));
        assert_eq!(rain_day.name, "rain");
        let rain_night = Sky::sky_for(12, Some(WeatherKind::Rain), Some(false));
        assert_eq!(rain_night.name, "rain at night");
        let snow_night = Sky::sky_for(22, Some(WeatherKind::Snow), None);
        assert!(snow_night.stars);
        assert_eq!(snow_night.name, "snow at night");
        assert_eq!(Sky::sky_for(10, Some(WeatherKind::Fog), None).name, "fog");

        assert_eq!(Sky::greeting(8, Some("  Ada Lovelace ")), "Good morning, Ada");
        assert_eq!(Sky::greeting(14, Some("Jean-Luc")), "Good afternoon, Jean-Luc");
        assert_eq!(Sky::greeting(20, Some("O'Connor")), "Good evening, O'Connor");
        assert_eq!(Sky::greeting(2, Some("Ada")), "Hello, night owl");
        assert_eq!(
            Sky::greeting_with(2, Some("Ada"), |_| "Hallo, Nachteule".to_string()),
            "Hallo, Nachteule"
        );
        assert_eq!(
            Sky::greeting_with(9, Some("Ada"), |_| "Guten Morgen".to_string()),
            "Guten Morgen, Ada"
        );
        assert_eq!(Sky::greeting(9, Some("Ada123")), "Good morning");
        assert_eq!(Sky::first_name(Some(&"a".repeat(21))), None);
    }

    #[test]
    fn big_clock_formatting_and_styles_match_csharp() {
        assert_eq!(BigClock::normalize_style(Some("BOLD")), "bold");
        assert_eq!(BigClock::normalize_style(Some(" bold ")), "light"); // does NOT trim
        assert_eq!(BigClock::next_style(Some("light")), "bold");
        assert_eq!(BigClock::next_style(Some("bold")), "mono");
        assert_eq!(BigClock::next_style(Some("mono")), "light");
        assert_eq!(BigClock::style_label(Some("mono")), "Mono");
        assert_eq!(BigClock::normalize_color(Some("  ROSE  ")), "rose");
        assert_eq!(BigClock::normalize_color(Some("purple")), "white");

        let dt = jiff::civil::date(2026, 11, 27).at(9, 5, 3, 0);
        assert_eq!(BigClock::format_time(dt), "09:05");
        assert_eq!(BigClock::format_seconds(dt), ":03");
        assert_eq!(BigClock::format_date(dt), "Friday, November 27");
        assert_eq!(BigClock::format_date_with(dt, true, "en"), "Fri, Nov 27");
        assert_eq!(BigClock::format_date_with(dt, false, "de"), "Freitag, 27. November");
        assert_eq!(BigClock::format_date_with(dt, true, "de"), "Fr, 27. Nov");
        assert_eq!(BigClock::format_date_with(dt, false, "es"), "viernes, 27 de noviembre");
        assert_eq!(BigClock::format_date_with(dt, false, "it"), "venerdì 27 novembre");
        assert_eq!(BigClock::format_date_with(dt, false, "fr"), "vendredi 27 novembre");
    }
}

//! The clocks (`tools.md` D1 to D3, TLA-009 to TLA-011). Names of days and months come from `holm-view`.

use crate::common::{Local, MINUTE, local};

/// `ClockStyle`, read ignoring case; unknown is light. The button cycles light → bold → mono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Light,
    Bold,
    Mono,
}

impl Style {
    pub fn read(s: &str) -> Style {
        match s.to_ascii_lowercase().as_str() {
            "bold" => Style::Bold,
            "mono" => Style::Mono,
            _ => Style::Light,
        }
    }

    pub fn next(self) -> Style {
        match self {
            Style::Light => Style::Bold,
            Style::Bold => Style::Mono,
            Style::Mono => Style::Light,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Style::Light => "light",
            Style::Bold => "bold",
            Style::Mono => "mono",
        }
    }
}

/// `ClockColor`, read ignoring case and outer blanks; unknown is white (D3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// The design's ink.
    White,
    /// Cover accent, else sky colour, else ink; the UI resolves it.
    Sky,
    Amber,
    Cyan,
    Green,
    Rose,
}

impl Colour {
    pub fn read(s: &str) -> Colour {
        match s.trim().to_lowercase().as_str() {
            "sky" => Colour::Sky,
            "amber" => Colour::Amber,
            "cyan" => Colour::Cyan,
            "green" => Colour::Green,
            "rose" => Colour::Rose,
            _ => Colour::White,
        }
    }

    /// The fixed colour, `0xRRGGBB`; the dot of `sky`.
    pub fn rgb(self) -> Option<u32> {
        match self {
            Colour::White => None,
            Colour::Sky => Some(0x5E9EFF),
            Colour::Amber => Some(0xFF9F0A),
            Colour::Cyan => Some(0x64D2FF),
            Colour::Green => Some(0x30D158),
            Colour::Rose => Some(0xFF375F),
        }
    }
}

/// The long and short date patterns of D1 for a language code of Holm.
pub fn patterns(lang: &str) -> (&'static str, &'static str) {
    match lang {
        "de" | "gsw" => ("dddd, d. MMMM", "ddd, d. MMM"),
        "es" => ("dddd, d 'de' MMMM", "ddd, d MMM"),
        "it" | "fr" => ("dddd d MMMM", "ddd d MMM"),
        _ => ("dddd, MMMM d", "ddd, MMM d"),
    }
}

/// Names of Holm's language: full and short day names from Monday, full and short month names from January.
pub struct Names<'a> {
    pub days: [&'a str; 7],
    pub short_days: [&'a str; 7],
    pub months: [&'a str; 12],
    pub short_months: [&'a str; 12],
}

/// Fills a pattern of `patterns`: `dddd`, `ddd`, `d`, `MMMM`, `MMM` and `'literal'`.
pub fn fill(pattern: &str, t: &Local, n: &Names) -> String {
    let wd = usize::from(t.weekday);
    let mo = (t.month - 1) as usize;
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        let run = rest.chars().take_while(|&x| x == c).count();
        match (c, run) {
            ('\'', _) => {
                let body = &rest[1..];
                let end = body.find('\'').unwrap_or(body.len());
                out.push_str(&body[..end]);
                rest = body.get(end + 1..).unwrap_or("");
                continue;
            }
            ('d', 4..) => out.push_str(n.days[wd]),
            ('d', 3) => out.push_str(n.short_days[wd]),
            ('d', _) => out.push_str(&t.day.to_string()),
            ('M', 4..) => out.push_str(n.months[mo]),
            ('M', _) => out.push_str(n.short_months[mo]),
            _ => out.push_str(&rest[..run * c.len_utf8()]),
        }
        rest = &rest[run * c.len_utf8()..];
    }
    out
}

/// `HH:mm`, 24 hours, always `:`; `HH:mm:ss` for the large clock with seconds.
pub fn time(wall: i64, offset_at: &dyn Fn(i64) -> i32, seconds: bool) -> String {
    let t = local(wall, offset_at);
    if seconds {
        format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
    } else {
        format!("{:02}:{:02}", t.hour, t.minute)
    }
}

/// `Tools(ClockMinute)`: the next whole wall minute + 50 ms.
pub fn next_minute(wall: i64) -> i64 {
    (wall.div_euclid(MINUTE) + 1) * MINUTE + 50
}

/// `Tools(ClockSecond)`: the next whole second.
pub fn next_second(wall: i64) -> i64 {
    (wall.div_euclid(1000) + 1) * 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DAY, HOUR, days_from_civil};

    const EN: Names = Names {
        days: [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ],
        short_days: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        months: [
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
        ],
        short_months: [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
    };
    const DE: Names = Names {
        days: [
            "Montag",
            "Dienstag",
            "Mittwoch",
            "Donnerstag",
            "Freitag",
            "Samstag",
            "Sonntag",
        ],
        short_days: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
        months: [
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
        ],
        short_months: [
            "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
        ],
    };

    #[test]
    fn dates_on_27_october_2026() {
        let wall = days_from_civil(2026, 10, 27) * DAY + 14 * HOUR + 30 * MINUTE;
        let t = local(wall, &|_| 0);
        let (l, s) = patterns("en");
        assert_eq!(fill(l, &t, &EN), "Tuesday, October 27");
        assert_eq!(fill(s, &t, &EN), "Tue, Oct 27");
        let (l, s) = patterns("de");
        assert_eq!(fill(l, &t, &DE), "Dienstag, 27. Oktober");
        assert_eq!(fill(s, &t, &DE), "Di, 27. Okt");
        assert_eq!(fill(patterns("es").0, &t, &EN), "Tuesday, 27 de October");
        assert_eq!(fill(patterns("fr").0, &t, &EN), "Tuesday 27 October");
        // Whatever the system's separator, 14:30.
        assert_eq!(time(wall, &|_| 0, false), "14:30");
        assert_eq!(time(wall + 5_000, &|_| 60, true), "15:30:05");
    }

    #[test]
    fn look_is_read_loosely() {
        assert_eq!(Style::read("BOLD"), Style::Bold);
        assert_eq!(Style::read("foo"), Style::Light);
        assert_eq!(Style::Mono.next(), Style::Light);
        assert_eq!(Colour::read("  Sky "), Colour::Sky);
        assert_eq!(Colour::read("purple"), Colour::White);
        assert_eq!(Colour::Amber.rgb(), Some(0xFF9F0A));
    }

    #[test]
    fn wake_ups() {
        assert_eq!(next_minute(0), 60_050);
        assert_eq!(next_minute(59_999), 60_050);
        assert_eq!(next_minute(60_000), 120_050);
        assert_eq!(next_second(1_500), 2_000);
    }
}

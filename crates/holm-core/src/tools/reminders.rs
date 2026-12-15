use jiff::civil::{DateTime, Weekday};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Span, Timestamp};
use serde::{Deserialize, Serialize};

use crate::settings;

/// Something to be reminded of. Kept in settings, so it survives a restart. `due` is UTC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReminderItem {
    pub id: String,
    pub text: String,
    pub due: Timestamp,
}

impl ReminderItem {
    pub fn new(text: impl Into<String>, due: Timestamp) -> Self {
        Self {
            id: new_guid_n(),
            text: text.into(),
            due,
        }
    }
}

impl From<&ReminderItem> for settings::Reminder {
    fn from(item: &ReminderItem) -> Self {
        Self {
            id: item.id.clone(),
            text: item.text.clone(),
            due: item.due.to_string(),
        }
    }
}

impl TryFrom<&settings::Reminder> for ReminderItem {
    type Error = jiff::Error;

    fn try_from(r: &settings::Reminder) -> Result<Self, Self::Error> {
        let due = parse_utc_timestamp(&r.due)?;
        Ok(Self {
            id: r.id.clone(),
            text: r.text.clone(),
            due,
        })
    }
}

fn new_guid_n() -> String {
    let bytes: [u8; 16] = rand::random();
    let mut out = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Parses either RFC 3339 (`...Z` / offset) or offset-less C# `DateTimeKind.Unspecified`
/// (`YYYY-MM-DDTHH:MM:SS[.fff]`) interpreted as UTC.
pub fn parse_utc_timestamp(raw: &str) -> Result<Timestamp, jiff::Error> {
    if let Ok(ts) = raw.parse::<Timestamp>() {
        return Ok(ts);
    }
    let dt: DateTime = raw.parse()?;
    TimeZone::UTC.to_timestamp(dt)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedReminder {
    pub due: Timestamp,
    pub text: String,
}

/// Reads a reminder typed in plain words, in English or German:
/// `"20 min laundry"`, `"1 h 30 min call Lena"`, `"14:30 dentist"`, `"9 Uhr Arzt"`,
/// `"tomorrow 8:15 train"`, `"morgen 7 Uhr Joggen"`, `"2:30pm pick up the kids"`.
/// A time of day with no explicit date that has passed today means tomorrow.
static DESCRIBE_LANGUAGE: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

pub struct ReminderParser;

impl ReminderParser {
    pub const MAX_INPUT_LEN: usize = 200;
    pub const LONGEST_SECONDS: i64 = 7 * 24 * 3600;
    pub const LONGEST: SignedDuration = SignedDuration::from_secs(Self::LONGEST_SECONDS);

    /// Finds the due time in UTC, interpreting wall-clock times in the supplied time zone.
    pub fn try_parse(
        input: Option<&str>,
        now_utc: Timestamp,
        zone: &TimeZone,
    ) -> Option<ParsedReminder> {
        let s = input.unwrap_or("").trim();
        if s.is_empty() || s.encode_utf16().count() > Self::MAX_INPUT_LEN {
            return None;
        }

        let relative = find_relative_match(s);
        let today = now_utc.to_zoned(zone.clone()).date();

        for clock in find_clock_matches(s) {
            if let Some(rel) = &relative
                && clock.start >= rel.start
            {
                break;
            }
            let has_minutes = clock.m.is_some();
            let suffix = clock
                .suffix
                .unwrap_or("")
                .to_lowercase()
                .replace('.', "");
            // A bare number is no time ("buy 3 apples"); "9 Uhr", "9am" and "9:15" are.
            if !has_minutes && suffix.is_empty() {
                continue;
            }
            let mut hour = parse_ascii_u32(clock.h)? as i32;
            let minute = match clock.m {
                Some(m_str) => parse_ascii_u32(m_str)? as i32,
                None => 0,
            };
            if suffix == "am" || suffix == "pm" {
                if !(1..=12).contains(&hour) {
                    return None;
                }
                hour = hour % 12 + if suffix == "pm" { 12 } else { 0 };
            }
            if hour > 23 || minute > 59 {
                return None;
            }

            // A day word qualifies the clock only when it sits next to it.
            let day = find_day_matches(s).into_iter().find(|d| {
                (d.end <= clock.start && s[d.end..clock.start].trim().is_empty())
                    || (clock.end <= d.start && s[clock.end..d.start].trim().is_empty())
            });
            let days: i64 = match day.as_ref().map(|d| d.word.to_lowercase()).as_deref() {
                Some("übermorgen" | "uebermorgen") => 2,
                Some("morgen" | "tomorrow") => 1,
                _ => 0,
            };

            let target_date = today.checked_add(Span::new().days(days)).ok()?;
            let wall_time = target_date.at(hour as i8, minute as i8, 0, 0);
            let mut due = try_clock_utc(wall_time, now_utc, zone)?;
            if due <= now_utc {
                if day.is_some() {
                    return None;
                }
                let next_date = target_date.tomorrow().ok()?;
                let next_wall = next_date.at(hour as i8, minute as i8, 0, 0);
                due = try_clock_utc(next_wall, now_utc, zone)?;
            }

            let rest = match day {
                None => cut_span(s, clock.start, clock.end),
                Some(d) => {
                    let start = clock.start.min(d.start);
                    let end = clock.end.max(d.end);
                    cut_span(s, start, end)
                }
            };
            return Some(ParsedReminder {
                due,
                text: tidy(&rest),
            });
        }

        if let Some(rel) = relative {
            let mut length = SignedDuration::ZERO;
            for part in rel.parts {
                let n_str = part.n.replace(',', ".");
                if !n_str.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                    return None;
                }
                let n: f64 = n_str.parse().ok()?;
                let seconds_per_unit = match part.unit.to_lowercase().as_str() {
                    "stunden" | "stunde" | "std" | "hours" | "hour" | "hrs" | "hr" | "h" => 3600.0,
                    "sekunden" | "seconds" | "secs" | "sec" | "s" => 1.0,
                    _ => 60.0,
                };
                let seconds = n * seconds_per_unit;
                if !seconds.is_finite() || seconds > Self::LONGEST_SECONDS as f64 {
                    return None;
                }
                let part_dur = SignedDuration::try_from_secs_f64(seconds).ok()?;
                length = length.checked_add(part_dur)?;
            }
            if length <= SignedDuration::ZERO || length > Self::LONGEST {
                return None;
            }
            let due = now_utc.checked_add(length).ok()?;
            let text = tidy(&cut_span(s, rel.start, rel.end));
            return Some(ParsedReminder { due, text });
        }

        None
    }

    /// `"in 20 min"`, `"today at 14:30"`, `"tomorrow at 09:00"`, `"Fri at 08:15"` (in the supplied time zone).
    /// In the UI language set with [`ReminderParser::set_language`] (English until then).
    pub fn describe(due_utc: Timestamp, now_utc: Timestamp, zone: &TimeZone) -> String {
        let lang = DESCRIBE_LANGUAGE
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        Self::describe_in(due_utc, now_utc, zone, &lang)
    }

    /// The UI language `describe` speaks (`CultureInfo.CurrentUICulture` in C#).
    pub fn set_language(code: &str) {
        *DESCRIBE_LANGUAGE.write().unwrap_or_else(|e| e.into_inner()) = code.to_string();
    }

    /// Localized reminder description matching C# `ReminderParser.Describe` (`en` and `de`).
    pub fn describe_in(
        due_utc: Timestamp,
        now_utc: Timestamp,
        zone: &TimeZone,
        lang: &str,
    ) -> String {
        let left = now_utc.duration_until(due_utc);
        if left > SignedDuration::ZERO && left < SignedDuration::from_mins(60) {
            let mins = ((left.as_secs_f64() / 60.0) - 1e-9).ceil() as i64;
            return format!("in {} min", mins.max(1));
        }
        let due = due_utc.to_zoned(zone.clone());
        let now = now_utc.to_zoned(zone.clone());
        let german = lang
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("de");
        let time = format!("{:02}:{:02}", due.hour(), due.minute());
        let days = now.date().until(due.date()).map(|s| s.get_days()).unwrap_or(0);
        match days {
            0 => format!("{}{time}", if german { "heute um " } else { "today at " }),
            1 => format!(
                "{}{time}",
                if german { "morgen um " } else { "tomorrow at " }
            ),
            _ => format!(
                "{} {} {time}",
                if german {
                    weekday_short_de(due.weekday())
                } else {
                    weekday_short_en(due.weekday())
                },
                if german { "um" } else { "at" }
            ),
        }
    }
}

fn weekday_short_en(w: Weekday) -> &'static str {
    match w {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

fn weekday_short_de(w: Weekday) -> &'static str {
    match w {
        Weekday::Monday => "Mo",
        Weekday::Tuesday => "Di",
        Weekday::Wednesday => "Mi",
        Weekday::Thursday => "Do",
        Weekday::Friday => "Fr",
        Weekday::Saturday => "Sa",
        Weekday::Sunday => "So",
    }
}

fn try_clock_utc(wall_time: DateTime, now_utc: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
    match zone.to_ambiguous_timestamp(wall_time).offset() {
        AmbiguousOffset::Unambiguous { offset } => offset.to_timestamp(wall_time).ok(),
        AmbiguousOffset::Fold { before, after } => {
            let earlier = before.to_timestamp(wall_time).ok()?;
            if earlier > now_utc {
                Some(earlier)
            } else {
                after.to_timestamp(wall_time).ok()
            }
        }
        AmbiguousOffset::Gap { .. } => None,
    }
}

fn cut_span(s: &str, start: usize, end: usize) -> String {
    let mut out = String::with_capacity(s.len() - (end - start) + 1);
    out.push_str(&s[..start]);
    out.push(' ');
    out.push_str(&s[end..]);
    out
}

fn tidy(rest: &str) -> String {
    // Collapse whitespace runs to a single space and trim.
    let mut collapsed = String::with_capacity(rest.len());
    let mut prev_space = true;
    for c in rest.chars() {
        if c.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }
    let trimmed = collapsed.trim();

    // Strip one leading connector word or punctuation followed by whitespace.
    let mut text = trimmed;
    const CONNECTORS: &[&str] = &[
        "-", "–", ":", ",", "in", "um", "at", "to", "for", "für", "zum", "zur",
    ];
    for &conn in CONNECTORS {
        if let Some(after) = strip_prefix_ignore_case(text, conn)
            && after.starts_with(char::is_whitespace)
        {
            text = after.trim();
            break;
        }
    }

    let text = text.trim_matches(|c| matches!(c, '-' | '–' | ':' | ',' | ' '));
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(text.len());
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
            out
        }
        None => "Reminder".to_string(),
    }
}

fn parse_ascii_u32(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_boundary_before_ext(s: &str, idx: usize) -> bool {
    match s[..idx].chars().next_back() {
        None => true,
        Some(c) => !(is_word_char(c) || matches!(c, ':' | '.' | ',')),
    }
}

fn is_boundary_after_ext(s: &str, idx: usize) -> bool {
    match s[idx..].chars().next() {
        None => true,
        Some(c) => !(is_word_char(c) || matches!(c, ':' | '.' | ',')),
    }
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix_lower: &str) -> Option<&'a str> {
    let mut s_chars = s.char_indices();
    let mut p_chars = prefix_lower.chars();
    loop {
        match p_chars.next() {
            None => {
                let end = s_chars.next().map_or(s.len(), |(idx, _)| idx);
                return Some(&s[end..]);
            }
            Some(pc) => {
                let (_, sc) = s_chars.next()?;
                let mut sc_lower = sc.to_lowercase();
                if sc_lower.next() != Some(pc) || sc_lower.next().is_some() {
                    return None;
                }
            }
        }
    }
}

#[derive(Debug)]
struct RelativePartMatch<'a> {
    n: &'a str,
    unit: &'a str,
}

#[derive(Debug)]
struct RelativeMatch<'a> {
    start: usize,
    end: usize,
    parts: Vec<RelativePartMatch<'a>>,
}

const RELATIVE_UNITS: &[&str] = &[
    "stunden", "stunde", "std", "hours", "hour", "hrs", "hr", "h", "minuten", "minute", "minutes",
    "mins", "min", "m", "sekunden", "seconds", "secs", "sec", "s",
];

fn match_relative_part(s: &str, start: usize) -> Option<(usize, RelativePartMatch<'_>)> {
    let mut cursor = start;
    let mut digits = 0usize;
    for (off, c) in s[cursor..].char_indices() {
        if c.is_numeric() {
            digits = off + c.len_utf8();
        } else {
            break;
        }
    }
    if digits == 0 {
        return None;
    }
    cursor += digits;

    if let Some(sep) = s[cursor..].chars().next()
        && matches!(sep, '.' | ',')
    {
        let after_sep = cursor + sep.len_utf8();
        let mut frac_digits = 0usize;
        for (off, c) in s[after_sep..].char_indices() {
            if c.is_numeric() {
                frac_digits = off + c.len_utf8();
            } else {
                break;
            }
        }
        if frac_digits > 0 {
            cursor = after_sep + frac_digits;
        }
    }

    let n = &s[start..cursor];
    while let Some(c) = s[cursor..].chars().next() {
        if c.is_whitespace() {
            cursor += c.len_utf8();
        } else {
            break;
        }
    }

    for &unit in RELATIVE_UNITS {
        if let Some(after) = strip_prefix_ignore_case(&s[cursor..], unit) {
            let unit_end = s.len() - after.len();
            let valid_boundary = match after.chars().next() {
                None => true,
                Some(next) => !is_word_char(next) || next.is_numeric(),
            };
            if valid_boundary {
                return Some((
                    unit_end,
                    RelativePartMatch {
                        n,
                        unit: &s[cursor..unit_end],
                    },
                ));
            }
        }
    }
    None
}

fn find_relative_match(s: &str) -> Option<RelativeMatch<'_>> {
    for (idx, _) in s.char_indices() {
        if !is_boundary_before_ext(s, idx) {
            continue;
        }
        let cursor = idx;
        if let Some(after_in) = strip_prefix_ignore_case(&s[cursor..], "in") {
            let ws_len: usize = after_in
                .chars()
                .take_while(|c| c.is_whitespace())
                .map(char::len_utf8)
                .sum();
            if ws_len > 0 {
                let candidate = s.len() - after_in.len() + ws_len;
                if let Some(res) = try_relative_all(s, idx, candidate) {
                    return Some(res);
                }
            }
        }
        if let Some(res) = try_relative_all(s, idx, cursor) {
            return Some(res);
        }
    }
    None
}

fn try_relative_all(s: &str, match_start: usize, mut cursor: usize) -> Option<RelativeMatch<'_>> {
    let mut parts = Vec::new();
    while let Some((part_end, part)) = match_relative_part(s, cursor) {
        parts.push(part);
        cursor = part_end;
        while let Some(c) = s[cursor..].chars().next() {
            if c.is_whitespace() {
                cursor += c.len_utf8();
            } else {
                break;
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(RelativeMatch {
            start: match_start,
            end: cursor,
            parts,
        })
    }
}

#[derive(Debug)]
struct ClockMatch<'a> {
    start: usize,
    end: usize,
    h: &'a str,
    m: Option<&'a str>,
    suffix: Option<&'a str>,
}

const CLOCK_SUFFIXES: &[&str] = &["a.m.", "p.m.", "uhr", "am", "pm"];

fn match_clock_at(s: &str, idx: usize) -> Option<ClockMatch<'_>> {
    if !is_boundary_before_ext(s, idx) {
        return None;
    }

    let mut prefixes = Vec::with_capacity(2);
    for prep in ["um", "at"] {
        if let Some(after) = strip_prefix_ignore_case(&s[idx..], prep) {
            let ws_len: usize = after
                .chars()
                .take_while(|c| c.is_whitespace())
                .map(char::len_utf8)
                .sum();
            if ws_len > 0 {
                prefixes.push(s.len() - after.len() + ws_len);
            }
        }
    }
    prefixes.push(idx);

    for h_start in prefixes {
        let mut digit_ends = Vec::with_capacity(2);
        let mut cursor = h_start;
        for _ in 0..2 {
            if let Some(c) = s[cursor..].chars().next()
                && c.is_numeric()
            {
                cursor += c.len_utf8();
                digit_ends.push(cursor);
            } else {
                break;
            }
        }
        // Greedy: try 2 digits first, then 1 digit.
        for &h_end in digit_ends.iter().rev() {
            let h = &s[h_start..h_end];
            let mut m = None;
            let mut hm_end = h_end;
            if let Some(sep) = s[h_end..].chars().next()
                && matches!(sep, ':' | '.')
            {
                let m_start = h_end + sep.len_utf8();
                let mut m_cursor = m_start;
                let mut m_count = 0;
                while m_count < 2 {
                    if let Some(c) = s[m_cursor..].chars().next()
                        && c.is_numeric()
                    {
                        m_cursor += c.len_utf8();
                        m_count += 1;
                    } else {
                        break;
                    }
                }
                if m_count == 2 {
                    m = Some(&s[m_start..m_cursor]);
                    hm_end = m_cursor;
                }
            }

            // Try `\s*` + suffix first.
            let mut after_ws = hm_end;
            while let Some(c) = s[after_ws..].chars().next() {
                if c.is_whitespace() {
                    after_ws += c.len_utf8();
                } else {
                    break;
                }
            }
            for &suf in CLOCK_SUFFIXES {
                if let Some(after) = strip_prefix_ignore_case(&s[after_ws..], suf) {
                    let suf_end = s.len() - after.len();
                    if is_boundary_after_ext(s, suf_end) {
                        return Some(ClockMatch {
                            start: idx,
                            end: suf_end,
                            h,
                            m,
                            suffix: Some(&s[after_ws..suf_end]),
                        });
                    }
                }
            }

            // Otherwise no suffix (backtracking `\s*` to empty if needed).
            if is_boundary_after_ext(s, hm_end) {
                return Some(ClockMatch {
                    start: idx,
                    end: hm_end,
                    h,
                    m,
                    suffix: None,
                });
            }
        }
    }
    None
}

fn find_clock_matches(s: &str) -> Vec<ClockMatch<'_>> {
    let mut matches = Vec::new();
    let mut idx = 0;
    while idx < s.len() {
        if let Some(m) = match_clock_at(s, idx) {
            idx = m.end;
            matches.push(m);
        } else if let Some(c) = s[idx..].chars().next() {
            idx += c.len_utf8();
        } else {
            break;
        }
    }
    matches
}

#[derive(Debug)]
struct DayMatch<'a> {
    start: usize,
    end: usize,
    word: &'a str,
}

const DAY_WORDS: &[&str] = &[
    "übermorgen",
    "uebermorgen",
    "morgen",
    "tomorrow",
    "heute",
    "today",
];

fn find_day_matches(s: &str) -> Vec<DayMatch<'_>> {
    let mut matches = Vec::new();
    let mut idx = 0;
    while idx < s.len() {
        let before_ok = match s[..idx].chars().next_back() {
            None => true,
            Some(c) => !is_word_char(c),
        };
        let mut matched = None;
        if before_ok {
            for &word in DAY_WORDS {
                if let Some(after) = strip_prefix_ignore_case(&s[idx..], word) {
                    let end = s.len() - after.len();
                    let after_ok = match after.chars().next() {
                        None => true,
                        Some(c) => !(is_word_char(c) || c == '\'' || c == '\u{2019}'),
                    };
                    if after_ok {
                        matched = Some(DayMatch {
                            start: idx,
                            end,
                            word: &s[idx..end],
                        });
                        break;
                    }
                }
            }
        }
        if let Some(m) = matched {
            idx = m.end;
            matches.push(m);
        } else if let Some(c) = s[idx..].chars().next() {
            idx += c.len_utf8();
        } else {
            break;
        }
    }
    matches
}

/// The reminders waiting, in order; which are due; and when to look next. Times are UTC.
#[derive(Debug, Clone, Default)]
pub struct ReminderList {
    items: Vec<ReminderItem>,
}

impl ReminderList {
    pub fn new(mut items: Vec<ReminderItem>) -> Self {
        items.sort_by_key(|r| r.due);
        Self { items }
    }

    pub fn from_settings(items: &[settings::Reminder]) -> Self {
        let parsed = items
            .iter()
            .filter_map(|r| ReminderItem::try_from(r).ok())
            .collect();
        Self::new(parsed)
    }

    pub fn to_settings(&self) -> Vec<settings::Reminder> {
        self.items.iter().map(settings::Reminder::from).collect()
    }

    pub fn items(&self) -> &[ReminderItem] {
        &self.items
    }

    pub fn next(&self) -> Option<&ReminderItem> {
        self.items.first()
    }

    pub fn add(&mut self, text: impl Into<String>, due_utc: Timestamp) -> &ReminderItem {
        let reminder = ReminderItem::new(text, due_utc);
        let at = self
            .items
            .iter()
            .position(|r| r.due > due_utc)
            .unwrap_or(self.items.len());
        self.items.insert(at, reminder);
        &self.items[at]
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|r| r.id != id);
        self.items.len() != before
    }

    /// Takes out every reminder whose time has come (also the ones missed while the PC was off).
    pub fn take_due(&mut self, now_utc: Timestamp) -> Vec<ReminderItem> {
        let mut due = Vec::new();
        let mut rest = Vec::new();
        for item in self.items.drain(..) {
            if item.due <= now_utc {
                due.push(item);
            } else {
                rest.push(item);
            }
        }
        self.items = rest;
        due
    }

    /// How long to wait before looking again: until the next one is due, but at most 15 minutes,
    /// so a clock change or long sleep never makes a reminder late. `None` when empty.
    pub fn wait(&self, now_utc: Timestamp) -> Option<SignedDuration> {
        let next = self.next()?;
        let mut wait = now_utc.duration_until(next.due);
        if wait < SignedDuration::ZERO {
            wait = SignedDuration::ZERO;
        }
        let cap = SignedDuration::from_mins(15);
        Some(if wait > cap { cap } else { wait })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    fn now_utc() -> Timestamp {
        "2026-10-27T13:05:00Z".parse().unwrap()
    }

    fn t0() -> Timestamp {
        "2026-10-27T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn relative_times() {
        let now = now_utc();
        let cases = [
            ("20 min Wäsche", 20, "Wäsche"),
            ("in 20 min laundry", 20, "Laundry"),
            ("20m tea", 20, "Tea"),
            ("1 h 30 min call Lena", 90, "Call Lena"),
            ("1h30m stretch", 90, "Stretch"),
            ("2 Stunden Parkuhr", 120, "Parkuhr"),
            ("1,5 Stunden lernen", 90, "Lernen"),
            ("Pizza in 12 Minuten", 12, "Pizza"),
            ("45 minutes", 45, "Reminder"),
            ("in 20 min call tomorrow's guests", 20, "Call tomorrow's guests"),
        ];
        for (input, minutes, expected_text) in cases {
            let parsed = ReminderParser::try_parse(Some(input), now, &TimeZone::UTC)
                .unwrap_or_else(|| panic!("failed to parse {input:?}"));
            assert_eq!(parsed.due, now + SignedDuration::from_mins(minutes), "{input}");
            assert_eq!(parsed.text, expected_text, "{input}");
        }
    }

    #[test]
    fn times_of_day() {
        let now = now_utc();
        let cases = [
            ("14:30 Zahnarzt", "2026-10-27T14:30:00Z", "Zahnarzt"),
            ("dentist at 14.30", "2026-10-27T14:30:00Z", "Dentist"),
            ("um 17 Uhr Sport", "2026-10-27T17:00:00Z", "Sport"),
            ("9 Uhr Arzt", "2026-10-28T09:00:00Z", "Arzt"),
            ("2:30pm pick up the kids", "2026-10-27T14:30:00Z", "Pick up the kids"),
            ("9am standup", "2026-10-28T09:00:00Z", "Standup"),
            ("12am backup", "2026-10-28T00:00:00Z", "Backup"),
            ("tomorrow 8:15 train", "2026-10-28T08:15:00Z", "Train"),
            ("morgen 7 Uhr Joggen", "2026-10-28T07:00:00Z", "Joggen"),
            ("übermorgen 10:00 Termin", "2026-10-29T10:00:00Z", "Termin"),
            ("tomorrow 08:15 walk 20 min", "2026-10-28T08:15:00Z", "Walk 20 min"),
            ("14:30 tomorrow's guests", "2026-10-27T14:30:00Z", "Tomorrow's guests"),
            ("13:04 just passed", "2026-10-28T13:04:00Z", "Just passed"),
        ];
        for (input, expected_iso, expected_text) in cases {
            let parsed = ReminderParser::try_parse(Some(input), now, &TimeZone::UTC)
                .unwrap_or_else(|| panic!("failed to parse {input:?}"));
            let expected_due: Timestamp = expected_iso.parse().unwrap();
            assert_eq!(parsed.due, expected_due, "{input}");
            assert_eq!(parsed.text, expected_text, "{input}");
        }
    }

    #[test]
    fn what_isnt_a_time_is_refused() {
        let now = now_utc();
        let cases = [
            "",
            "laundry",
            "buy 3 apples",
            "25:00 nope",
            "today 09:00 dentist",
            "13pm nope",
            "0 min nothing",
            "30 days holiday",
            "200 h too far",
            "99999999999999999 hours laundry",
            "100 h 100 h too far in total",
            "١٤:٣٠ dentist",
        ];
        for input in cases {
            assert_eq!(
                ReminderParser::try_parse(Some(input), now, &TimeZone::UTC),
                None,
                "expected None for {input:?}"
            );
        }
        assert_eq!(ReminderParser::try_parse(None, now, &TimeZone::UTC), None);
    }

    #[test]
    fn relative_times_keep_elapsed_duration_across_clock_changes() {
        let zone = TimeZone::get("Europe/Zurich").unwrap();
        for iso in ["2026-03-29T00:45:00Z", "2026-10-24T23:45:00Z"] {
            let now: Timestamp = iso.parse().unwrap();
            let parsed = ReminderParser::try_parse(Some("2 h laundry"), now, &zone).unwrap();
            assert_eq!(parsed.due, now + SignedDuration::from_hours(2));
        }
    }

    #[test]
    fn dst_spring_forward_gap_and_fall_back_fold() {
        let zone = TimeZone::get("Europe/Zurich").unwrap();
        // Spring forward: 2026-03-29 02:00 -> 03:00 in Europe/Zurich (02:30 doesn't exist)
        let spring_now: Timestamp = "2026-03-29T00:30:00Z".parse().unwrap();
        assert_eq!(
            ReminderParser::try_parse(Some("02:30 impossible"), spring_now, &zone),
            None
        );

        // Fall back: 2026-10-25 02:30 occurs twice (00:30Z CEST, then 01:30Z CET).
        let before_first: Timestamp = "2026-10-25T00:00:00Z".parse().unwrap();
        let p1 = ReminderParser::try_parse(Some("02:30 check"), before_first, &zone).unwrap();
        assert_eq!(p1.due, "2026-10-25T00:30:00Z".parse::<Timestamp>().unwrap());

        let between_folds: Timestamp = "2026-10-25T00:45:00Z".parse().unwrap();
        let p2 = ReminderParser::try_parse(Some("02:30 check"), between_folds, &zone).unwrap();
        assert_eq!(p2.due, "2026-10-25T01:30:00Z".parse::<Timestamp>().unwrap());

        let after_second: Timestamp = "2026-10-25T01:45:00Z".parse().unwrap();
        let p3 = ReminderParser::try_parse(Some("02:30 check"), after_second, &zone).unwrap();
        assert_eq!(p3.due, "2026-10-26T01:30:00Z".parse::<Timestamp>().unwrap());
    }

    #[test]
    fn additional_parser_edge_cases() {
        let now = now_utc();
        let p1 = ReminderParser::try_parse(Some("uebermorgen 10:00 Termin"), now, &TimeZone::UTC)
            .unwrap();
        assert_eq!(p1.due, "2026-10-29T10:00:00Z".parse::<Timestamp>().unwrap());

        let p2 = ReminderParser::try_parse(Some("12pm lunch"), now, &TimeZone::UTC).unwrap();
        assert_eq!(p2.due, "2026-10-28T12:00:00Z".parse::<Timestamp>().unwrap());

        let p3 = ReminderParser::try_parse(Some("1:30 p.m. call"), now, &TimeZone::UTC).unwrap();
        assert_eq!(p3.due, "2026-10-27T13:30:00Z".parse::<Timestamp>().unwrap());

        let p3b =
            ReminderParser::try_parse(Some("9:00 a.m. meeting"), now, &TimeZone::UTC).unwrap();
        assert_eq!(
            p3b.due,
            "2026-10-28T09:00:00Z".parse::<Timestamp>().unwrap()
        );
        assert_eq!(p3b.text, "Meeting");

        // Non-UTC timezone (Europe/Zurich in CET = UTC+1 on 2026-10-27): 13:05Z == 14:05 CET
        let zurich = TimeZone::get("Europe/Zurich").unwrap();
        let pz = ReminderParser::try_parse(Some("today 14:30 dentist"), now, &zurich).unwrap();
        assert_eq!(pz.due, "2026-10-27T13:30:00Z".parse::<Timestamp>().unwrap());
        assert_eq!(ReminderParser::describe(pz.due, now, &zurich), "in 25 min");

        let too_long = "a".repeat(201);
        assert_eq!(
            ReminderParser::try_parse(Some(&too_long), now, &TimeZone::UTC),
            None
        );

        let p4 = ReminderParser::try_parse(Some("1h30mstretch"), now, &TimeZone::UTC).unwrap();
        assert_eq!(p4.due, now + SignedDuration::from_hours(1));

        for prefix in ["for", "für", "zum", "zur", "-"] {
            let input = format!("20 min {prefix} tea");
            let parsed = ReminderParser::try_parse(Some(&input), now, &TimeZone::UTC).unwrap();
            assert_eq!(parsed.text, "Tea", "input={input:?}");
        }
    }

    #[test]
    fn says_when_in_short_words() {
        let now = now_utc();
        let cases = [
            (20, "in 20 min"),
            (59, "in 59 min"),
            (85, "today at 14:30"),
            (20 * 60, "tomorrow at 09:05"),
            (3 * 24 * 60, "Fri at 13:05"),
        ];
        for (minutes, expected) in cases {
            assert_eq!(
                ReminderParser::describe(
                    now + SignedDuration::from_mins(minutes),
                    now,
                    &TimeZone::UTC
                ),
                expected
            );
        }

        let de_cases = [
            (20, "in 20 min"),
            (85, "heute um 14:30"),
            (20 * 60, "morgen um 09:05"),
            (3 * 24 * 60, "Fr um 13:05"),
        ];
        for (minutes, expected) in de_cases {
            assert_eq!(
                ReminderParser::describe_in(
                    now + SignedDuration::from_mins(minutes),
                    now,
                    &TimeZone::UTC,
                    "de"
                ),
                expected
            );
        }
    }

    #[test]
    fn keeps_them_in_order_and_takes_out_the_due_ones() {
        let t0 = t0();
        let mut list = ReminderList::new(Vec::new());
        list.add("later", t0 + SignedDuration::from_hours(2));
        list.add("soon", t0 + SignedDuration::from_mins(5));
        list.add("middle", t0 + SignedDuration::from_hours(1));

        let texts: Vec<_> = list.items().iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["soon", "middle", "later"]);
        assert!(list.take_due(t0 + SignedDuration::from_mins(4)).is_empty());
        let due: Vec<_> = list
            .take_due(t0 + SignedDuration::from_mins(5))
            .into_iter()
            .map(|r| r.text)
            .collect();
        assert_eq!(due, vec!["soon"]);
        assert_eq!(list.next().unwrap().text, "middle");
    }

    #[test]
    fn reminders_missed_while_the_pc_was_off_come_all_at_once() {
        let t0 = t0();
        let mut list = ReminderList::new(vec![
            ReminderItem::new("b", t0 - SignedDuration::from_hours(1)),
            ReminderItem::new("a", t0 - SignedDuration::from_hours(3)),
            ReminderItem::new("c", t0 + SignedDuration::from_hours(1)),
        ]);
        let due: Vec<_> = list.take_due(t0).into_iter().map(|r| r.text).collect();
        assert_eq!(due, vec!["a", "b"]);
        assert_eq!(list.items().len(), 1);
    }

    #[test]
    fn waits_until_the_next_one_but_never_longer_than_a_quarter_of_an_hour() {
        let t0 = t0();
        let mut list = ReminderList::new(Vec::new());
        assert_eq!(list.wait(t0), None);
        list.add("x", t0 + SignedDuration::from_mins(3));
        assert_eq!(list.wait(t0), Some(SignedDuration::from_mins(3)));
        assert_eq!(
            list.wait(t0 + SignedDuration::from_mins(10)),
            Some(SignedDuration::ZERO)
        );
        list.take_due(t0 + SignedDuration::from_mins(10));
        list.add("y", t0 + SignedDuration::from_hours(5));
        assert_eq!(list.wait(t0), Some(SignedDuration::from_mins(15)));
    }

    #[test]
    fn removing_by_id() {
        let t0 = t0();
        let mut list = ReminderList::new(Vec::new());
        let id = list.add("x", t0).id.clone();
        assert!(list.remove(&id));
        assert!(!list.remove(&id));
        assert!(list.items().is_empty());
    }

    #[test]
    fn reminders_survive_a_restart_through_the_settings_file() {
        let t0 = t0();
        let mut settings: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(settings.reminders);

        let mut list = ReminderList::from_settings(&settings.reminder_list);
        list.add("Dentist", t0);
        settings.reminder_list = list.to_settings();

        let json = serde_json::to_string(&settings).unwrap();
        let again: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(again.reminder_list.len(), 1);
        let restored = ReminderItem::try_from(&again.reminder_list[0]).unwrap();
        assert_eq!(restored.text, "Dentist");
        assert_eq!(restored.due, t0);

        // Default settings::Reminder ("0001-01-01T00:00:00" without Z) also parses cleanly.
        let def = settings::Reminder::default();
        assert!(ReminderItem::try_from(&def).is_ok());
    }
}

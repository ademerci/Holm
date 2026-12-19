use std::collections::HashSet;

use jiff::Timestamp;

/// Quiet hours: between two times of day (including overnight) messages stay out of the notch,
/// unless sent by a VIP (`app:<key>` or `who:<name>`).
pub struct QuietHours;

impl QuietHours {
    pub const APP_PREFIX: &'static str = "app:";
    pub const PERSON_PREFIX: &'static str = "who:";

    /// Parses `"H:mm"` or `"HH:mm"` into `(hour, minute)` (`0..24`, `0..60`). Returns `None` for `"24:00"` or invalid text.
    pub fn parse(hhmm: Option<&str>) -> Option<(u8, u8)> {
        let s = hhmm?.trim();
        let (h_str, m_str) = s.split_once(':')?;
        if !(1..=2).contains(&h_str.len())
            || m_str.len() != 2
            || !h_str.bytes().all(|b| b.is_ascii_digit())
            || !m_str.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let hour: u8 = h_str.parse().ok()?;
        let minute: u8 = m_str.parse().ok()?;
        if hour >= 24 || minute >= 60 {
            return None;
        }
        Some((hour, minute))
    }

    pub fn format(time: (u8, u8)) -> String {
        format!("{:02}:{:02}", time.0, time.1)
    }

    /// True if `now` (`(hour, minute)` or time-of-day) falls in `[from, until)`. Equal times are never quiet.
    pub fn is_quiet(from: (u8, u8), until: (u8, u8), now: (u8, u8)) -> bool {
        let f = from.0 as u16 * 60 + from.1 as u16;
        let u = until.0 as u16 * 60 + until.1 as u16;
        let n = now.0 as u16 * 60 + now.1 as u16;
        if f == u {
            return false;
        }
        if f < u {
            n >= f && n < u
        } else {
            n >= f || n < u
        }
    }

    pub fn is_vip(app: &str, title: &str, vips: &[String]) -> bool {
        for vip in vips {
            if let Some(rest) = vip.strip_prefix(Self::APP_PREFIX) {
                if rest.eq_ignore_ascii_case(app) {
                    return true;
                }
            } else if let Some(rest) = vip.strip_prefix(Self::PERSON_PREFIX)
                && Self::names(rest, title)
            {
                return true;
            }
        }
        false
    }

    /// Literal Unicode case-insensitive whole-word match (`(?<![\p{L}\p{N}])name(?![\p{L}\p{N}])`),
    /// without using `regex`.
    fn names(name: &str, title: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let needle_lower = name.to_lowercase();
        let needle_chars: Vec<char> = needle_lower.chars().collect();
        if needle_chars.is_empty() {
            return false;
        }

        let mut prev_char: Option<char> = None;
        for (start_byte, ch) in title.char_indices() {
            let prev_is_alnum = prev_char.is_some_and(char::is_alphanumeric);
            if !prev_is_alnum
                && let Some(end_byte) = match_lowercase_prefix(&title[start_byte..], &needle_chars)
            {
                let next_is_alnum = title[start_byte + end_byte..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
                if !next_is_alnum {
                    return true;
                }
            }
            prev_char = Some(ch);
        }
        false
    }

    pub fn silences(
        on: bool,
        from: Option<&str>,
        until: Option<&str>,
        now: (u8, u8),
        app: &str,
        title: &str,
        vips: &[String],
    ) -> bool {
        let (Some(start), Some(end)) = (Self::parse(from), Self::parse(until)) else {
            return false;
        };
        on && Self::is_quiet(start, end, now) && !Self::is_vip(app, title, vips)
    }

    /// People to offer as VIPs: sorted newest-first, case-insensitive deduplicated, at most `max`.
    pub fn recent_people(messages: &[(String, Timestamp)], max: usize) -> Vec<String> {
        let mut items: Vec<(&str, Timestamp)> = messages
            .iter()
            .filter_map(|(title, ts)| {
                let t = title.trim();
                if t.is_empty() { None } else { Some((t, *ts)) }
            })
            .collect();
        items.sort_by_key(|a| std::cmp::Reverse(a.1));

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (title, _) in items {
            let lower = title.to_lowercase();
            if seen.insert(lower) {
                out.push(title.to_string());
                if out.len() >= max {
                    break;
                }
            }
        }
        out
    }
}

fn match_lowercase_prefix(haystack: &str, needle_chars: &[char]) -> Option<usize> {
    let mut ni = 0usize;
    for (byte_idx, hch) in haystack.char_indices() {
        for lch in hch.to_lowercase() {
            if ni >= needle_chars.len() || lch != needle_chars[ni] {
                return None;
            }
            ni += 1;
        }
        if ni == needle_chars.len() {
            return Some(byte_idx + hch.len_utf8());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::SignedDuration;

    #[test]
    fn parses_and_rejects_times() {
        assert_eq!(QuietHours::parse(Some("22:00")), Some((22, 0)));
        assert_eq!(QuietHours::parse(Some("7:30")), Some((7, 30)));
        assert_eq!(QuietHours::parse(Some(" 00:00 ")), Some((0, 0)));
        assert_eq!(QuietHours::format((7, 0)), "07:00");

        for bad in [None, Some(""), Some("24:00"), Some("22"), Some("abc"), Some("12:60")] {
            assert_eq!(QuietHours::parse(bad), None);
        }
    }

    #[test]
    fn overnight_daytime_and_equal_windows() {
        assert!(QuietHours::is_quiet((22, 0), (7, 0), (23, 0)));
        assert!(QuietHours::is_quiet((22, 0), (7, 0), (22, 0)));
        assert!(QuietHours::is_quiet((22, 0), (7, 0), (3, 0)));
        assert!(QuietHours::is_quiet((22, 0), (7, 0), (6, 59)));
        assert!(!QuietHours::is_quiet((22, 0), (7, 0), (7, 0)));
        assert!(!QuietHours::is_quiet((22, 0), (7, 0), (12, 0)));
        assert!(!QuietHours::is_quiet((22, 0), (7, 0), (21, 59)));

        assert!(QuietHours::is_quiet((12, 0), (14, 0), (12, 30)));
        assert!(!QuietHours::is_quiet((12, 0), (14, 0), (14, 0)));
        assert!(!QuietHours::is_quiet((12, 0), (14, 0), (11, 59)));

        assert!(!QuietHours::is_quiet((8, 0), (8, 0), (8, 0)));
    }

    #[test]
    fn vip_matching_and_literal_regex_chars() {
        let vips = vec![
            "app:teams".to_string(),
            "who:Lena".to_string(),
            "who:Mum".to_string(),
        ];
        assert!(QuietHours::is_vip("teams", "Anyone", &vips));
        assert!(QuietHours::is_vip("TEAMS", "Anyone", &vips));
        assert!(QuietHours::is_vip("whatsapp", "Lena Hoffmann", &vips));
        assert!(QuietHours::is_vip("whatsapp", "Family: lena", &vips));
        assert!(QuietHours::is_vip("signal", "Mum", &vips));
        assert!(!QuietHours::is_vip("whatsapp", "Magdalena", &vips));
        assert!(!QuietHours::is_vip("whatsapp", "Mumford", &vips));
        assert!(!QuietHours::is_vip("discord", "Jonas", &vips));

        assert!(QuietHours::is_vip(
            "x",
            "Team (Berlin)",
            &["who:Team (Berlin)".to_string()]
        ));
        assert!(!QuietHours::is_vip(
            "teams",
            "Lena",
            &["who: ".to_string(), "app:".to_string(), "Lena".to_string()]
        ));

        assert!(QuietHours::silences(
            true,
            Some("22:00"),
            Some("07:00"),
            (23, 0),
            "discord",
            "Jonas",
            &vips
        ));
        assert!(!QuietHours::silences(
            false,
            Some("22:00"),
            Some("07:00"),
            (23, 0),
            "discord",
            "Jonas",
            &vips
        ));
        assert!(!QuietHours::silences(
            true,
            Some("22:00"),
            Some("07:00"),
            (23, 0),
            "teams",
            "Jonas",
            &vips
        ));
        assert!(!QuietHours::silences(
            true,
            Some("late"),
            Some("07:00"),
            (23, 0),
            "discord",
            "Jonas",
            &vips
        ));
    }

    #[test]
    fn recent_people_dedupes_newest_first() {
        let now: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
        let people = QuietHours::recent_people(
            &[
                ("Lena".to_string(), now - SignedDuration::from_mins(5)),
                ("Jonas".to_string(), now),
                ("lena".to_string(), now - SignedDuration::from_mins(1)),
                (" ".to_string(), now),
                ("Tim".to_string(), now - SignedDuration::from_hours(2)),
            ],
            2,
        );
        assert_eq!(people, vec!["Jonas", "lena"]);
    }
}

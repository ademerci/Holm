//! Badge counts from the notification database (WIN-038, C.18).

use holm_base::msg::{Mono, Wall};

use super::privacy::wall_from_filetime;

/// The query of C.18, run on Holm's own copy.
pub const QUERY: &str = "select h.PrimaryId, n.Payload, n.Id, n.ArrivalTime from Notification n join NotificationHandler h on h.RecordId = n.HandlerId where n.Type = 'badge' order by n.ArrivalTime, n.Id";

/// The text of `value="…"` in the badge XML.
pub fn badge_value(payload: &[u8]) -> Option<&str> {
    let s = std::str::from_utf8(payload).ok()?;
    let i = s.find("value=\"")? + 7;
    let end = s[i..].find('"')?;
    Some(&s[i..i + end])
}

/// A whole number of 0 or more is a count; a symbol or anything else is none.
pub fn count(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// The arrival time; before 2000 or more than a day ahead it is the time of the read.
pub fn arrival(file_time: i64, now: Wall) -> Wall {
    const Y2000: i64 = 946_684_800_000;
    if file_time <= 0 {
        return now;
    }
    let w = wall_from_filetime(file_time as u64);
    if w.0 < Y2000 || w.0 > now.0 + 86_400_000 {
        now
    } else {
        w
    }
}

/// Rows `(PrimaryId, Payload, Id, ArrivalTime)` in query order to the set; the last row per app wins (app ids ignore case).
pub fn badges(rows: &[(String, Vec<u8>, i64, i64)], now: Wall) -> Vec<(String, Option<u32>, Wall)> {
    let mut out: Vec<(String, Option<u32>, Wall)> = Vec::new();
    for (app, payload, _, at) in rows {
        let c = badge_value(payload).and_then(count);
        let e = (app.clone(), c, arrival(*at, now));
        match out.iter_mut().find(|o| o.0.eq_ignore_ascii_case(app)) {
            Some(o) => *o = e,
            None => out.push(e),
        }
    }
    out
}

/// Size and write time of the database and its log, and the first 48 bytes of `-shm`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Fingerprint {
    pub db: Option<(u64, u64)>,
    pub wal: Option<(u64, u64)>,
    pub shm_head: Vec<u8>,
}

/// When to compare and whether a new copy may be made.
#[derive(Debug, Default)]
pub struct Watch {
    last: Option<Fingerprint>,
    /// Set after a failed read: no new copy before this time.
    blocked_until: Option<Mono>,
}

pub const AFTER_EVENT_MS: [u64; 2] = [700, 2500];
pub const SAFETY_MS: u64 = 60_000;

impl Watch {
    /// Compares a fingerprint read now. Returns (send `NotificationsChanged`, make a copy and read the badges).
    pub fn compare(&mut self, fp: Fingerprint, now: Mono) -> (bool, bool) {
        if self.last.as_ref() == Some(&fp) {
            return (false, false);
        }
        let first = self.last.is_none();
        self.last = Some(fp);
        let may_copy = self.blocked_until.is_none_or(|t| now >= t);
        if may_copy {
            self.blocked_until = None;
        }
        (!first, may_copy)
    }
    /// The database was missing, locked or of another structure.
    pub fn failed(&mut self, now: Mono) {
        self.blocked_until = Some(Mono(now.0 + SAFETY_MS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ft(wall_ms: i64) -> i64 {
        (wall_ms + 11_644_473_600_000) * 10_000
    }

    #[test]
    fn recorded_database_rows() {
        let now = Wall(1_800_000_000_000);
        let rows = vec![
            (
                "App.A".to_string(),
                b"<badge value=\"2\"/>".to_vec(),
                1,
                ft(now.0 - 5000),
            ),
            (
                "Other".to_string(),
                b"<badge value=\"attention\"/>".to_vec(),
                2,
                ft(now.0 - 4000),
            ),
            (
                "app.a".to_string(),
                b"<badge value=\"3\"/>".to_vec(),
                3,
                ft(now.0 - 3000),
            ),
            ("Old".to_string(), b"<badge value=\"0\"/>".to_vec(), 4, 5),
        ];
        let b = badges(&rows, now);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0], ("app.a".to_string(), Some(3), Wall(now.0 - 3000)));
        assert_eq!(b[1].1, None);
        assert_eq!(b[2], ("Old".to_string(), Some(0), now));
        assert_eq!(count("-1"), None);
        assert_eq!(arrival(ft(now.0 + 2 * 86_400_000), now), now);
    }

    #[test]
    fn unchanged_fingerprint_makes_no_copy() {
        let mut w = Watch::default();
        let fp = |n| Fingerprint {
            db: Some((n, 1)),
            ..Default::default()
        };
        assert_eq!(w.compare(fp(1), Mono(0)), (false, true));
        for t in 1..300 {
            assert_eq!(w.compare(fp(1), Mono(t * 2000)), (false, false));
        }
        assert_eq!(w.compare(fp(2), Mono(700_000)), (true, true));
    }

    #[test]
    fn unknown_structure_no_copy_every_two_seconds() {
        let mut w = Watch::default();
        let fp = |n| Fingerprint {
            db: Some((n, 1)),
            ..Default::default()
        };
        assert_eq!(w.compare(fp(1), Mono(0)), (false, true));
        w.failed(Mono(0));
        assert_eq!(w.compare(fp(2), Mono(2000)), (true, false));
        assert_eq!(w.compare(fp(3), Mono(4000)), (true, false));
        assert_eq!(w.compare(fp(4), Mono(60_000)), (true, true));
    }
}

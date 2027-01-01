//! Shared by the tools: local calendar math on the program clock `Wall` (ms since 1970, UTC).

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// Length in UTF-16 code units.
pub fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Days since 1970-01-01 of a civil date.
#[cfg(test)]
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date of days since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// A local date and time: the wall clock with the offset of that instant added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    /// 0 is Monday, 6 is Sunday.
    pub weekday: u8,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    /// Days since 1970-01-01 of the local date.
    pub days: i64,
}

/// Local ms of a wall instant.
pub fn local_ms(wall: i64, offset_at: &dyn Fn(i64) -> i32) -> i64 {
    wall + i64::from(offset_at(wall)) * MINUTE
}

pub fn local(wall: i64, offset_at: &dyn Fn(i64) -> i32) -> Local {
    let l = local_ms(wall, offset_at);
    let days = l.div_euclid(DAY);
    let ms = l.rem_euclid(DAY);
    let (year, month, day) = civil_from_days(days);
    Local {
        year,
        month,
        day,
        weekday: (days + 3).rem_euclid(7) as u8, // 1970-01-01 was a Thursday
        hour: ms / HOUR,
        minute: ms % HOUR / MINUTE,
        second: ms % MINUTE / 1000,
        days,
    }
}

/// The wall instants whose local time is `l` (local ms), earliest first: none when a clock change
/// skips it, two when it comes twice (`tools.md` G1, *Time zone*).
pub fn resolve(l: i64, offset_at: &dyn Fn(i64) -> i32) -> Vec<i64> {
    let mut out = Vec::new();
    for probe in [l - DAY, l + DAY] {
        let t = l - i64::from(offset_at(probe)) * MINUTE;
        if local_ms(t, offset_at) == l && !out.contains(&t) {
            out.push(t);
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trip() {
        let d = days_from_civil(2026, 10, 27);
        assert_eq!(civil_from_days(d), (2026, 10, 27));
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        let t = local(d * DAY + 13 * HOUR + 5 * MINUTE, &|_| 0);
        assert_eq!((t.weekday, t.hour, t.minute), (1, 13, 5)); // a Tuesday
    }
}

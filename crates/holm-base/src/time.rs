//! Times of `formats-basics.md` section 4. A clock time is held in ticks of 100 ns since 0001-01-01T00:00:00.
//! The computer's offset is handed in as `offset_at(wall_ms) -> minutes`; nothing here asks the system.

pub const TICKS_PER_SECOND: i64 = 10_000_000;
const TICKS_PER_MINUTE: i64 = 60 * TICKS_PER_SECOND;
const TICKS_PER_DAY: i64 = 86_400 * TICKS_PER_SECOND;
/// 9999-12-31T23:59:59.9999999.
pub const MAX_TICKS: i64 = 3_155_378_975_999_999_999;
/// 1970-01-01T00:00:00.
pub const UNIX_TICKS: i64 = 621_355_968_000_000_000;

/// The zone a time holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// `DateTime` of kind UTC, written `Z`.
    Utc,
    /// `DateTimeOffset`, offset in minutes.
    Offset(i32),
    /// Local `DateTime`, with this computer's offset at that instant.
    Local(i32),
    /// Unspecified `DateTime`, no zone.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    /// Clock time in ticks since 0001-01-01.
    pub ticks: i64,
    pub zone: Zone,
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + 719_162 // days since 0001-01-01
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z - 719_162 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Days since 1970-01-01 as Gregorian `yyyy-MM-dd` (`formats-files.md` 9, `StreakDay`).
pub fn day_text(unix_days: i64) -> String {
    let (y, m, d) = civil_from_days(unix_days + 719_162);
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Date and clock time of ticks: year, month, day, hour, minute, second.
pub fn civil_of(ticks: i64) -> (i64, i64, i64, i64, i64, i64) {
    let (y, mo, d) = civil_from_days(ticks.div_euclid(TICKS_PER_DAY));
    let s = ticks.rem_euclid(TICKS_PER_DAY) / TICKS_PER_SECOND;
    (y, mo, d, s / 3600, s / 60 % 60, s % 60)
}

/// Ticks to the program clock `Wall` (ms since 1970), rounded towards the past.
pub fn ticks_to_wall(ticks: i64) -> i64 {
    (ticks - UNIX_TICKS).div_euclid(10_000)
}

/// Ticks of a date and clock time; `None` if it does not exist.
pub fn ticks_of(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64, frac: i64) -> Option<i64> {
    let ok = (1..=9999).contains(&y)
        && (1..=12).contains(&mo)
        && d >= 1
        && d <= days_in_month(y, mo)
        && h < 24
        && mi < 60
        && s < 60;
    ok.then(|| {
        days_from_civil(y, mo, d) * TICKS_PER_DAY
            + ((h * 60 + mi) * 60 + s) * TICKS_PER_SECOND
            + frac
    })
}

/// The offset of a clock time read as local time (section 4): the standard time when none or two fit.
pub fn offset_of_clock(clock: i64, offset_at: &dyn Fn(i64) -> i32) -> i32 {
    let a = offset_at(ticks_to_wall(clock - TICKS_PER_DAY));
    let b = offset_at(ticks_to_wall(clock + TICKS_PER_DAY));
    let fits = |o: i32| offset_at(ticks_to_wall(clock - o as i64 * TICKS_PER_MINUTE)) == o;
    match (fits(a), fits(b)) {
        (true, false) => a,
        (false, true) => b,
        (true, true) if a == b => a,
        _ => a.min(b),
    }
}

impl Time {
    /// The instant as `Wall`; a time without a zone is taken as local time.
    pub fn to_wall(&self, offset_at: &dyn Fn(i64) -> i32) -> i64 {
        let off = match self.zone {
            Zone::Utc => 0,
            Zone::Offset(o) | Zone::Local(o) => o,
            Zone::None => offset_of_clock(self.ticks, offset_at),
        };
        ticks_to_wall(self.ticks - off as i64 * TICKS_PER_MINUTE)
    }

    /// The text form of section 4 item 2.
    pub fn write(&self) -> String {
        let (y, mo, d) = civil_from_days(self.ticks.div_euclid(TICKS_PER_DAY));
        let t = self.ticks.rem_euclid(TICKS_PER_DAY);
        let secs = t / TICKS_PER_SECOND;
        let mut out = format!(
            "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        );
        let frac = t % TICKS_PER_SECOND;
        if frac != 0 {
            out.push('.');
            out.push_str(format!("{frac:07}").trim_end_matches('0'));
        }
        match self.zone {
            Zone::Utc => out.push('Z'),
            Zone::Offset(o) | Zone::Local(o) => {
                let a = o.abs();
                out.push_str(&format!(
                    "{}{:02}:{:02}",
                    if o < 0 { '-' } else { '+' },
                    a / 60,
                    a % 60
                ));
            }
            Zone::None => {}
        }
        out
    }

    /// Reads a time text into a `DateTimeOffset` (section 4, reading items 1 and 2).
    pub fn read_offset(text: &str, offset_at: &dyn Fn(i64) -> i32) -> Option<Time> {
        let (clock, zone) = parse(text)?;
        let off = zone.unwrap_or_else(|| offset_of_clock(clock, offset_at));
        let utc = clock - off as i64 * TICKS_PER_MINUTE;
        (0..=MAX_TICKS).contains(&utc).then_some(Time {
            ticks: clock,
            zone: Zone::Offset(off),
        })
    }

    /// Reads a time text into a `DateTime` (section 4, reading items 1 and 3).
    pub fn read_date_time(text: &str, offset_at: &dyn Fn(i64) -> i32) -> Option<Time> {
        let (clock, zone) = parse(text)?;
        let Some(off) = zone else {
            return Some(Time {
                ticks: clock,
                zone: Zone::None,
            });
        };
        let utc = clock - off as i64 * TICKS_PER_MINUTE;
        if !(0..=MAX_TICKS).contains(&utc) {
            return None;
        }
        if text.ends_with('Z') {
            return Some(Time {
                ticks: utc,
                zone: Zone::Utc,
            });
        }
        let local = offset_at(ticks_to_wall(utc));
        let ticks = (utc + local as i64 * TICKS_PER_MINUTE).clamp(0, MAX_TICKS);
        Some(Time {
            ticks,
            zone: Zone::Local(local),
        })
    }
}

/// Clock ticks and the zone offset in minutes (`Some(0)` for `Z`), or `None` when refused.
fn parse(text: &str) -> Option<(i64, Option<i32>)> {
    let b = text.as_bytes();
    let mut i = 0;
    let num = |i: &mut usize, n: usize| -> Option<i64> {
        let s = b.get(*i..*i + n)?;
        if !s.iter().all(u8::is_ascii_digit) {
            return None;
        }
        *i += n;
        Some(s.iter().fold(0, |a, &c| a * 10 + (c - b'0') as i64))
    };
    let lit = |i: &mut usize, c: u8| -> bool {
        let hit = b.get(*i) == Some(&c);
        *i += hit as usize;
        hit
    };
    let y = num(&mut i, 4)?;
    lit(&mut i, b'-').then_some(())?;
    let mo = num(&mut i, 2)?;
    lit(&mut i, b'-').then_some(())?;
    let d = num(&mut i, 2)?;
    if i == b.len() {
        return Some((ticks_of(y, mo, d, 0, 0, 0, 0)?, None));
    }
    lit(&mut i, b'T').then_some(())?;
    let h = num(&mut i, 2)?;
    lit(&mut i, b':').then_some(())?;
    let mi = num(&mut i, 2)?;
    let (mut s, mut frac) = (0, 0);
    if lit(&mut i, b':') {
        s = num(&mut i, 2)?;
        if lit(&mut i, b'.') {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let digits = &text[start..i];
            if digits.len() > 16 {
                return None;
            }
            let seven = format!("{:0<7}", &digits[..digits.len().min(7)]);
            frac = seven.parse().ok()?;
        }
    }
    let zone = match b.get(i) {
        None => None,
        Some(b'Z') => {
            i += 1;
            Some(0)
        }
        Some(&sign @ (b'+' | b'-')) => {
            i += 1;
            let hh = num(&mut i, 2)?;
            let mm = if lit(&mut i, b':') {
                num(&mut i, 2)?
            } else {
                0
            };
            let total = hh * 60 + mm;
            if mm >= 60 || total > 14 * 60 {
                return None;
            }
            Some(if sign == b'-' { -total } else { total } as i32)
        }
        _ => return None,
    };
    if i != b.len() {
        return None;
    }
    Some((ticks_of(y, mo, d, h, mi, s, frac)?, zone))
}

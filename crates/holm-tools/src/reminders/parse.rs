//! The reminder parser of TLA-024 (`tools.md` G1).

use super::MAX_INPUT;
use crate::common::{DAY, HOUR, MINUTE, local, resolve, units};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    Empty,
    /// `text` is `None` when nothing is left: the core writes the translated "Reminder".
    Ok {
        due: i64,
        text: Option<String>,
    },
    NoTime,
    Passed,
    /// Hour, minute, am/pm, digits of another script, or a sum of 0.
    NoSuchTime,
    /// Over 7 days.
    TooFar,
    /// The clock change skips it.
    Skipped,
}

const HOURS: [&str; 8] = [
    "stunden", "stunde", "std", "hours", "hour", "hrs", "hr", "h",
];
const MINUTES: [&str; 6] = ["minuten", "minute", "minutes", "mins", "min", "m"];
const SECONDS: [&str; 5] = ["sekunden", "seconds", "secs", "sec", "s"];
const DAY_WORDS: [(&str, i64); 6] = [
    ("heute", 0),
    ("today", 0),
    ("morgen", 1),
    ("tomorrow", 1),
    ("übermorgen", 2),
    ("uebermorgen", 2),
];
const LEAD: [&str; 12] = [
    "in", "um", "at", "to", "for", "für", "zum", "zur", "-", "–", ":", ",",
];
const WEEK: i64 = 7 * DAY;

fn digit(c: char) -> bool {
    c.is_numeric()
}

fn foreign(s: &[char]) -> bool {
    s.iter().any(|c| c.is_numeric() && !c.is_ascii_digit())
}

fn word_char(c: char) -> bool {
    c.is_alphabetic() || digit(c) || c == '_'
}

fn stop(c: char) -> bool {
    word_char(c) || matches!(c, ':' | '.' | ',')
}

struct Text {
    low: Vec<char>,
}

impl Text {
    fn at(&self, i: usize) -> Option<char> {
        self.low.get(i).copied()
    }

    fn bad_before(&self, i: usize) -> bool {
        i > 0 && stop(self.low[i - 1])
    }

    fn bad_after(&self, j: usize) -> bool {
        self.at(j).is_some_and(stop)
    }

    fn starts(&self, i: usize, w: &str) -> bool {
        let w: Vec<char> = w.chars().collect();
        self.low.get(i..i + w.len()) == Some(&w[..])
    }

    fn run(&self, i: usize, f: impl Fn(char) -> bool) -> usize {
        let mut j = i;
        while self.at(j).is_some_and(&f) {
            j += 1;
        }
        j
    }

    /// `in `, `um ` or `at ` at `i`: the index after its white space.
    fn prefix(&self, i: usize, words: &[&str]) -> Option<usize> {
        words
            .iter()
            .find(|w| self.starts(i, w) && self.at(i + 2).is_some_and(char::is_whitespace))
            .map(|_| i + 3)
    }
}

struct Pair {
    number: Vec<char>,
    unit: i64,
}

/// A relative time starting at `i`: its end and pairs.
fn relative_at(t: &Text, i: usize) -> Option<(usize, Vec<Pair>)> {
    if t.bad_before(i) {
        return None;
    }
    let mut j = t.prefix(i, &["in"]).unwrap_or(i);
    let mut pairs = Vec::new();
    loop {
        let k = if pairs.is_empty() {
            j
        } else {
            t.run(j, char::is_whitespace)
        };
        if !t.at(k).is_some_and(digit) {
            break;
        }
        let mut e = t.run(k, digit);
        if matches!(t.at(e), Some('.' | ',')) && t.at(e + 1).is_some_and(digit) {
            e = t.run(e + 1, digit);
        }
        let u = t.run(e, char::is_whitespace);
        let unit = [
            (HOURS.as_slice(), HOUR),
            (MINUTES.as_slice(), MINUTE),
            (SECONDS.as_slice(), 1000),
        ]
        .iter()
        .flat_map(|(ws, ms)| ws.iter().map(move |w| (*w, *ms)))
        .filter(|(w, _)| {
            let end = u + w.chars().count();
            t.starts(u, w) && !t.at(end).is_some_and(|c| c.is_alphabetic() || c == '_')
        })
        .max_by_key(|(w, _)| w.chars().count());
        let Some((w, ms)) = unit else { break };
        pairs.push(Pair {
            number: t.low[k..e].to_vec(),
            unit: ms,
        });
        j = u + w.chars().count();
    }
    (!pairs.is_empty()).then_some((j, pairs))
}

#[derive(Clone, Copy)]
enum Suffix {
    None,
    Uhr,
    Am,
    Pm,
}

struct Clock {
    end: usize,
    hour: (usize, usize),
    minute: Option<usize>,
    suffix: Suffix,
}

fn clock_at(t: &Text, i: usize) -> Option<Clock> {
    if t.bad_before(i) {
        return None;
    }
    let h = t.prefix(i, &["um", "at"]).unwrap_or(i);
    let he = t.run(h, digit);
    if !(1..=2).contains(&(he - h)) {
        return None;
    }
    let mut k = he;
    let mut minute = None;
    if matches!(t.at(k), Some(':' | '.')) && t.run(k + 1, digit) == k + 3 {
        minute = Some(k + 1);
        k += 3;
    }
    let mut suffix = Suffix::None;
    let s = if t.at(k).is_some_and(char::is_whitespace) {
        k + 1
    } else {
        k
    };
    for (w, sx) in [
        ("uhr", Suffix::Uhr),
        ("a.m.", Suffix::Am),
        ("p.m.", Suffix::Pm),
        ("am", Suffix::Am),
        ("pm", Suffix::Pm),
    ] {
        let e = s + w.chars().count();
        if t.starts(s, w) && !t.bad_after(e) {
            suffix = sx;
            k = e;
            break;
        }
    }
    if (minute.is_none() && matches!(suffix, Suffix::None)) || t.bad_after(k) {
        return None;
    }
    Some(Clock {
        end: k,
        hour: (h, he),
        minute,
        suffix,
    })
}

/// A day word right before `start` or right after `end`: its span and days ahead. The first one counts.
fn day_word(t: &Text, start: usize, end: usize) -> Option<(usize, usize, i64)> {
    let find = |w: &[char]| {
        let w: String = w.iter().collect();
        DAY_WORDS.iter().find(|(d, _)| *d == w).map(|(_, n)| *n)
    };
    // Before: letters, white space, then the time.
    let mut ws = start;
    while ws > 0 && t.low[ws - 1].is_whitespace() {
        ws -= 1;
    }
    if ws < start {
        let mut b = ws;
        while b > 0 && t.low[b - 1].is_alphabetic() {
            b -= 1;
        }
        let clean_before = b == 0 || !(digit(t.low[b - 1]) || t.low[b - 1] == '_');
        if b < ws
            && clean_before
            && let Some(n) = find(&t.low[b..ws])
        {
            return Some((b, end, n));
        }
    }
    // After: white space, letters, then no digit, `_` or apostrophe.
    let a = t.run(end, char::is_whitespace);
    if a > end {
        let e = t.run(a, char::is_alphabetic);
        let ok = !t
            .at(e)
            .is_some_and(|c| digit(c) || matches!(c, '_' | '\'' | '’'));
        if e > a
            && ok
            && let Some(n) = find(&t.low[a..e])
        {
            return Some((start, e, n));
        }
    }
    None
}

fn number(s: &[char]) -> Option<f64> {
    let s: String = s.iter().map(|&c| if c == ',' { '.' } else { c }).collect();
    s.parse().ok()
}

fn ascii_num(s: &[char]) -> i64 {
    s.iter()
        .fold(0, |a, c| a * 10 + i64::from(c.to_digit(10).unwrap_or(0)))
}

/// The text without the time: G1 / TLA-024 *The text*.
fn rest_text(orig: &[char], from: usize, to: usize) -> Option<String> {
    let s: String = orig[..from].iter().chain(&orig[to..]).collect();
    let words: Vec<&str> = s.split_whitespace().collect();
    let words = match words.split_first() {
        Some((w, rest)) if !rest.is_empty() && LEAD.contains(&w.to_lowercase().as_str()) => rest,
        _ => &words[..],
    };
    let s = words.join(" ");
    let s = s.trim_matches(|c: char| matches!(c, '-' | '–' | ':' | ',') || c.is_whitespace());
    let mut cs = s.chars();
    let first = cs.next()?;
    Some(first.to_uppercase().chain(cs).collect())
}

pub fn parse(input: &str, now: i64, offset_at: &dyn Fn(i64) -> i32) -> Parsed {
    if units(input) > MAX_INPUT {
        return Parsed::NoTime;
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Parsed::Empty;
    }
    let orig: Vec<char> = trimmed.chars().collect();
    let t = Text {
        low: orig
            .iter()
            .map(|c| {
                c.to_lowercase()
                    .next()
                    .filter(|_| c.to_lowercase().count() == 1)
                    .unwrap_or(*c)
            })
            .collect(),
    };
    let n = orig.len();
    let rel = (0..n).find_map(|i| relative_at(&t, i).map(|(e, p)| (i, e, p)));
    let limit = rel.as_ref().map_or(n, |r| r.0);
    for i in 0..limit {
        let Some(c) = clock_at(&t, i) else { continue };
        let hour_digits = &t.low[c.hour.0..c.hour.1];
        let min_digits = c.minute.map(|m| &t.low[m..m + 2]);
        if foreign(hour_digits) || min_digits.is_some_and(foreign) {
            return Parsed::NoSuchTime;
        }
        let mut hour = ascii_num(hour_digits);
        let minute = min_digits.map_or(0, ascii_num);
        match c.suffix {
            Suffix::Am | Suffix::Pm if !(1..=12).contains(&hour) => return Parsed::NoSuchTime,
            Suffix::Am => hour %= 12,
            Suffix::Pm => hour = hour % 12 + 12,
            _ => {}
        }
        if hour > 23 || minute > 59 {
            return Parsed::NoSuchTime;
        }
        let (from, to, days) = match day_word(&t, i, c.end) {
            Some((a, b, d)) => (a, b, Some(d)),
            None => (i, c.end, None),
        };
        let today = local(now, offset_at).days;
        let at = |d: i64| resolve(d * DAY + hour * HOUR + minute * MINUTE, offset_at);
        let first = at(today + days.unwrap_or(0));
        if first.is_empty() {
            return Parsed::Skipped;
        }
        let due = match first.iter().find(|&&x| x > now) {
            Some(&x) => x,
            None if days.is_some() => return Parsed::Passed,
            None => {
                let next = at(today + 1);
                match next.iter().find(|&&x| x > now).or(next.first()) {
                    Some(&x) => x,
                    None => return Parsed::Skipped,
                }
            }
        };
        return Parsed::Ok {
            due,
            text: rest_text(&orig, from, to),
        };
    }
    let Some((from, to, pairs)) = rel else {
        return Parsed::NoTime;
    };
    let mut sum = 0.0;
    for p in &pairs {
        if foreign(&p.number) {
            return Parsed::NoSuchTime;
        }
        let Some(v) = number(&p.number) else {
            return Parsed::NoSuchTime;
        };
        let ms = v * p.unit as f64;
        if ms > WEEK as f64 {
            return Parsed::TooFar;
        }
        sum += ms;
    }
    if sum > WEEK as f64 {
        return Parsed::TooFar;
    }
    if sum <= 0.0 {
        return Parsed::NoSuchTime;
    }
    Parsed::Ok {
        due: now + sum.round() as i64,
        text: rest_text(&orig, from, to),
    }
}

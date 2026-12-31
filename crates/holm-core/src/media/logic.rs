//! Pure rules of `media.md`: player choice (M2), progress (P2), volume keys (K2), equalizer (E2),
//! lyrics matching and current line (L3, L4), sleep labels (S2). No state, no time source.

use holm_platform::{PlayStatus, PlayerSnapshot, Repeat};

/// The system whose rules M2 follows (*State* `system`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum System {
    #[default]
    Windows,
    Linux,
}

fn rank(s: PlayStatus) -> u8 {
    match s {
        PlayStatus::Playing => 0,
        PlayStatus::Paused => 1,
        PlayStatus::Stopped => 2,
    }
}

/// M2: the index of the chosen player; `chosen` is the id chosen now (Linux keeps it among equals).
pub fn choose(system: System, players: &[PlayerSnapshot], chosen: Option<&str>) -> Option<usize> {
    let titled = players.iter().any(|p| !p.title.is_empty());
    let cand: Vec<usize> = (0..players.len())
        .filter(|&i| !titled || !players[i].title.is_empty())
        .collect();
    if cand.is_empty() {
        return None;
    }
    match system {
        System::Windows => {
            if !titled {
                return None;
            }
            let find = |f: &dyn Fn(&PlayerSnapshot) -> bool| {
                cand.iter().copied().find(|&i| f(&players[i]))
            };
            let st = |p: &PlayerSnapshot, s| p.status == s;
            find(&|p| p.is_current && st(p, PlayStatus::Playing))
                .or_else(|| find(&|p| st(p, PlayStatus::Playing)))
                .or_else(|| find(&|p| p.is_current && st(p, PlayStatus::Paused)))
                .or_else(|| find(&|p| st(p, PlayStatus::Paused)))
                .or_else(|| find(&|p| p.is_current))
                .or_else(|| cand.first().copied())
        }
        System::Linux => {
            let cand: Vec<usize> = if titled {
                cand
            } else {
                // Only untitled players: a playing or paused one, never a stopped one.
                cand.into_iter()
                    .filter(|&i| players[i].status != PlayStatus::Stopped)
                    .collect()
            };
            let best = cand.iter().map(|&i| rank(players[i].status)).min()?;
            let eq: Vec<usize> = cand
                .into_iter()
                .filter(|&i| rank(players[i].status) == best)
                .collect();
            eq.iter()
                .copied()
                .find(|&i| Some(players[i].id.as_str()) == chosen)
                .or_else(|| {
                    eq.iter()
                        .copied()
                        .min_by(|&a, &b| players[a].id.cmp(&players[b].id))
                })
        }
    }
}

/// P2: position now, limited to the length, moving only while playing.
pub fn position_now(p: &PlayerSnapshot, now_mono: u64) -> u64 {
    let mut pos = p.position;
    if p.status == PlayStatus::Playing {
        let speed = if p.speed <= 0.0 { 1.0 } else { p.speed };
        pos += (now_mono.saturating_sub(p.at.0) as f64 * speed) as u64;
    }
    match p.length {
        Some(l) => pos.min(l),
        None => pos,
    }
}

/// P2: `m:ss`, or `h:mm:ss` from one hour; seconds cut off.
pub fn format_time(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// P2: (position, remaining with "-"); none when the length is unknown or at most 1 s.
pub fn progress_texts(position: u64, length: Option<u64>) -> Option<(String, String)> {
    let l = length.filter(|&l| l > 1000)?;
    let p = position.min(l);
    Some((format_time(p), format!("-{}", format_time(l - p))))
}

/// P3: off, all, one, off.
pub fn next_repeat(r: Repeat) -> Repeat {
    match r {
        Repeat::Off => Repeat::All,
        Repeat::All => Repeat::One,
        Repeat::One => Repeat::Off,
    }
}

/// K2: the next even percent above or below the level rounded to a whole percent, 0..100.
pub fn volume_step(level: f32, up: bool) -> f32 {
    let cur = (level * 100.0).round() as i32;
    let next = if up {
        cur + if cur % 2 == 0 { 2 } else { 1 }
    } else {
        cur - if cur % 2 == 0 { 2 } else { 1 }
    };
    next.clamp(0, 100) as f32 / 100.0
}

/// E2: one 10 ms block. Returns the new (curve, peak).
pub fn loudness_step(rms: f32, curve: f32, peak: f32) -> (f32, f32) {
    let v = if rms.is_finite() {
        (rms * 4.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let peak = v.max(peak * 0.995).max(0.02);
    let level = if v < 0.0005 {
        0.0
    } else {
        (v / peak).powf(0.8)
    };
    let k = if level > curve { 0.7 } else { 0.15 };
    (curve + (level - curve) * k, peak)
}

/// E3: a bar's target height from the curve.
pub fn bar_target(curve: f32) -> f32 {
    0.22 + 0.78 * curve
}

/// L3: one search result: its length in ms (none: matches perfectly) and whether it has synced lyrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub length: Option<u64>,
    pub synced: bool,
}

/// L3: synced results only; the first within 1.5 s of the length, else the closest within 12 s;
/// length unknown: the first.
pub fn pick_lyrics(results: &[Candidate], length: Option<u64>) -> Option<usize> {
    let synced = (0..results.len()).filter(|&i| results[i].synced);
    let Some(len) = length else {
        return synced.clone().next();
    };
    let diff = |i: usize| results[i].length.map_or(0, |l| l.abs_diff(len));
    synced.clone().find(|&i| diff(i) <= 1500).or_else(|| {
        synced
            .filter(|&i| diff(i) <= 12_000)
            .min_by_key(|&i| diff(i))
    })
}

/// L2 (search form): the first artist, up to the first `,`, `;` or `&`.
pub fn first_artist(artist: &str) -> &str {
    let end = artist.find([',', ';', '&']).unwrap_or(artist.len());
    let a = artist[..end].trim();
    if a.is_empty() { artist.trim() } else { a }
}

/// L4: the current line index (none: "•••" before the first line) and how many of its words are lit.
pub fn current_line(
    lines: &[(u64, String)],
    position: u64,
    length: Option<u64>,
) -> (Option<usize>, usize) {
    let p = position + 120;
    let Some(i) = lines.iter().rposition(|(t, _)| *t <= p) else {
        return (None, 0);
    };
    let (stamp, text) = &lines[i];
    let n = text.split_whitespace().count();
    if n == 0 {
        return (Some(i), 0);
    }
    let gap = match lines.get(i + 1) {
        Some((next, _)) => next - stamp,
        None => length.map_or(5000, |l| l.saturating_sub(*stamp)),
    };
    let elapsed = (p - stamp) as f64;
    let lit = (n as f64 * elapsed / (0.88 * gap.max(400) as f64)).ceil() as usize;
    (Some(i), lit.clamp(1, n))
}

/// S2: minutes left rounded up; 0 means "< 1 min" (60 s or less).
pub fn sleep_minutes_left(left_ms: i64) -> u32 {
    if left_ms <= 60_000 {
        0
    } else {
        ((left_ms + 59_999) / 60_000) as u32
    }
}

/// S2: "29 min" or "< 1 min".
pub fn sleep_label(left_ms: i64) -> String {
    match sleep_minutes_left(left_ms) {
        0 => "< 1 min".into(),
        m => format!("{m} min"),
    }
}

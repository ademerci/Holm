//! Players (WIN-020, C.8, `media.md` M1): the app name from a session's app id, the ids of several sessions of one
//! app, when a burst of notices is read, and the pace of the manager's retries.

use std::time::{Duration, Instant};

/// M1 (a) to (d).
pub fn app_name(id: &str) -> String {
    let base = if let Some((package, app)) = id.split_once('!') {
        let package = package.split('_').next().unwrap_or(package);
        let part = if app.eq_ignore_ascii_case("app") || app.is_empty() {
            package
        } else {
            app
        };
        part.rsplit('.').next().unwrap_or(part).to_string()
    } else {
        super::front::program_name(id)
    };
    const KNOWN: &[(&str, &str)] = &[
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("308046B0AF4A39CB", "Firefox"),
        ("spotify", "Spotify"),
        ("spotifymusic", "Spotify"),
        ("zunemusic", "Media Player"),
        ("vlc", "VLC"),
        ("opera", "Opera"),
        ("brave", "Brave"),
        ("discord", "Discord"),
        ("applemusicwin", "Apple Music"),
        ("tidal", "TIDAL"),
        ("deezer", "Deezer"),
        ("amazonmusic", "Amazon Music"),
    ];
    if let Some((_, n)) = KNOWN.iter().find(|(k, _)| k.eq_ignore_ascii_case(&base)) {
        return n.to_string();
    }
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The ids of a listing: a second and further session of one app id get `#2`, `#3` in listing order.
pub fn ids(app_ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(app_ids.len());
    for (i, a) in app_ids.iter().enumerate() {
        let n = app_ids[..i].iter().filter(|b| *b == a).count();
        out.push(if n == 0 {
            a.clone()
        } else {
            format!("{a}#{}", n + 1)
        });
    }
    out
}

/// A burst of notices: read 120 ms after the last, at the latest 1 s after the first.
#[derive(Default, Debug)]
pub struct Settle {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Settle {
    pub const fn new() -> Self {
        Settle {
            first: None,
            last: None,
        }
    }

    pub fn notice(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// When to read; `None` with no notice waiting.
    pub fn due(&self) -> Option<Instant> {
        Some((self.last? + Duration::from_millis(120)).min(self.first? + Duration::from_secs(1)))
    }

    /// The reading starts: notices from now on make the next burst (exactly one more reading).
    pub fn take(&mut self) {
        *self = Settle::default();
    }
}

/// After the `n`-th failed attempt (from 0): 2 s, 4 s, 8 s, then every 60 s.
pub fn retry_delay(n: u32) -> Duration {
    match n {
        0 => Duration::from_secs(2),
        1 => Duration::from_secs(4),
        2 => Duration::from_secs(8),
        _ => Duration::from_secs(60),
    }
}

/// A window of `program` (file name without `.exe`) matches the app id without `.exe`, any case (C.8 `RaisePlayer`).
pub fn window_matches(app_id: &str, program: &str) -> bool {
    let id = super::front::program_name(app_id);
    !id.is_empty() && id.eq_ignore_ascii_case(program)
}

/// The timeline in 100 ns units as Windows gives it: length and position relative to the start, the position moved on
/// by the time since the system last updated it while playing (at `speed`), kept within the length.
pub fn timeline(
    start: i64,
    end: i64,
    pos: i64,
    updated: i64,
    now: i64,
    playing: bool,
    speed: f64,
) -> (Option<u64>, u64) {
    let length = (end > start).then(|| ((end - start) / 10_000) as u64);
    let mut p = (pos - start).max(0) as f64 / 10_000.0;
    if playing && updated > 0 && speed.is_finite() && speed > 0.0 {
        p += (now - updated).max(0) as f64 / 10_000.0 * speed;
    }
    let p = p as u64;
    (length, length.map_or(p, |l| p.min(l)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_follow_m1() {
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("C:\\Program Files\\VideoLAN\\vlc.exe"), "VLC");
        assert_eq!(app_name("chrome"), "Chrome");
        assert_eq!(app_name("MSEDGE.EXE"), "Edge");
        assert_eq!(
            app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Media Player"
        );
        assert_eq!(
            app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(
            app_name("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            "Apple Music"
        );
        assert_eq!(app_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(app_name("foobar2000.exe"), "Foobar2000");
        assert_eq!(app_name("Some.Thing_abc!APP"), "Thing");
        assert_eq!(app_name(""), "");
        assert_eq!(app_name("ärger.exe"), "Ärger");
    }

    #[test]
    fn second_sessions_of_one_app_are_numbered() {
        let v: Vec<String> = ["a", "b", "a", "a"].map(String::from).into();
        assert_eq!(ids(&v), ["a", "b", "a#2", "a#3"]);
    }

    #[test]
    fn a_burst_is_read_after_120_ms_quiet_or_1_s() {
        let t = Instant::now();
        let mut s = Settle::default();
        assert_eq!(s.due(), None);
        s.notice(t);
        assert_eq!(s.due(), Some(t + Duration::from_millis(120)));
        for i in 1..=20 {
            s.notice(t + Duration::from_millis(100 * i));
        }
        assert_eq!(s.due(), Some(t + Duration::from_secs(1)));
        s.take();
        assert_eq!(s.due(), None);
    }

    #[test]
    fn manager_retries_2_4_8_then_60_s() {
        let v: Vec<u64> = (0..5).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(v, [2, 4, 8, 60, 60]);
    }

    #[test]
    fn windows_match_the_app_id_without_exe() {
        assert!(window_matches("Spotify.exe", "spotify"));
        assert!(window_matches("C:\\x\\vlc.EXE", "VLC"));
        assert!(!window_matches("Spotify.exe", "spotify2"));
        assert!(!window_matches("", ""));
    }

    #[test]
    fn timeline_is_relative_to_the_start_and_moves_while_playing() {
        let s = 10_000 * 1_000; // the start at 1 s
        // 3 min long, at 1 min, updated 2 s ago, playing at speed 1.
        let (len, pos) = timeline(
            s,
            s + 1_800_000_000,
            s + 600_000_000,
            100,
            100 + 20_000_000,
            true,
            1.0,
        );
        assert_eq!((len, pos), (Some(180_000), 62_000));
        // Paused: no move. Past the end: the end. No length: none.
        assert_eq!(
            timeline(
                s,
                s + 1_800_000_000,
                s + 600_000_000,
                100,
                100 + 20_000_000,
                false,
                1.0
            )
            .1,
            60_000
        );
        assert_eq!(
            timeline(0, 10_000_000, 9_000_000, 1, 1 + 50_000_000, true, 2.0).1,
            1_000
        );
        assert_eq!(timeline(0, 0, 5_000_000, 0, 0, true, 1.0), (None, 500));
        // A position before the start reads 0.
        assert_eq!(timeline(s, s + 10, 0, 0, 0, false, 1.0).1, 0);
    }
}

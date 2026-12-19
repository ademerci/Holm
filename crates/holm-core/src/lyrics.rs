use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use jiff::SignedDuration;
use serde_json::Value;

use crate::diag::Diag;
use crate::ensure_rustls_provider;
use crate::security::{SafeDnsResolver, SecurityGuards};
use crate::web_search::uri_escape_data_string;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time: SignedDuration,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedLyrics {
    pub track_key: String,
    pub lines: Vec<LyricLine>,
}

static CACHE: LazyLock<Mutex<HashMap<String, Option<SyncedLyrics>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Fetches genuine time-synced (LRC) lyrics from LRCLIB (`https://lrclib.net`) with millisecond
/// timestamps. Never falls back to fake duration-based interpolation when synced timestamps are
/// unavailable.
pub struct LyricsService;

impl LyricsService {
    pub const MAX_RESPONSE_BYTES: usize = 512 * 1024;
    pub const MAX_CACHE_ENTRIES: usize = 64;
    pub const MAX_LINES: usize = 2000;
    pub const BASE_URL: &'static str = "https://lrclib.net";
    pub const USER_AGENT: &'static str = "Holm (+https://github.com/ademerci/Holm)";

    fn build_client(allow_loopback_when_testing: bool) -> Result<reqwest::Client, reqwest::Error> {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(SafeDnsResolver::new(allow_loopback_when_testing)))
            .user_agent(Self::USER_AGENT)
            .build()
    }

    pub fn make_track_key(title: &str, artist: &str) -> String {
        format!("{}|{}", title.trim(), artist.trim())
    }

    pub fn clean_title(title: &str) -> String {
        let cleaned = strip_suffix_noise(title).trim().to_string();
        if cleaned.is_empty() {
            title.trim().to_string()
        } else {
            cleaned
        }
    }

    /// Parses standard LRC format into sorted timestamped lines.
    /// Supports multiple timestamps per line (e.g. `[00:12.50][01:20.00]Chorus`).
    /// Returns `None` if fewer than 2 valid timestamped lines exist.
    pub fn parse_lrc(lrc: Option<&str>) -> Option<Vec<LyricLine>> {
        let lrc = lrc?;
        if lrc.trim().is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        for raw in lrc.split('\n') {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let (timestamps, stripped) = extract_timestamps(line);
            if timestamps.is_empty() {
                continue;
            }
            let text = stripped.trim().to_string();
            if text.is_empty() {
                continue;
            }
            for ts in timestamps {
                lines.push(LyricLine {
                    time: ts,
                    text: text.clone(),
                });
                if lines.len() >= Self::MAX_LINES {
                    break;
                }
            }
            if lines.len() >= Self::MAX_LINES {
                break;
            }
        }
        if lines.len() < 2 {
            return None;
        }
        lines.sort_by_key(|l| l.time);
        Some(lines)
    }

    /// Finds the active lyric line index and normalized progress `[0.0..=1.0]` within that line
    /// at `position`. Uses a 120 ms lookahead so transitions feel crisp on the beat.
    pub fn find_active(
        lines: &[LyricLine],
        position: SignedDuration,
        track_duration: SignedDuration,
    ) -> (Option<usize>, f64) {
        if lines.is_empty() {
            return (None, 0.0);
        }
        let effective = position + SignedDuration::from_millis(120);
        if effective < lines[0].time {
            return (None, 0.0);
        }

        let mut lo = 0usize;
        let mut hi = lines.len() - 1;
        let mut idx = 0usize;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            if lines[mid].time <= effective {
                idx = mid;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }

        let start = lines[idx].time;
        let end = if idx + 1 < lines.len() {
            lines[idx + 1].time
        } else if track_duration > start {
            track_duration
        } else {
            start + SignedDuration::from_secs(5)
        };
        let span_ms = ((end - start).as_secs_f64() * 1000.0).max(400.0);
        let progress = (((effective - start).as_secs_f64() * 1000.0) / (span_ms * 0.88))
            .clamp(0.0, 1.0);
        (Some(idx), progress)
    }

    pub fn build_get_url(
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration: SignedDuration,
    ) -> String {
        Self::build_get_url_with_base(Self::BASE_URL, title, artist, album, duration)
    }

    pub fn build_get_url_with_base(
        base_url: &str,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration: SignedDuration,
    ) -> String {
        let base = base_url.trim_end_matches('/');
        let mut query = format!(
            "track_name={}&artist_name={}",
            uri_escape_data_string(title),
            uri_escape_data_string(artist)
        );
        if let Some(alb) = album
            && !alb.trim().is_empty()
        {
            query.push_str("&album_name=");
            query.push_str(&uri_escape_data_string(alb));
        }
        let secs = duration.as_secs_f64();
        if secs >= 5.0 {
            let rounded = secs.round_ties_even() as i64;
            query.push_str(&format!("&duration={rounded}"));
        }
        format!("{base}/api/get?{query}")
    }

    pub fn build_search_url(title: &str, artist: &str) -> String {
        Self::build_search_url_with_base(Self::BASE_URL, title, artist)
    }

    pub fn build_search_url_with_base(base_url: &str, title: &str, artist: &str) -> String {
        let base = base_url.trim_end_matches('/');
        let primary_artist = artist
            .split([',', ';', '&'])
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or(artist);
        format!(
            "{base}/api/search?track_name={}&artist_name={}",
            uri_escape_data_string(title),
            uri_escape_data_string(primary_artist)
        )
    }

    pub fn parse_exact_response(key: &str, json: &str) -> Option<SyncedLyrics> {
        let doc: Value = serde_json::from_str(json).ok()?;
        let obj = doc.as_object()?;
        let synced = obj.get("syncedLyrics")?.as_str()?;
        let lines = Self::parse_lrc(Some(synced))?;
        Some(SyncedLyrics {
            track_key: key.to_string(),
            lines,
        })
    }

    pub fn parse_search_response(
        key: &str,
        json: &str,
        duration: SignedDuration,
    ) -> Option<SyncedLyrics> {
        let doc: Value = serde_json::from_str(json).ok()?;
        let arr = doc.as_array()?;

        let mut best_lines: Option<Vec<LyricLine>> = None;
        let mut best_diff = f64::MAX;
        let target_sec = duration.as_secs_f64();

        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(synced) = obj.get("syncedLyrics").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(parsed) = Self::parse_lrc(Some(synced)) else {
                continue;
            };

            let mut diff = 0.0;
            if target_sec >= 5.0
                && let Some(d) = obj.get("duration").and_then(|v| v.as_f64())
                && d.is_finite()
            {
                diff = (d - target_sec).abs();
            }
            if diff < best_diff {
                best_diff = diff;
                best_lines = Some(parsed);
                if diff <= 1.5 {
                    break;
                }
            }
        }

        if let Some(lines) = best_lines
            && (target_sec < 5.0 || best_diff <= 12.0)
        {
            return Some(SyncedLyrics {
                track_key: key.to_string(),
                lines,
            });
        }
        None
    }

    pub async fn fetch_async(
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration: SignedDuration,
    ) -> Option<SyncedLyrics> {
        Self::fetch_with_base_url_async(Self::BASE_URL, title, artist, album, duration, false).await
    }

    pub async fn fetch_with_base_url_async(
        base_url: &str,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration: SignedDuration,
        allow_loopback_when_testing: bool,
    ) -> Option<SyncedLyrics> {
        if title.trim().is_empty() || artist.trim().is_empty() {
            return None;
        }
        let key = Self::make_track_key(title, artist);
        let cache_key = key.to_lowercase();
        if base_url == Self::BASE_URL
            && let Some(cached) = CACHE
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&cache_key)
                .cloned()
        {
            return cached;
        }

        if !SecurityGuards::is_safe_public_https_uri(Some(base_url), allow_loopback_when_testing) {
            return None;
        }

        let client = match Self::build_client(allow_loopback_when_testing) {
            Ok(c) => c,
            Err(e) => {
                Diag::log(&format!("Lyrics fetch client: {e}"));
                return None;
            }
        };

        let result = match Self::try_get_exact_async(
            &client,
            base_url,
            &key,
            title.trim(),
            artist.trim(),
            album.map(str::trim),
            duration,
        )
        .await
        {
            Ok(Some(exact)) => Some(exact),
            Ok(None) => {
                let clean = Self::clean_title(title);
                match Self::try_search_async(
                    &client,
                    base_url,
                    &key,
                    &clean,
                    artist.trim(),
                    duration,
                )
                .await
                {
                    Ok(found) => found,
                    Err(e) => {
                        Diag::log(&format!("Lyrics fetch: {e}"));
                        return None;
                    }
                }
            }
            Err(e) => {
                Diag::log(&format!("Lyrics fetch: {e}"));
                return None;
            }
        };

        if base_url == Self::BASE_URL {
            let mut guard = CACHE.lock().unwrap_or_else(|p| p.into_inner());
            if guard.len() >= Self::MAX_CACHE_ENTRIES {
                guard.clear();
            }
            guard.insert(cache_key, result.clone());
        }
        result
    }

    pub fn clear_cache() {
        CACHE.lock().unwrap_or_else(|p| p.into_inner()).clear();
    }

    async fn try_get_exact_async(
        client: &reqwest::Client,
        base_url: &str,
        key: &str,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration: SignedDuration,
    ) -> Result<Option<SyncedLyrics>, String> {
        let url = Self::build_get_url_with_base(base_url, title, artist, album, duration);
        let res = client
            .get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(format!("LRCLIB returned {}.", res.status().as_u16()));
        }
        let Some(json) = read_bounded_string(res).await? else {
            return Ok(None);
        };
        Ok(Self::parse_exact_response(key, &json))
    }

    async fn try_search_async(
        client: &reqwest::Client,
        base_url: &str,
        key: &str,
        title: &str,
        artist: &str,
        duration: SignedDuration,
    ) -> Result<Option<SyncedLyrics>, String> {
        let url = Self::build_search_url_with_base(base_url, title, artist);
        let res = client
            .get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(format!("LRCLIB returned {}.", res.status().as_u16()));
        }
        let Some(json) = read_bounded_string(res).await? else {
            return Ok(None);
        };
        Ok(Self::parse_search_response(key, &json, duration))
    }
}

async fn read_bounded_string(mut res: reqwest::Response) -> Result<Option<String>, String> {
    if let Some(len) = res.content_length()
        && len > LyricsService::MAX_RESPONSE_BYTES as u64
    {
        return Ok(None);
    }
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if buf.len() + chunk.len() > LyricsService::MAX_RESPONSE_BYTES {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk);
    }
    if buf.is_empty() {
        return Ok(None);
    }
    Ok(String::from_utf8(buf).ok())
}

/// Extracts `\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]` tags in linear time and returns
/// `(parsed_timestamps, line_without_tags)`.
fn extract_timestamps(line: &str) -> (Vec<SignedDuration>, String) {
    let bytes = line.as_bytes();
    let mut timestamps = Vec::new();
    let mut cleaned = String::with_capacity(line.len());
    let mut pos = 0usize;
    let mut last_kept = 0usize;

    while pos < bytes.len() {
        if bytes[pos] == b'['
            && let Some((end, dur)) = parse_timestamp_at(bytes, pos)
        {
            cleaned.push_str(&line[last_kept..pos]);
            timestamps.push(dur);
            pos = end;
            last_kept = end;
            continue;
        }
        let ch_len = line[pos..].chars().next().map_or(1, char::len_utf8);
        pos += ch_len;
    }
    cleaned.push_str(&line[last_kept..]);
    (timestamps, cleaned)
}

fn parse_timestamp_at(bytes: &[u8], start: usize) -> Option<(usize, SignedDuration)> {
    let mut i = start + 1;
    let min_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() && i - min_start < 3 {
        i += 1;
    }
    if i == min_start || i >= bytes.len() || bytes[i] != b':' {
        return None;
    }
    let mins: i64 = std::str::from_utf8(&bytes[min_start..i]).ok()?.parse().ok()?;
    i += 1; // ':'

    if i + 2 > bytes.len() || !bytes[i].is_ascii_digit() || !bytes[i + 1].is_ascii_digit() {
        return None;
    }
    let secs: i64 = std::str::from_utf8(&bytes[i..i + 2]).ok()?.parse().ok()?;
    i += 2;

    let mut ms: i64 = 0;
    if i < bytes.len() && matches!(bytes[i], b'.' | b':') {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() && i - frac_start < 3 {
            i += 1;
        }
        let frac_len = i - frac_start;
        if frac_len == 0 {
            return None;
        }
        let frac: i64 = std::str::from_utf8(&bytes[frac_start..i]).ok()?.parse().ok()?;
        ms = match frac_len {
            1 => frac * 100,
            2 => frac * 10,
            _ => frac,
        };
    }

    if i >= bytes.len() || bytes[i] != b']' {
        return None;
    }
    let dur = SignedDuration::from_secs(mins * 60 + secs) + SignedDuration::from_millis(ms);
    Some((i + 1, dur))
}

/// Linear-time equivalent of C# `SuffixNoiseRegex`:
/// `\s*[\(\[](?:feat\.?|ft\.?|remaster(?:ed)?|live|deluxe|radio edit|bonus track|explicit|clean|version)[^\)\]]*[\)\]]|\s+-\s+(?:remaster(?:ed)?|live|single version|radio edit|feat\.?).*$`
fn strip_suffix_noise(input: &str) -> String {
    const BRACKET_PREFIXES: &[&str] = &[
        "feat.",
        "feat",
        "ft.",
        "ft",
        "remastered",
        "remaster",
        "live",
        "deluxe",
        "radio edit",
        "bonus track",
        "explicit",
        "clean",
        "version",
    ];
    const DASH_PREFIXES: &[&str] = &[
        "remastered",
        "remaster",
        "live",
        "single version",
        "radio edit",
        "feat.",
        "feat",
    ];

    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        let ws_len: usize = rest
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(char::len_utf8)
            .sum();
        let after_ws = &rest[ws_len..];

        // Branch 1: \s*[\(\[]<keyword>[^\)\]]*[\)\]]
        if let Some(first) = after_ws.as_bytes().first()
            && matches!(*first, b'(' | b'[')
        {
            let inner = &after_ws[1..];
            if starts_with_any_ascii_ignore_case(inner, BRACKET_PREFIXES)
                && let Some(close_rel) = inner.find([')', ']'])
            {
                i += ws_len + 1 + close_rel + 1;
                continue;
            }
        }

        // Branch 2: \s+-\s+<keyword>.*$
        if ws_len > 0 && after_ws.starts_with('-') {
            let after_dash = &after_ws[1..];
            let ws2_len: usize = after_dash
                .chars()
                .take_while(|c| c.is_whitespace())
                .map(char::len_utf8)
                .sum();
            if ws2_len > 0
                && starts_with_any_ascii_ignore_case(&after_dash[ws2_len..], DASH_PREFIXES)
            {
                break;
            }
        }

        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn starts_with_any_ascii_ignore_case(haystack: &str, prefixes: &[&str]) -> bool {
    let hb = haystack.as_bytes();
    prefixes.iter().any(|p| {
        let pb = p.as_bytes();
        hb.len() >= pb.len() && hb[..pb.len()].eq_ignore_ascii_case(pb)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::TEST_LOOPBACK_LOCK;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parse_lrc_parses_timestamps_and_multi_tag_lines() {
        let lrc = "[00:10.50]Let's catch a movie and get caught in the rain\n\
                   [00:15.20][01:02.00]Wherever you are is my favourite place\n\
                   [00:20.000]And it's a cruel world without you, baby";

        let lines = LyricsService::parse_lrc(Some(lrc)).unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].time, SignedDuration::from_millis(10_500));
        assert_eq!(
            lines[0].text,
            "Let's catch a movie and get caught in the rain"
        );
        assert_eq!(lines[1].time, SignedDuration::from_millis(15_200));
        assert_eq!(lines[2].time, SignedDuration::from_millis(20_000));
        assert_eq!(lines[3].time, SignedDuration::from_millis(62_000));
        assert_eq!(lines[3].text, "Wherever you are is my favourite place");
    }

    #[test]
    fn parse_lrc_rejects_plain_unsynced_lyrics() {
        let plain = "Line one without timestamps\nLine two without timestamps\nLine three";
        assert!(LyricsService::parse_lrc(Some(plain)).is_none());
        assert!(LyricsService::parse_lrc(Some("[00:10.00]Only one line")).is_none());
        assert!(LyricsService::parse_lrc(Some("")).is_none());
        assert!(LyricsService::parse_lrc(None).is_none());
    }

    #[test]
    fn find_active_tracks_exact_line_and_word_progress() {
        let lines =
            LyricsService::parse_lrc(Some("[00:10.00]First line here\n[00:14.00]Second line here\n[00:18.00]Third line"))
                .unwrap();

        let before = LyricsService::find_active(
            &lines,
            SignedDuration::from_secs(5),
            SignedDuration::from_mins(3),
        );
        assert_eq!(before.0, None);

        let mid = LyricsService::find_active(
            &lines,
            SignedDuration::from_secs(12),
            SignedDuration::from_mins(3),
        );
        assert_eq!(mid.0, Some(0));
        assert!((0.45..=0.75).contains(&mid.1), "progress={}", mid.1);

        let second = LyricsService::find_active(
            &lines,
            SignedDuration::from_millis(14_500),
            SignedDuration::from_mins(3),
        );
        assert_eq!(second.0, Some(1));
    }

    #[test]
    fn clean_title_strips_remaster_and_feat_suffixes() {
        assert_eq!(
            LyricsService::clean_title("Blinding Lights - Remastered 2020"),
            "Blinding Lights"
        );
        assert_eq!(
            LyricsService::clean_title("Stay (feat. Justin Bieber)"),
            "Stay"
        );
        assert_eq!(
            LyricsService::clean_title("Midnight [Deluxe Edition]"),
            "Midnight"
        );
    }

    #[test]
    fn parse_exact_response_requires_synced_lyrics() {
        let synced = r#"{"syncedLyrics":"[00:05.00]Line A\n[00:10.00]Line B"}"#;
        let parsed = LyricsService::parse_exact_response("Song|Artist", synced).unwrap();
        assert_eq!(parsed.track_key, "Song|Artist");
        assert_eq!(parsed.lines.len(), 2);

        let plain_only = r#"{"plainLyrics":"Line A\nLine B","syncedLyrics":null}"#;
        assert!(LyricsService::parse_exact_response("Song|Artist", plain_only).is_none());
        assert!(LyricsService::parse_exact_response("Song|Artist", "{not json").is_none());
    }

    #[test]
    fn parse_search_response_picks_closest_duration_within_tolerance() {
        let results = r#"[
            {"duration": 180.0, "plainLyrics": "Plain only"},
            {"duration": 220.0, "syncedLyrics": "[00:05.00]Wrong version\n[00:10.00]Too long"},
            {"duration": 184.0, "syncedLyrics": "[00:05.00]Close match\n[00:10.00]Second line"}
        ]"#;

        let matched = LyricsService::parse_search_response(
            "Song|Artist",
            results,
            SignedDuration::from_secs(180),
        )
        .unwrap();
        assert_eq!(matched.lines[0].text, "Close match");

        assert!(
            LyricsService::parse_search_response(
                "Song|Artist",
                results,
                SignedDuration::from_secs(120)
            )
            .is_none()
        );

        assert!(
            LyricsService::parse_search_response("Song|Artist", results, SignedDuration::ZERO)
                .is_some()
        );
    }

    #[test]
    fn build_urls_use_https_lrclib_and_primary_artist() {
        let get_url = LyricsService::build_get_url(
            "Song Name",
            "Artist A",
            Some("Album"),
            SignedDuration::from_millis(200_400),
        );
        assert!(get_url.starts_with("https://lrclib.net/api/get?"));
        assert!(get_url.contains("track_name=Song%20Name"));
        assert!(get_url.contains("artist_name=Artist%20A"));
        assert!(get_url.contains("album_name=Album"));
        assert!(get_url.contains("duration=200"));

        let search_url = LyricsService::build_search_url("Stay", "The Kid LAROI, Justin Bieber");
        assert!(search_url.starts_with("https://lrclib.net/api/search?"));
        assert!(search_url.contains("artist_name=The%20Kid%20LAROI"));
        assert!(!search_url.contains("Justin"));
    }

    #[test]
    fn fetch_falls_back_from_404_get_to_cleaned_search_over_loopback() {
        let _guard = TEST_LOOPBACK_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let prev = SecurityGuards::allow_loopback_for_tests();
        SecurityGuards::set_allow_loopback_for_tests(true);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                // 1. /api/get -> 404
                let (mut s1, _) = listener.accept().await.unwrap();
                let n1 = s1.read(&mut buf).await.unwrap();
                let req1 = String::from_utf8_lossy(&buf[..n1]);
                assert!(req1.contains("GET /api/get?"));
                s1.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
                let _ = s1.shutdown().await;

                // 2. /api/search -> 200 with cleaned title
                let (mut s2, _) = listener.accept().await.unwrap();
                let n2 = s2.read(&mut buf).await.unwrap();
                let req2 = String::from_utf8_lossy(&buf[..n2]);
                assert!(req2.contains("GET /api/search?track_name=Stay&artist_name=Artist"));
                let body =
                    r#"[{"duration":150.0,"syncedLyrics":"[00:01.00]Hello\n[00:04.00]World"}]"#;
                s2.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
                let _ = s2.shutdown().await;
            });

            let got = LyricsService::fetch_with_base_url_async(
                &format!("http://127.0.0.1:{port}"),
                "Stay (feat. Guest)",
                "Artist, Guest",
                None,
                SignedDuration::from_secs(150),
                true,
            )
            .await
            .unwrap();
            assert_eq!(got.lines.len(), 2);
            assert_eq!(got.lines[0].text, "Hello");

            server.await.unwrap();
        });
        SecurityGuards::set_allow_loopback_for_tests(prev);
    }
}

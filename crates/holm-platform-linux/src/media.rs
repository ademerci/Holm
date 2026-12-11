//! MPRIS2 media session monitor & control via D-Bus (`org.mpris.MediaPlayer2`).
//!
//! Includes SSRF-hardened HTTPS cover art loading (`https` + empty userinfo +
//! `SafeDnsResolver::new(false)` + `Policy::none()` + 8 MiB streaming cap) and
//! bounded `file://` / `data:;base64,` support with 3s retry cooldown.

use std::collections::HashMap;
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use holm_core::security::{SafeDnsResolver, SecurityGuards};
use holm_platform::{BoxFuture, EventHub, MediaPlatform, MediaState, MediaTimeline, Subscription};
use url::{Host, Url};
use zbus::MatchRule;
use zbus::message::Type as MessageType;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::bus::{Bus, first_string, value_bool, value_text};
use crate::file_checks;

const NAME_PREFIX: &str = "org.mpris.MediaPlayer2.";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const MAX_BASE64_CHARS: usize = MAX_COVER_BYTES.div_ceil(3) * 4;
const COVER_RETRY_DELAY_MS: i64 = 3000;
const COVER_READ_TIMEOUT: Duration = Duration::from_secs(6);

/// Monotonic clock abstraction for deterministic cover-retry cooldown tests.
pub trait Clock: Send + Sync {
    fn now_millis(&self) -> i64;
}

pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        self.origin.elapsed().as_millis() as i64
    }
}

fn cover_http_client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            holm_core::ensure_rustls_provider();
            reqwest::Client::builder()
                .dns_resolver(Arc::new(SafeDnsResolver::new(false)))
                .redirect(reqwest::redirect::Policy::none())
                .timeout(COVER_READ_TIMEOUT)
                .build()
                .ok()
        })
        .as_ref()
}

#[derive(Default)]
struct MediaInner {
    started: bool,
    players: Option<Vec<String>>,
    identities: HashMap<String, String>,
    chosen: Option<String>,
    track_id: String,
    art_url: String,
    timeline: Option<MediaTimeline>,
    cover_url: Option<String>,
    cover: Option<Vec<u8>>,
    cover_attempt_ms: Option<i64>,
    subs: Vec<Subscription>,
}

pub struct LinuxMediaPlatform {
    bus: Bus,
    clock: Arc<dyn Clock>,
    changed: EventHub<bool>,
    inner: Mutex<MediaInner>,
}

impl Default for LinuxMediaPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxMediaPlatform {
    pub fn new() -> Self {
        Self::with_bus_and_clock(Bus::session().clone(), Arc::new(SystemClock::new()))
    }

    pub fn with_bus_and_clock(bus: Bus, clock: Arc<dyn Clock>) -> Self {
        Self {
            bus,
            clock,
            changed: EventHub::new(),
            inner: Mutex::new(MediaInner::default()),
        }
    }

    pub fn fallback_name(bus_name: &str) -> String {
        let rest = bus_name.strip_prefix(NAME_PREFIX).unwrap_or(bus_name);
        let base = rest.split('.').next().unwrap_or("");
        let mut chars = base.chars();
        match chars.next() {
            Some(first) => {
                let mut out = first.to_uppercase().to_string();
                out.push_str(chars.as_str());
                out
            }
            None => String::new(),
        }
    }

    pub fn join_strings(value: &Value<'_>) -> String {
        match value {
            Value::Array(arr) => {
                let parts: Vec<String> = arr
                    .iter()
                    .map(value_text)
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                parts.join(", ")
            }
            Value::Value(inner) => Self::join_strings(inner),
            other => value_text(other),
        }
    }

    pub fn rank_player(status: &str, has_track: bool, is_chosen: bool) -> i32 {
        let base = if status == "Playing" {
            4
        } else if has_track {
            2
        } else {
            1
        };
        base + if is_chosen { 1 } else { 0 }
    }

    async fn list_players(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .bus
            .list_names()
            .await
            .into_iter()
            .filter(|n| n.starts_with(NAME_PREFIX))
            .collect();
        names.sort();
        names
    }

    async fn identity(&self, name: &str) -> String {
        {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(known) = inner.identities.get(name) {
                return known.clone();
            }
        }
        let mut id = self
            .bus
            .get_prop(name, OBJECT_PATH, ROOT_IFACE, "Identity")
            .await
            .map(|v| value_text(&v))
            .unwrap_or_default();
        if id.is_empty() {
            id = Self::fallback_name(name);
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.identities.len() > 32 {
            inner.identities.clear();
        }
        inner.identities.insert(name.to_string(), id.clone());
        id
    }

    pub async fn read_cover_for_url(&self, url: &str) -> Option<Vec<u8>> {
        if url.is_empty() {
            return None;
        }
        {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.cover_url.as_deref() == Some(url) {
                if inner.cover.is_some() {
                    return inner.cover.clone();
                }
                if let Some(last_ms) = inner.cover_attempt_ms
                    && self.clock.now_millis().saturating_sub(last_ms) < COVER_RETRY_DELAY_MS
                {
                    return None;
                }
            }
        }
        let bytes = Self::load_cover_async(url).await;
        let now_ms = self.clock.now_millis();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cover_url = Some(url.to_string());
        inner.cover = bytes.clone();
        inner.cover_attempt_ms = Some(now_ms);
        bytes
    }

    /// Loads cover art from `data:...;base64,`, bounded local `file://` (via `file_checks`), or
    /// SSRF-hardened `https://` public URLs (allowing query strings, rejecting redirects/userinfo/non-public hosts).
    pub async fn load_cover_async(raw_url: &str) -> Option<Vec<u8>> {
        if raw_url.len() >= 5 && raw_url[..5].eq_ignore_ascii_case("data:") {
            let comma = raw_url.find(',')?;
            let header = &raw_url[..comma];
            if header.len() < 7
                || !header[header.len() - 7..].eq_ignore_ascii_case(";base64")
            {
                return None;
            }
            let payload = &raw_url[comma + 1..];
            if payload.is_empty() || payload.len() > MAX_BASE64_CHARS {
                return None;
            }
            let decoded = BASE64_STD.decode(payload).ok()?;
            if decoded.is_empty() || decoded.len() > MAX_COVER_BYTES {
                return None;
            }
            return Some(decoded);
        }

        let uri = Url::parse(raw_url).ok()?;
        if uri.scheme() == "file" {
            let path = uri.to_file_path().ok()?;
            return file_checks::read_bounded_file_async(&path, MAX_COVER_BYTES, COVER_READ_TIMEOUT)
                .await;
        }

        if !is_safe_cover_https_url(&uri) {
            return None;
        }

        let client = cover_http_client()?;
        let mut response = client.get(uri).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        if let Some(len) = response.content_length()
            && len > MAX_COVER_BYTES as u64
        {
            return None;
        }
        let mut buf = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            if buf.len().saturating_add(chunk.len()) > MAX_COVER_BYTES {
                return None;
            }
            buf.extend_from_slice(&chunk);
        }
        if buf.is_empty() { None } else { Some(buf) }
    }

    fn call_chosen(&self, method: &'static str) {
        let chosen = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.chosen.clone()
        };
        let Some(player) = chosen else {
            return;
        };
        let bus = self.bus.clone();
        crate::spawn_task(async move {
            let _ = bus
                .call_no_args(&player, OBJECT_PATH, PLAYER_IFACE, method)
                .await;
        });
    }
}

/// Allows HTTPS URLs with query strings while enforcing `https` + empty userinfo + public host/IP.
fn is_safe_cover_https_url(uri: &Url) -> bool {
    if uri.scheme() != "https"
        || !uri.has_authority()
        || !uri.username().is_empty()
        || uri.password().is_some()
    {
        return false;
    }
    match uri.host() {
        Some(Host::Ipv4(v4)) => SecurityGuards::is_public_ip(Some(IpAddr::V4(v4))),
        Some(Host::Ipv6(v6)) => SecurityGuards::is_public_ip(Some(IpAddr::V6(v6))),
        Some(Host::Domain(dom)) => {
            let host = dom.trim_end_matches('.');
            if let Ok(ip) = IpAddr::from_str(host) {
                return SecurityGuards::is_public_ip(Some(ip));
            }
            let lower = host.to_ascii_lowercase();
            lower.contains('.')
                && lower != "localhost"
                && !lower.ends_with(".local")
                && !lower.ends_with(".localhost")
                && !lower.ends_with(".lan")
                && !lower.ends_with(".internal")
        }
        None => false,
    }
}

/// Coerces any D-Bus numeric `zvariant::Value` into `f64`.
pub fn number(value: &Value<'_>) -> Option<f64> {
    match value {
        Value::I64(n) => Some(*n as f64),
        Value::U64(n) => Some(*n as f64),
        Value::I32(n) => Some(*n as f64),
        Value::U32(n) => Some(*n as f64),
        Value::F64(n) => Some(*n),
        Value::U8(n) => Some(*n as f64),
        Value::I16(n) => Some(*n as f64),
        Value::U16(n) => Some(*n as f64),
        Value::Value(inner) => number(inner),
        _ => None,
    }
}

fn metadata_map<'a>(props: &'a HashMap<String, OwnedValue>) -> Option<HashMap<String, &'a Value<'a>>> {
    let val: &Value<'a> = props.get("Metadata")?;
    let dict = match val {
        Value::Dict(d) => d,
        Value::Value(inner) => match &**inner {
            Value::Dict(d) => d,
            _ => return None,
        },
        _ => return None,
    };
    let mut out = HashMap::new();
    for (k, v) in dict.iter() {
        if let Value::Str(key) = k {
            out.insert(key.to_string(), v);
        }
    }
    Some(out)
}

fn str_prop(props: &HashMap<String, OwnedValue>, key: &str) -> String {
    props.get(key).map(|v| value_text(v)).unwrap_or_default()
}

fn flag_prop(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    props
        .get(key)
        .and_then(|v| value_bool(v))
        .unwrap_or(false)
}

impl MediaPlatform for LinuxMediaPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&v| cb(v)))
    }

    fn start_async(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.started {
                    return;
                }
                inner.started = true;
            }

            let mut new_subs = Vec::new();

            if let Ok(b) = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .sender("org.freedesktop.DBus")
                .and_then(|b| b.interface("org.freedesktop.DBus"))
                .and_then(|b| b.member("NameOwnerChanged"))
            {
                let changed = self.changed.clone();
                let inner_ref = &self.inner;
                // Wait: watch_signal requires 'static closure; clear players via Arc<Mutex<...>>?
                // Let's clear players flag only if we share an Arc or let read_async refresh when empty.
                let _ = inner_ref;
                if let Some(sub) = self
                    .bus
                    .watch_signal(b.build(), move |msg| {
                        let arg0 = first_string(&msg);
                        if arg0 == ROOT_IFACE || arg0.starts_with(NAME_PREFIX) {
                            changed.emit(&true);
                        }
                    })
                    .await
                {
                    new_subs.push(sub);
                }
            }

            if let Ok(b) = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .path(OBJECT_PATH)
                .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
                .and_then(|b| b.member("PropertiesChanged"))
            {
                let changed = self.changed.clone();
                if let Some(sub) = self
                    .bus
                    .watch_signal(b.build(), move |msg| {
                        if first_string(&msg) == PLAYER_IFACE {
                            changed.emit(&true);
                        }
                    })
                    .await
                {
                    new_subs.push(sub);
                }
            }

            if let Ok(b) = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .path(OBJECT_PATH)
                .and_then(|b| b.interface(PLAYER_IFACE))
                .and_then(|b| b.member("Seeked"))
            {
                let changed = self.changed.clone();
                if let Some(sub) = self
                    .bus
                    .watch_signal(b.build(), move |_| {
                        changed.emit(&true);
                    })
                    .await
                {
                    new_subs.push(sub);
                }
            }

            {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.started {
                    inner.subs.extend(new_subs);
                }
            }
            self.changed.emit(&true);
        })
    }

    fn read_async(&self) -> BoxFuture<'_, Option<MediaState>> {
        Box::pin(async move {
            let players = self.list_players().await;
            let chosen_before = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.players = Some(players.clone());
                inner.chosen.clone()
            };

            let mut best: Option<(String, HashMap<String, OwnedValue>)> = None;
            let mut best_rank = 0;

            for name in &players {
                let props = self.bus.get_all_props(name, OBJECT_PATH, PLAYER_IFACE).await;
                if props.is_empty() {
                    continue;
                }
                let status = str_prop(&props, "PlaybackStatus");
                let has_track = metadata_map(&props)
                    .and_then(|m| m.get("xesam:title").map(|v| !value_text(v).is_empty()))
                    .unwrap_or(false);
                if status == "Stopped" && !has_track {
                    continue;
                }
                let rank = Self::rank_player(
                    &status,
                    has_track,
                    chosen_before.as_deref() == Some(name.as_str()),
                );
                if rank > best_rank {
                    best_rank = rank;
                    best = Some((name.clone(), props));
                }
            }

            let Some((found_name, props)) = best else {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.chosen = None;
                inner.timeline = None;
                inner.track_id.clear();
                inner.art_url.clear();
                return None;
            };

            let meta = metadata_map(&props).unwrap_or_default();
            let title = meta
                .get("xesam:title")
                .map(|v| value_text(v))
                .unwrap_or_default();
            let artist = meta
                .get("xesam:artist")
                .map(|v| Self::join_strings(v))
                .unwrap_or_default();
            let album = meta
                .get("xesam:album")
                .map(|v| value_text(v))
                .unwrap_or_default();
            let app = self.identity(&found_name).await;
            let is_playing = str_prop(&props, "PlaybackStatus") == "Playing";
            let shuffle = props.get("Shuffle").and_then(|v| value_bool(v));
            let repeat = match str_prop(&props, "LoopStatus").as_str() {
                "None" => Some(0),
                "Track" => Some(1),
                "Playlist" => Some(2),
                _ => None,
            };
            let can_control = !props.contains_key("CanControl") || flag_prop(&props, "CanControl");
            let rate = props
                .get("Rate")
                .and_then(|v| number(v))
                .filter(|&r| r > 0.0)
                .unwrap_or(1.0);

            let length_us = meta
                .get("mpris:length")
                .and_then(|v| number(v))
                .unwrap_or(0.0);
            let pos_us = props
                .get("Position")
                .and_then(|v| number(v))
                .unwrap_or(0.0);
            let timeline = if length_us > 0.0 {
                Some(MediaTimeline {
                    position: jiff::SignedDuration::from_micros(pos_us as i64),
                    duration: jiff::SignedDuration::from_micros(length_us as i64),
                    stamp: jiff::Timestamp::now(),
                })
            } else {
                None
            };

            let track_id = meta
                .get("mpris:trackid")
                .map(|v| value_text(v))
                .unwrap_or_default();
            let art_url = meta
                .get("mpris:artUrl")
                .map(|v| value_text(v))
                .unwrap_or_default();

            let state = MediaState {
                title,
                artist,
                album,
                app,
                app_id: found_name.clone(),
                is_playing,
                shuffle,
                repeat,
                can_shuffle: can_control && shuffle.is_some(),
                can_repeat: can_control && repeat.is_some(),
                can_seek: flag_prop(&props, "CanSeek"),
                can_previous: flag_prop(&props, "CanGoPrevious"),
                can_next: flag_prop(&props, "CanGoNext"),
                can_play_pause: flag_prop(&props, "CanPlay") || flag_prop(&props, "CanPause"),
                rate,
                timeline,
            };

            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.chosen = Some(found_name);
            inner.timeline = timeline;
            inner.track_id = track_id;
            inner.art_url = art_url;

            Some(state)
        })
    }

    fn read_timeline(&self) -> Option<MediaTimeline> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .timeline
    }

    fn read_cover_async(&self) -> BoxFuture<'_, Option<Vec<u8>>> {
        Box::pin(async move {
            let url = {
                self.inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .art_url
                    .clone()
            };
            self.read_cover_for_url(&url).await
        })
    }

    fn play_pause(&self) {
        self.call_chosen("PlayPause");
    }
    fn play(&self) {
        self.call_chosen("Play");
    }
    fn pause(&self) {
        self.call_chosen("Pause");
    }
    fn next(&self) {
        self.call_chosen("Next");
    }
    fn previous(&self) {
        self.call_chosen("Previous");
    }

    fn seek(&self, position: jiff::SignedDuration) {
        let (player, track) = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (inner.chosen.clone(), inner.track_id.clone())
        };
        let Some(player) = player else {
            return;
        };
        if !track.starts_with('/') {
            return;
        }
        let Ok(us) = i64::try_from(position.as_micros()) else {
            return;
        };
        let bus = self.bus.clone();
        crate::spawn_task(async move {
            if let Ok(path) = ObjectPath::try_from(track.as_str()) {
                let _ = bus
                    .call_unit(
                        &player,
                        OBJECT_PATH,
                        PLAYER_IFACE,
                        "SetPosition",
                        &(path, us),
                    )
                    .await;
            }
        });
    }

    fn set_shuffle(&self, on: bool) {
        let chosen = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .chosen
                .clone()
        };
        if let Some(player) = chosen {
            let bus = self.bus.clone();
            crate::spawn_task(async move {
                bus.set_prop(
                    &player,
                    OBJECT_PATH,
                    PLAYER_IFACE,
                    "Shuffle",
                    Value::Bool(on),
                )
                .await;
            });
        }
    }

    fn set_repeat(&self, mode: i32) {
        let chosen = {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .chosen
                .clone()
        };
        if let Some(player) = chosen {
            let status = match mode {
                1 => "Track",
                2 => "Playlist",
                _ => "None",
            };
            let bus = self.bus.clone();
            crate::spawn_task(async move {
                bus.set_prop(
                    &player,
                    OBJECT_PATH,
                    PLAYER_IFACE,
                    "LoopStatus",
                    Value::from(status),
                )
                .await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    use tempfile::TempDir;

    struct MockClock(AtomicI64);
    impl MockClock {
        fn new() -> Self {
            Self(AtomicI64::new(0))
        }
        fn advance_ms(&self, delta: i64) {
            self.0.fetch_add(delta, Ordering::SeqCst);
        }
    }
    impl Clock for MockClock {
        fn now_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn player_without_name_is_called_after_bus_name() {
        assert_eq!(
            LinuxMediaPlatform::fallback_name("org.mpris.MediaPlayer2.spotify"),
            "Spotify"
        );
        assert_eq!(
            LinuxMediaPlatform::fallback_name("org.mpris.MediaPlayer2.firefox.instance_1_23"),
            "Firefox"
        );
        assert_eq!(
            LinuxMediaPlatform::fallback_name("org.mpris.MediaPlayer2."),
            ""
        );
    }

    #[test]
    fn lengths_are_read_whatever_number_type_player_sends() {
        assert_eq!(number(&Value::I64(215_000_000)), Some(215_000_000.0));
        assert_eq!(number(&Value::U64(215_000_000)), Some(215_000_000.0));
        assert_eq!(number(&Value::F64(215_000_000.0)), Some(215_000_000.0));
        assert_eq!(number(&Value::U8(70)), Some(70.0));
        assert_eq!(number(&Value::from("215")), None);
    }

    #[test]
    fn artists_are_joined_and_plain_string_taken_as_is() {
        let arr: Value<'_> = vec!["A", "", "B"].into();
        assert_eq!(LinuxMediaPlatform::join_strings(&arr), "A, B");
        let single = Value::from("Solo");
        assert_eq!(LinuxMediaPlatform::join_strings(&single), "Solo");
    }

    #[test]
    fn player_ranking_prefers_playing_and_chosen_tiebreaker() {
        assert!(
            LinuxMediaPlatform::rank_player("Playing", true, false)
                > LinuxMediaPlatform::rank_player("Paused", true, true)
        );
        assert!(
            LinuxMediaPlatform::rank_player("Paused", true, true)
                > LinuxMediaPlatform::rank_player("Paused", true, false)
        );
        assert!(
            LinuxMediaPlatform::rank_player("Paused", true, false)
                > LinuxMediaPlatform::rank_player("Paused", false, false)
        );
    }

    #[tokio::test]
    async fn cover_is_read_from_file_or_data_url() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("cover with space.jpg");
        std::fs::write(&file, [1u8, 2, 3]).unwrap();
        let file_url = Url::from_file_path(&file).unwrap().to_string();

        assert_eq!(
            LinuxMediaPlatform::load_cover_async(&file_url).await,
            Some(vec![1, 2, 3])
        );
        assert_eq!(
            LinuxMediaPlatform::load_cover_async("data:image/png;base64,AQID").await,
            Some(vec![1, 2, 3])
        );
    }

    #[tokio::test]
    async fn cover_that_cannot_be_read_is_no_cover_and_rejects_unsafe_urls() {
        let bad = [
            "",
            "not a url",
            "data:image/png,plain",
            "file:///nowhere/at/all.jpg",
            "ftp://example.invalid/cover.jpg",
            "http://example.invalid/cover.jpg",
            "http://example.com/cover.jpg",
            "https://127.0.0.1/cover.jpg",
            "https://169.254.169.254/latest/meta-data/",
            "https://user:pass@example.invalid/cover.jpg",
            "https://user:pass@example.com/cover.jpg",
            "https://user@example.com/cover.jpg",
        ];
        for url in bad {
            assert_eq!(
                LinuxMediaPlatform::load_cover_async(url).await,
                None,
                "expected None for {url}"
            );
        }

        // Oversized data URI (12 MiB base64)
        let huge = format!("data:image/png;base64,{}", "A".repeat(12 * 1024 * 1024));
        assert_eq!(LinuxMediaPlatform::load_cover_async(&huge).await, None);

        // HTTPS URL with query string passes URL validator (whereas localhost/private fails)
        let with_query = Url::parse("https://i.scdn.co/image/abc?size=large").unwrap();
        assert!(is_safe_cover_https_url(&with_query));
    }

    #[tokio::test]
    async fn failed_cover_load_can_recover_after_short_cooldown() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("late-cover.jpg");
        let url = Url::from_file_path(&file).unwrap().to_string();
        let clock = Arc::new(MockClock::new());
        let platform = LinuxMediaPlatform::with_bus_and_clock(
            Bus::custom(None),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );

        assert_eq!(platform.read_cover_for_url(&url).await, None);
        std::fs::write(&file, [1u8, 2, 3]).unwrap();
        // Still within 3s cooldown: cached failure returned
        assert_eq!(platform.read_cover_for_url(&url).await, None);

        clock.advance_ms(3000);
        assert_eq!(platform.read_cover_for_url(&url).await, Some(vec![1, 2, 3]));
        std::fs::remove_file(&file).unwrap();
        clock.advance_ms(60_000);
        assert_eq!(platform.read_cover_for_url(&url).await, Some(vec![1, 2, 3]));
    }

    #[tokio::test]
    async fn linux_cover_files_must_be_regular_and_not_symlinks_or_fifos() {
        use std::ffi::CString;
        use std::os::unix::fs::symlink;

        let dir = TempDir::new().unwrap();
        let file = dir.path().join("regular.jpg");
        std::fs::write(&file, [1u8]).unwrap();
        assert!(file_checks::is_regular_file(&file, 8 * 1024 * 1024));
        assert!(!file_checks::is_regular_file(&file, 0));
        assert!(!file_checks::is_regular_file(dir.path(), 8 * 1024 * 1024));

        let link = dir.path().join("link.jpg");
        symlink(&file, &link).unwrap();
        assert!(!file_checks::is_regular_file(&link, 8 * 1024 * 1024));
        let link_url = Url::from_file_path(&link).unwrap().to_string();
        assert_eq!(LinuxMediaPlatform::load_cover_async(&link_url).await, None);

        let fifo = dir.path().join("pipe.jpg");
        let c_fifo = CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
        assert!(!file_checks::is_regular_file(&fifo, 8 * 1024 * 1024));
        let fifo_url = Url::from_file_path(&fifo).unwrap().to_string();
        assert_eq!(LinuxMediaPlatform::load_cover_async(&fifo_url).await, None);
    }
}

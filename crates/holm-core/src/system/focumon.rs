use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};
use url::Url;

use crate::diag::Diag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocumonPhase {
    Idle,
    Focus,
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocumonStatus {
    pub monster: String,
    pub image_url: Option<String>,
    pub phase: FocumonPhase,
    pub counts_down: bool,
    pub anchor: Timestamp,
    pub received: Timestamp,
}

impl FocumonStatus {
    pub const STALE_AFTER: SignedDuration = SignedDuration::from_secs(150);

    pub fn is_stale(&self, now_utc: Timestamp) -> bool {
        self.received.duration_until(now_utc) > Self::STALE_AFTER
    }

    pub fn clock(&self, now_utc: Timestamp) -> Option<SignedDuration> {
        if self.phase == FocumonPhase::Idle {
            return None;
        }
        let span = if self.counts_down {
            now_utc.duration_until(self.anchor)
        } else {
            self.anchor.duration_until(now_utc)
        };
        Some(if span < SignedDuration::ZERO {
            SignedDuration::ZERO
        } else {
            span
        })
    }
}

pub struct Focumon;

impl Focumon {
    pub const APP_URL: &'static str = "https://www.focumon.com/app";
    const MAX_NAME: usize = 40;
    const MAX_IMAGE_URL: usize = 300;
    const MAX_CLOCK_SECS: f64 = 24.0 * 3600.0;

    /// Parses one Focumon extension JSON payload (`v == 1`), enforcing JSON nesting depth `<= 4`.
    /// Returns `(Some(status), false)` for active/idle, `(None, true)` for `"gone"`, or `(None, false)` if invalid.
    pub fn try_parse(json: &str, now_utc: Timestamp) -> (Option<FocumonStatus>, bool) {
        if !json_depth_within(json, 4) {
            return (None, false);
        }
        let Ok(root) = serde_json::from_str::<Value>(json) else {
            return (None, false);
        };
        if !json_value_depth_ok(&root, 1, 4) {
            return (None, false);
        }
        let Some(obj) = root.as_object() else {
            return (None, false);
        };
        let Some(v) = obj.get("v").and_then(|v| v.as_i64()) else {
            return (None, false);
        };
        if v != 1 {
            return (None, false);
        }
        let Some(phase_str) = obj.get("phase").and_then(|v| v.as_str()) else {
            return (None, false);
        };
        let phase = match phase_str {
            "focus" => FocumonPhase::Focus,
            "break" => FocumonPhase::Break,
            "idle" => FocumonPhase::Idle,
            "gone" => return (None, true),
            _ => return (None, false),
        };

        let down = obj
            .get("down")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let mut anchor = now_utc;
        if phase != FocumonPhase::Idle {
            let Some(secs) = obj.get("seconds").and_then(|v| v.as_f64()) else {
                return (None, false);
            };
            if !secs.is_finite() || !(0.0..=Self::MAX_CLOCK_SECS).contains(&secs) {
                return (None, false);
            }
            let nanos = (secs * 1_000_000_000.0).round() as i64;
            let delta = SignedDuration::from_nanos(nanos);
            anchor = if down {
                now_utc + delta
            } else {
                now_utc - delta
            };
        }

        let monster = Self::clean(obj.get("monster").and_then(|v| v.as_str()));
        let image_url = obj
            .get("image")
            .and_then(|v| v.as_str())
            .and_then(|u| Self::safe_image(Some(u)));

        (
            Some(FocumonStatus {
                monster,
                image_url,
                phase,
                counts_down: down,
                anchor,
                received: now_utc,
            }),
            false,
        )
    }

    pub fn clean(text: Option<&str>) -> String {
        let Some(raw) = text else {
            return String::new();
        };
        if raw.trim().is_empty() {
            return String::new();
        }
        let replaced: String = raw
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let collapsed = replaced
            .split(' ')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if collapsed.chars().count() <= Self::MAX_NAME {
            collapsed
        } else {
            collapsed
                .chars()
                .take(Self::MAX_NAME)
                .collect::<String>()
                .trim_end()
                .to_string()
        }
    }

    pub fn safe_image(url: Option<&str>) -> Option<String> {
        let raw = url?;
        if raw.trim().is_empty() || raw.len() > Self::MAX_IMAGE_URL {
            return None;
        }
        if raw.contains(['?', '#', '\\'])
            || raw.contains("..")
            || raw.to_ascii_lowercase().contains("%2e")
        {
            return None;
        }
        let uri = Url::parse(raw).ok()?;
        if uri.scheme() != "https"
            || uri.port().is_some()
            || !uri.username().is_empty()
            || uri.password().is_some()
            || uri.query().is_some()
            || uri.fragment().is_some()
        {
            return None;
        }
        let host = uri.host_str()?;
        let ours = host.eq_ignore_ascii_case("focumon.com")
            || host
                .to_ascii_lowercase()
                .ends_with(".focumon.com");
        if !ours {
            return None;
        }
        let path_lower = uri.path().to_ascii_lowercase();
        let monster = path_lower.starts_with("/assets/focumon/mini/")
            || path_lower.starts_with("/assets/focumon/battle/");
        let allowed_ext = path_lower.ends_with(".png")
            || path_lower.ends_with(".webp")
            || path_lower.ends_with(".gif");
        if monster && allowed_ext {
            Some(uri.to_string())
        } else {
            None
        }
    }

    /// `"24:13"`, or `"1:02:03"` from an hour on.
    pub fn format(clock: SignedDuration) -> String {
        let secs = (clock.as_secs_f64().floor() as i64).max(0);
        let hours = secs / 3600;
        let minutes = (secs / 60) % 60;
        let rem = secs % 60;
        if hours > 0 {
            format!("{hours}:{minutes:02}:{rem:02}")
        } else {
            format!("{minutes}:{rem:02}")
        }
    }
}

fn json_depth_within(json: &str, max_depth: usize) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escape = false;
    for b in json.bytes() {
        if in_string {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    return false;
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    true
}

fn json_value_depth_ok(val: &Value, depth: usize, max_depth: usize) -> bool {
    match val {
        Value::Array(arr) => {
            if depth > max_depth {
                return false;
            }
            arr.iter()
                .all(|v| json_value_depth_ok(v, depth + 1, max_depth))
        }
        Value::Object(obj) => {
            if depth > max_depth {
                return false;
            }
            obj.values()
                .all(|v| json_value_depth_ok(v, depth + 1, max_depth))
        }
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Forbidden,
    WrongMethod,
    Malformed,
    TooBig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocumonRequest {
    pub method: String,
    pub target: String,
    pub host: Option<String>,
    pub origin: Option<String>,
    pub has_mark: bool,
    pub content_length: i32,
    pub valid: bool,
}

impl FocumonRequest {
    pub fn parse(head: &str) -> Self {
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or("");
        let parts: Vec<&str> = first.split(' ').collect();
        if parts.len() != 3 || !parts[2].starts_with("HTTP/1.") {
            return Self {
                method: String::new(),
                target: String::new(),
                host: None,
                origin: None,
                has_mark: false,
                content_length: 0,
                valid: false,
            };
        }
        let mut host = None;
        let mut origin = None;
        let mut has_mark = false;
        let mut length: i32 = -1;
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let name = name.trim();
            let value = value.trim();
            if name.eq_ignore_ascii_case("Host") {
                host = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("Origin") {
                origin = Some(value.to_string());
            } else if name.eq_ignore_ascii_case(FocumonLink::HEADER) {
                has_mark = value == "1";
            } else if name.eq_ignore_ascii_case("Content-Length") {
                length = if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
                    value.parse::<i32>().unwrap_or(-2)
                } else {
                    -2
                };
            }
        }
        Self {
            method: parts[0].to_string(),
            target: parts[1].to_string(),
            host,
            origin,
            has_mark,
            content_length: length,
            valid: true,
        }
    }
}

type UpdatedCallback = Arc<dyn Fn(FocumonStatus) + Send + Sync>;
type GoneCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Callbacks {
    updated: Vec<UpdatedCallback>,
    gone: Vec<GoneCallback>,
}

/// Loopback HTTP/1.1 server (`127.0.0.1:47631`) for the Focumon browser extension.
pub struct FocumonLink {
    port: u16,
    stop: Arc<Notify>,
    callbacks: Arc<Mutex<Callbacks>>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
    thread_handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl FocumonLink {
    pub const DEFAULT_PORT: u16 = 47631;
    pub const ROUTE_PATH: &'static str = "/focumon";
    pub const HEADER: &'static str = "X-Holm-Focumon";
    const MAX_HEAD: usize = 8 * 1024;
    const MAX_BODY: usize = 4 * 1024;
    const MAX_CLIENTS: usize = 8;
    const PATIENCE: Duration = Duration::from_secs(5);

    /// Starts listening on `127.0.0.1:port` (pass `0` for an ephemeral port).
    /// Returns `None` if the port is already bound.
    pub fn try_start(port: u16) -> Option<Self> {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        let std_listener = match StdTcpListener::bind(addr) {
            Ok(l) => l,
            Err(err) => {
                Diag::log(&format!("Focumon link: {err}"));
                return None;
            }
        };
        let actual_port = std_listener.local_addr().ok()?.port();
        if std_listener.set_nonblocking(true).is_err() {
            return None;
        }

        let stop = Arc::new(Notify::new());
        let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let callbacks = Arc::new(Mutex::new(Callbacks::default()));

        let stop_bg = Arc::clone(&stop);
        let stopped_bg = Arc::clone(&stopped);
        let cbs_bg = Arc::clone(&callbacks);

        let mut thread_handle = None;
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let Ok(tokio_listener) = TcpListener::from_std(std_listener) else {
                return None;
            };
            handle.spawn(async move {
                Self::accept_loop(tokio_listener, actual_port, stop_bg, stopped_bg, cbs_bg).await;
            });
        } else {
            let join = std::thread::Builder::new()
                .name("holm-focumon-link".to_string())
                .spawn(move || {
                    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    else {
                        return;
                    };
                    rt.block_on(async move {
                        let Ok(tokio_listener) = TcpListener::from_std(std_listener) else {
                            return;
                        };
                        Self::accept_loop(
                            tokio_listener,
                            actual_port,
                            stop_bg,
                            stopped_bg,
                            cbs_bg,
                        )
                        .await;
                    });
                })
                .ok()?;
            thread_handle = Some(join);
        }

        Some(Self {
            port: actual_port,
            stop,
            callbacks,
            stopped,
            thread_handle: Mutex::new(thread_handle),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn on_updated(&self, cb: impl Fn(FocumonStatus) + Send + Sync + 'static) {
        self.callbacks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .updated
            .push(Arc::new(cb));
    }

    pub fn on_gone(&self, cb: impl Fn() + Send + Sync + 'static) {
        self.callbacks
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .gone
            .push(Arc::new(cb));
    }

    pub fn stop(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.stop.notify_waiters();
    }

    pub fn judge(request: &FocumonRequest, port: u16) -> Verdict {
        if !request.valid {
            return Verdict::Malformed;
        }
        if request.method != "POST" {
            return Verdict::WrongMethod;
        }
        if request.target != Self::ROUTE_PATH {
            return Verdict::Forbidden;
        }
        let expected_ip = format!("127.0.0.1:{port}");
        let expected_host = format!("localhost:{port}");
        match request.host.as_deref() {
            Some(h) if h == expected_ip || h == expected_host => {}
            _ => return Verdict::Forbidden,
        }
        let origin_ok = request.origin.as_deref().is_some_and(|o| {
            o.starts_with("chrome-extension://") || o.starts_with("moz-extension://")
        });
        if !origin_ok {
            return Verdict::Forbidden;
        }
        if !request.has_mark {
            return Verdict::Forbidden;
        }
        if request.content_length == -2 || request.content_length < 0 {
            return Verdict::Malformed;
        }
        if request.content_length as usize > Self::MAX_BODY {
            Verdict::TooBig
        } else {
            Verdict::Allowed
        }
    }

    async fn accept_loop(
        listener: TcpListener,
        port: u16,
        stop: Arc<Notify>,
        stopped: Arc<std::sync::atomic::AtomicBool>,
        callbacks: Arc<Mutex<Callbacks>>,
    ) {
        let slots = Arc::new(Semaphore::new(Self::MAX_CLIENTS));
        loop {
            if stopped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            tokio::select! {
                _ = stop.notified() => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    let Ok(permit) = Arc::clone(&slots).try_acquire_owned() else {
                        drop(stream);
                        continue;
                    };
                    let cbs = Arc::clone(&callbacks);
                    tokio::spawn(async move {
                        let _permit = permit;
                        let _ = tokio::time::timeout(
                            Self::PATIENCE,
                            Self::serve_connection(stream, port, cbs),
                        ).await;
                    });
                }
            }
        }
    }

    async fn serve_connection(
        mut stream: TcpStream,
        port: u16,
        callbacks: Arc<Mutex<Callbacks>>,
    ) {
        let Some((head, leftover)) = Self::read_head(&mut stream).await else {
            let _ = Self::reply(&mut stream, 400, "Bad Request").await;
            return;
        };
        let req = FocumonRequest::parse(&head);
        match Self::judge(&req, port) {
            Verdict::Allowed => {}
            Verdict::TooBig => {
                let _ = Self::reply(&mut stream, 413, "Payload Too Large").await;
                return;
            }
            Verdict::Malformed => {
                let _ = Self::reply(&mut stream, 400, "Bad Request").await;
                return;
            }
            Verdict::WrongMethod => {
                let _ = Self::reply(&mut stream, 405, "Method Not Allowed").await;
                return;
            }
            Verdict::Forbidden => {
                let _ = Self::reply(&mut stream, 403, "Forbidden").await;
                return;
            }
        }

        let target_len = req.content_length as usize;
        let mut body = vec![0u8; target_len];
        let mut have = leftover.len().min(target_len);
        body[..have].copy_from_slice(&leftover[..have]);
        while have < target_len {
            let Ok(read) = stream.read(&mut body[have..]).await else {
                return;
            };
            if read == 0 {
                let _ = Self::reply(&mut stream, 400, "Bad Request").await;
                return;
            }
            have += read;
        }

        let Ok(body_str) = std::str::from_utf8(&body) else {
            let _ = Self::reply(&mut stream, 400, "Bad Request").await;
            return;
        };
        let (status, gone) = Focumon::try_parse(body_str, Timestamp::now());
        if let Some(st) = status {
            let list = {
                callbacks
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .updated
                    .clone()
            };
            for cb in list {
                cb(st.clone());
            }
            let _ = Self::reply(&mut stream, 204, "No Content").await;
        } else if gone {
            let list = {
                callbacks
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .gone
                    .clone()
            };
            for cb in list {
                cb();
            }
            let _ = Self::reply(&mut stream, 204, "No Content").await;
        } else {
            let _ = Self::reply(&mut stream, 400, "Bad Request").await;
        }
    }

    async fn read_head(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
        let mut buf = vec![0u8; Self::MAX_HEAD + Self::MAX_BODY];
        let mut filled = 0usize;
        while filled < Self::MAX_HEAD {
            let read = stream.read(&mut buf[filled..Self::MAX_HEAD]).await.ok()?;
            if read == 0 {
                break;
            }
            let search_from = filled.saturating_sub(3);
            filled += read;
            if let Some(pos) = buf[search_from..filled]
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
            {
                let head_end = search_from + pos;
                let head = latin1_decode(&buf[..head_end]);
                let leftover = buf[head_end + 4..filled].to_vec();
                return Some((head, leftover));
            }
        }
        None
    }

    async fn reply(stream: &mut TcpStream, status: u16, reason: &str) -> std::io::Result<()> {
        let msg = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(msg.as_bytes()).await
    }
}

impl Drop for FocumonLink {
    fn drop(&mut self) {
        self.stop();
        if let Some(join) = self
            .thread_handle
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            let _ = join.join();
        }
    }
}

fn latin1_decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn now() -> Timestamp {
        "2026-10-29T16:00:00Z".parse().unwrap()
    }

    #[test]
    fn focumon_parse_clock_clean_safe_image_and_format() {
        let t = now();
        let (st, gone) = Focumon::try_parse(
            r#"{"v":1,"phase":"focus","down":true,"seconds":1500,"monster":"Embrix","image":"https://www.focumon.com/assets/focumon/mini/124-e8d047c8.png"}"#,
            t,
        );
        assert!(!gone);
        let st = st.unwrap();
        assert_eq!(st.phase, FocumonPhase::Focus);
        assert_eq!(st.monster, "Embrix");
        assert_eq!(
            st.image_url.as_deref(),
            Some("https://www.focumon.com/assets/focumon/mini/124-e8d047c8.png")
        );
        assert_eq!(st.clock(t), Some(SignedDuration::from_secs(1500)));
        assert_eq!(
            st.clock(t + SignedDuration::from_secs(300)),
            Some(SignedDuration::from_secs(1200))
        );
        assert_eq!(
            st.clock(t + SignedDuration::from_hours(1)),
            Some(SignedDuration::ZERO)
        );
        assert!(!st.is_stale(t + SignedDuration::from_secs(100)));
        assert!(st.is_stale(t + SignedDuration::from_secs(151)));

        let (idle, g2) = Focumon::try_parse(r#"{"v":1,"phase":"idle","monster":"Embrix"}"#, t);
        assert!(!g2);
        assert_eq!(idle.unwrap().clock(t), None);

        // Count-up (`down: false`) advances forward
        let (up_st, up_gone) =
            Focumon::try_parse(r#"{"v":1,"phase":"focus","down":false,"seconds":90}"#, t);
        assert!(!up_gone);
        let up_st = up_st.unwrap();
        assert!(!up_st.counts_down);
        assert_eq!(up_st.clock(t), Some(SignedDuration::from_secs(90)));
        assert_eq!(
            up_st.clock(t + SignedDuration::from_secs(60)),
            Some(SignedDuration::from_secs(150))
        );

        // Depth <= 4 with scalar leaves succeeds consistently with empty depth-4 containers
        let (d4_empty, _) = Focumon::try_parse(r#"{"v":1,"phase":"idle","x":[[[]]]}"#, t);
        assert!(d4_empty.is_some());
        let (d4_scalar, _) = Focumon::try_parse(r#"{"v":1,"phase":"idle","x":[[[1]]]}"#, t);
        assert!(d4_scalar.is_some());

        let (gone_st, g3) = Focumon::try_parse(r#"{"v":1,"phase":"gone"}"#, t);
        assert!(gone_st.is_none());
        assert!(g3);

        // Bad payloads including depth > 4 (5-deep and 7-deep containers)
        for bad in [
            "",
            "not json",
            "[]",
            r#"{"phase":"focus","down":true,"seconds":10}"#,
            r#"{"v":2,"phase":"focus","down":true,"seconds":10}"#,
            r#"{"v":1,"phase":"sleeping"}"#,
            r#"{"v":1,"phase":"focus","down":true}"#,
            r#"{"v":1,"phase":"focus","down":true,"seconds":-5}"#,
            r#"{"v":1,"phase":"focus","down":true,"seconds":999999999}"#,
            r#"{"v":1,"phase":"focus","down":true,"seconds":"10"}"#,
            r#"{"v":1,"phase":"idle","x":[[[[]]]]}"#,
            r#"{"v":1,"phase":"idle","x":[[[[1]]]]}"#,
            r#"{"v":1,"phase":"focus","down":true,"seconds":10,"x":[[[[[[1]]]]]]}"#,
        ] {
            let (s, g) = Focumon::try_parse(bad, t);
            assert!(s.is_none(), "expected None for {bad}");
            assert!(!g);
        }

        // Bad image dropped while valid status preserved
        let (st_bad_img, _) = Focumon::try_parse(
            r#"{"v":1,"phase":"idle","monster":"Embrix","image":"https://elsewhere.example/a.png"}"#,
            t,
        );
        let st_bad_img = st_bad_img.unwrap();
        assert_eq!(st_bad_img.image_url, None);
        assert_eq!(st_bad_img.monster, "Embrix");

        assert_eq!(Focumon::clean(Some("  Two\r\nLines\tLong ")), "Two Lines Long");
        assert_eq!(Focumon::clean(Some(&"A".repeat(200))).len(), 40);

        assert_eq!(Focumon::format(SignedDuration::from_secs(1453)), "24:13");
        assert_eq!(Focumon::format(SignedDuration::from_secs(3723)), "1:02:03");

        // SafeImage vectors
        for (url, ok) in [
            ("https://www.focumon.com/assets/focumon/mini/124-e8d047c8.png", true),
            ("https://www.focumon.com/assets/focumon/battle/124-460dc07e.png", true),
            ("https://cdn.focumon.com/assets/focumon/mini/1-abc.png", true),
            ("https://www.focumon.com/assets/logo/active-2f9cbc6b.png", false),
            ("https://www.focumon.com/assets/app/desktop_app-51314787.png", false),
            ("http://www.focumon.com/assets/focumon/mini/1.png", false),
            ("https://focumon.com.evil.example/assets/focumon/mini/1.png", false),
            ("https://evilfocumon.com/assets/focumon/mini/1.png", false),
            ("https://user:pass@www.focumon.com/assets/focumon/mini/1.png", false),
            ("https://www.focumon.com:8443/assets/focumon/mini/1.png", false),
            ("file:///C:/secret.png", false),
            // Query, fragment, traversal and non-image extensions
            ("https://www.focumon.com/assets/focumon/mini/124-abc.png", true),
            ("https://cdn.focumon.com/assets/focumon/battle/99.webp", true),
            ("https://www.focumon.com/assets/focumon/mini/7.gif", true),
            ("https://www.focumon.com/assets/focumon/mini/124.png?redirect=evil", false),
            ("https://www.focumon.com/assets/focumon/mini/124.png#frag", false),
            ("https://www.focumon.com/assets/focumon/mini/../logo/a.png", false),
            ("https://www.focumon.com/assets/focumon/mini/%2e%2e/logo/a.png", false),
            ("https://www.focumon.com/assets/focumon/mini/%2E%2E/logo/a.png", false),
            ("https://www.focumon.com/assets/focumon/mini\\124.png", false),
            ("https://www.focumon.com/assets/focumon/mini/124.svg", false),
            ("https://www.focumon.com/assets/focumon/mini/124.html", false),
            ("https://www.focumon.com/assets/focumon/mini/124", false),
        ] {
            assert_eq!(Focumon::safe_image(Some(url)).is_some(), ok, "url={url}");
        }
    }

    async fn send_raw(port: u16, raw: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(raw.as_bytes()).await.unwrap();
        let mut buf = [0u8; 512];
        let n = s.read(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf[..n])
            .split("\r\n")
            .next()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn live_focumon_link_loopback_validation() {
        let link = FocumonLink::try_start(0).unwrap();
        let port = link.port();
        // Second listener on busy port fails cleanly
        assert!(FocumonLink::try_start(port).is_none());

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        link.on_updated(move |st| {
            let _ = tx.send(st);
        });
        let gone_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let gf = Arc::clone(&gone_flag);
        link.on_gone(move || {
            gf.store(true, std::sync::atomic::Ordering::SeqCst);
        });

        let body = r#"{"v":1,"phase":"focus","down":true,"seconds":1500,"monster":"Embrix","image":"https://www.focumon.com/assets/focumon/mini/124-e8d047c8.png"}"#;
        let reply = send_raw(
            port,
            &format!(
                "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abcdefghijklmnop\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(reply, "HTTP/1.1 204 No Content");
        let st = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(st.monster, "Embrix");

        // Gone via localhost + moz-extension
        let gone_body = r#"{"v":1,"phase":"gone"}"#;
        let reply2 = send_raw(
            port,
            &format!(
                "POST /focumon HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: moz-extension://1234\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{gone_body}",
                gone_body.len()
            ),
        )
        .await;
        assert_eq!(reply2, "HTTP/1.1 204 No Content");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(gone_flag.load(std::sync::atomic::Ordering::SeqCst));

        // Rejected cases: 403, 405, 413, 400
        let r_web = send_raw(
            port,
            &format!(
                "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://www.focumon.com\r\nX-Holm-Focumon: 1\r\nContent-Length: 21\r\n\r\n{{\"v\":1,\"phase\":\"idle\"}}"
            ),
        )
        .await;
        assert_eq!(r_web, "HTTP/1.1 403 Forbidden");

        let r_get = send_raw(
            port,
            &format!(
                "GET /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(r_get, "HTTP/1.1 405 Method Not Allowed");

        let r_big = send_raw(
            port,
            &format!(
                "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: 4097\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(r_big, "HTTP/1.1 413 Payload Too Large");

        let r_bad = send_raw(
            port,
            &format!(
                "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: 8\r\n\r\nnot json"
            ),
        )
        .await;
        assert_eq!(r_bad, "HTTP/1.1 400 Bad Request");
    }

    fn sample_req() -> FocumonRequest {
        FocumonRequest {
            method: "POST".to_string(),
            target: "/focumon".to_string(),
            host: Some("127.0.0.1:47631".to_string()),
            origin: Some("chrome-extension://abc".to_string()),
            has_mark: true,
            content_length: 50,
            valid: true,
        }
    }

    #[test]
    fn judge_and_request_parse_cover_all_verdict_branches() {
        const PORT: u16 = 47631;

        assert_eq!(FocumonLink::judge(&sample_req(), PORT), Verdict::Allowed);

        let mut localhost = sample_req();
        localhost.host = Some("localhost:47631".to_string());
        localhost.origin = Some("moz-extension://xyz".to_string());
        assert_eq!(FocumonLink::judge(&localhost, PORT), Verdict::Allowed);

        // WrongMethod: GET and OPTIONS
        let mut get_req = sample_req();
        get_req.method = "GET".to_string();
        assert_eq!(FocumonLink::judge(&get_req, PORT), Verdict::WrongMethod);
        let mut opt_req = sample_req();
        opt_req.method = "OPTIONS".to_string();
        assert_eq!(FocumonLink::judge(&opt_req, PORT), Verdict::WrongMethod);

        // Forbidden: target != /focumon
        let mut bad_target = sample_req();
        bad_target.target = "/other".to_string();
        assert_eq!(FocumonLink::judge(&bad_target, PORT), Verdict::Forbidden);

        // Forbidden: bad or missing Host
        for bad_host in [Some("evil.example"), Some("127.0.0.1:1234"), None] {
            let mut r = sample_req();
            r.host = bad_host.map(str::to_string);
            assert_eq!(FocumonLink::judge(&r, PORT), Verdict::Forbidden);
        }

        // Forbidden: bad or missing Origin
        for bad_origin in [
            Some("https://www.focumon.com"),
            Some("https://evil.example"),
            Some("null"),
            None,
        ] {
            let mut r = sample_req();
            r.origin = bad_origin.map(str::to_string);
            assert_eq!(FocumonLink::judge(&r, PORT), Verdict::Forbidden);
        }

        // Forbidden: missing X-Holm-Focumon
        let mut no_mark = sample_req();
        no_mark.has_mark = false;
        assert_eq!(FocumonLink::judge(&no_mark, PORT), Verdict::Forbidden);

        // TooBig & Malformed content_length (-1 missing, -2 non-numeric, invalid request)
        let mut too_big = sample_req();
        too_big.content_length = 4097;
        assert_eq!(FocumonLink::judge(&too_big, PORT), Verdict::TooBig);

        for len in [-1, -2] {
            let mut r = sample_req();
            r.content_length = len;
            assert_eq!(FocumonLink::judge(&r, PORT), Verdict::Malformed);
        }

        let mut invalid = sample_req();
        invalid.valid = false;
        assert_eq!(FocumonLink::judge(&invalid, PORT), Verdict::Malformed);

        // FocumonRequest::parse cases
        let parsed = FocumonRequest::parse(
            "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\norigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\ncontent-length: 12\r\nAccept: */*",
        );
        assert!(parsed.valid);
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.target, "/focumon");
        assert_eq!(parsed.host.as_deref(), Some("127.0.0.1:47631"));
        assert_eq!(parsed.origin.as_deref(), Some("chrome-extension://abc"));
        assert!(parsed.has_mark);
        assert_eq!(parsed.content_length, 12);

        let missing_len = FocumonRequest::parse("POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631");
        assert!(missing_len.valid);
        assert_eq!(missing_len.content_length, -1);

        let bad_len = FocumonRequest::parse(
            "POST /focumon HTTP/1.1\r\nContent-Length: abc",
        );
        assert!(bad_len.valid);
        assert_eq!(bad_len.content_length, -2);

        assert!(!FocumonRequest::parse("nonsense").valid);
        assert!(!FocumonRequest::parse("GET /focumon HTTP/2.0").valid);
    }
}

use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use thiserror::Error;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::ensure_rustls_provider;
use crate::security::{SafeDnsResolver, SecurityGuards};

#[derive(Debug, Error)]
pub enum SpeedTestError {
    #[error("{0}")]
    Http(#[from] reqwest::Error),
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedPhase {
    Ping,
    Download,
    Upload,
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedProgress {
    pub phase: SpeedPhase,
    pub ping_ms: Option<f64>,
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    pub public_ip: Option<String>,
    pub server: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkLink {
    pub is_wifi: bool,
    pub ssid: Option<String>,
    pub signal_bars: Option<i32>,
    pub link_bits_per_second: u64,
    pub adapter_id: Option<String>,
}

/// Cloudflare public speed test runner & pure math/formatting helpers.
pub struct SpeedTest;

impl SpeedTest {
    pub const SERVER: &'static str = "https://speed.cloudflare.com/";
    pub const PHASE_TIME: Duration = Duration::from_secs(7);
    pub const WARMUP: Duration = Duration::from_millis(1500);
    pub const PING_TIMEOUT: Duration = Duration::from_secs(5);
    pub const MAX_BYTES_PER_PHASE: i64 = 300_000_000;
    pub const STREAMS: usize = 4;
    pub const PINGS: usize = 8;
    pub const DOWN_CHUNK: usize = 25_000_000;
    pub const UP_CHUNK: usize = 8_000_000;

    /// Loopback is accepted only for a test server given as `url`, never for [`Self::SERVER`].
    fn client(url: &str) -> reqwest::Client {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .pool_idle_timeout(Duration::from_secs(120))
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(
                SecurityGuards::is_loopback_literal_url(url),
            )))
            .connect_timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(Self::STREAMS)
            .user_agent("Holm (+https://github.com/ademerci/Holm)")
            .build()
            .expect("reqwest speedtest client")
    }

    pub async fn run_async(
        progress: Option<&mut (dyn FnMut(&SpeedProgress) + Send)>,
    ) -> Result<SpeedProgress, SpeedTestError> {
        Self::run_with_base_async(Self::SERVER, progress).await
    }

    pub async fn run_with_base_async(
        base: &str,
        progress: Option<&mut (dyn FnMut(&SpeedProgress) + Send)>,
    ) -> Result<SpeedProgress, SpeedTestError> {
        Self::run_with_config_async(
            base,
            Self::PHASE_TIME,
            Self::MAX_BYTES_PER_PHASE,
            Self::DOWN_CHUNK,
            Self::UP_CHUNK,
            progress,
        )
        .await
    }

    pub async fn run_with_config_async(
        base: &str,
        phase_time: Duration,
        max_bytes_per_phase: i64,
        down_chunk: usize,
        up_chunk: usize,
        mut progress: Option<&mut (dyn FnMut(&SpeedProgress) + Send)>,
    ) -> Result<SpeedProgress, SpeedTestError> {
        let base = if base.ends_with('/') {
            base.to_string()
        } else {
            format!("{base}/")
        };
        if let Some(ref mut cb) = progress {
            cb(&SpeedProgress {
                phase: SpeedPhase::Ping,
                ping_ms: None,
                down_mbps: None,
                up_mbps: None,
                public_ip: None,
                server: None,
            });
        }
        let (ping, ip, server) = Self::ping_async(&base).await?;
        if let Some(ref mut cb) = progress {
            cb(&SpeedProgress {
                phase: SpeedPhase::Download,
                ping_ms: Some(ping),
                down_mbps: Some(0.0),
                up_mbps: None,
                public_ip: ip.clone(),
                server: server.clone(),
            });
        }

        let down_url = format!("{base}__down?bytes={down_chunk}");
        let down = Self::measure_download_async(&down_url, phase_time, max_bytes_per_phase, |live| {
            if let Some(ref mut cb) = progress {
                cb(&SpeedProgress {
                    phase: SpeedPhase::Download,
                    ping_ms: Some(ping),
                    down_mbps: Some(live),
                    up_mbps: None,
                    public_ip: ip.clone(),
                    server: server.clone(),
                });
            }
        })
        .await?;

        if let Some(ref mut cb) = progress {
            cb(&SpeedProgress {
                phase: SpeedPhase::Upload,
                ping_ms: Some(ping),
                down_mbps: Some(down),
                up_mbps: Some(0.0),
                public_ip: ip.clone(),
                server: server.clone(),
            });
        }

        let up_url = format!("{base}__up");
        let up = Self::measure_upload_async(&up_url, phase_time, max_bytes_per_phase, up_chunk, |live| {
            if let Some(ref mut cb) = progress {
                cb(&SpeedProgress {
                    phase: SpeedPhase::Upload,
                    ping_ms: Some(ping),
                    down_mbps: Some(down),
                    up_mbps: Some(live),
                    public_ip: ip.clone(),
                    server: server.clone(),
                });
            }
        })
        .await?;

        let done = SpeedProgress {
            phase: SpeedPhase::Done,
            ping_ms: Some(ping),
            down_mbps: Some(down),
            up_mbps: Some(up),
            public_ip: ip,
            server,
        };
        if let Some(ref mut cb) = progress {
            cb(&done);
        }
        Ok(done)
    }

    async fn ping_async(
        base: &str,
    ) -> Result<(f64, Option<String>, Option<String>), SpeedTestError> {
        let client = Self::client(base);
        let url = format!("{base}__down?bytes=0");
        let mut times = Vec::with_capacity(Self::PINGS);
        let mut ip: Option<String> = None;
        let mut server: Option<String> = None;
        for i in 0..=Self::PINGS {
            let start = Instant::now();
            let resp = match client
                .get(&url)
                .timeout(Self::PING_TIMEOUT)
                .send()
                .await
            {
                Ok(r) => r.error_for_status()?,
                Err(e) if e.is_timeout() => {
                    return Err(SpeedTestError::Message(
                        "The speed test server didn't answer – check your connection and try again."
                            .to_string(),
                    ));
                }
                Err(e) => return Err(SpeedTestError::Http(e)),
            };
            let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
            if i > 0 {
                times.push(elapsed_ms);
            }
            if let Some(v) = resp.headers().get("cf-meta-ip").and_then(|h| h.to_str().ok())
                && IpAddr::from_str(v).is_ok()
            {
                ip = Some(v.to_string());
            }
            if let Some(v) = resp.headers().get("cf-ray").and_then(|h| h.to_str().ok())
                && let Some(s) = Self::server_of(Some(v))
            {
                server = Some(s);
            }
        }
        Ok((Self::median(&times), ip, server))
    }

    async fn measure_download_async(
        url: &str,
        phase_time: Duration,
        max_bytes: i64,
        mut live: impl FnMut(f64),
    ) -> Result<f64, SpeedTestError> {
        let counter = Arc::new(AtomicI64::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_notify = Arc::new(Notify::new());
        let first_error: Arc<Mutex<Option<SpeedTestError>>> = Arc::new(Mutex::new(None));
        let start = Instant::now();
        let deadline = tokio::time::Instant::from_std(start + phase_time);

        let mut join_set = JoinSet::new();
        for _ in 0..Self::STREAMS {
            let c = Arc::clone(&counter);
            let cancel_flag = Arc::clone(&cancelled);
            let notify = Arc::clone(&cancel_notify);
            let err_slot = Arc::clone(&first_error);
            let u = url.to_string();
            join_set.spawn(async move {
                let client = Self::client(&u);
                tokio::select! {
                    _ = notify.notified() => {}
                    _ = async {
                        while !cancel_flag.load(Ordering::Relaxed)
                            && c.load(Ordering::Relaxed) < max_bytes
                        {
                            let resp = match client.get(&u).send().await {
                                Ok(r) => match r.error_for_status() {
                                    Ok(ok) => ok,
                                    Err(e) => {
                                        record_first_error(&err_slot, SpeedTestError::Http(e));
                                        break;
                                    }
                                },
                                Err(e) => {
                                    if !cancel_flag.load(Ordering::Relaxed) {
                                        record_first_error(&err_slot, SpeedTestError::Http(e));
                                    }
                                    break;
                                }
                            };
                            let mut resp = resp;
                            let mut chunk_total = 0usize;
                            loop {
                                if cancel_flag.load(Ordering::Relaxed)
                                    || c.load(Ordering::Relaxed) >= max_bytes
                                {
                                    break;
                                }
                                match resp.chunk().await {
                                    Ok(Some(chunk)) => {
                                        chunk_total += chunk.len();
                                        if chunk_total > Self::DOWN_CHUNK + 1024 * 1024 {
                                            record_first_error(
                                                &err_slot,
                                                SpeedTestError::Message(
                                                    "Speed test download exceeded chunk limit."
                                                        .to_string(),
                                                ),
                                            );
                                            return;
                                        }
                                        let prev = c.fetch_add(chunk.len() as i64, Ordering::Relaxed);
                                        if prev + (chunk.len() as i64) >= max_bytes {
                                            cancel_flag.store(true, Ordering::Relaxed);
                                            notify.notify_waiters();
                                            break;
                                        }
                                    }
                                    Ok(None) => break,
                                    Err(e) => {
                                        if !cancel_flag.load(Ordering::Relaxed) {
                                            record_first_error(&err_slot, SpeedTestError::Http(e));
                                        }
                                        return;
                                    }
                                }
                            }
                        }
                    } => {}
                }
            });
        }

        let mut warm_bytes = -1i64;
        let mut warm_time = Duration::ZERO;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tick.tick().await; // consume immediate initial tick

        loop {
            if tokio::time::Instant::now() >= deadline
                || counter.load(Ordering::Relaxed) >= max_bytes
                || join_set.is_empty()
            {
                break;
            }
            tokio::select! {
                _ = tokio::time::sleep_until(deadline) => break,
                _ = cancel_notify.notified() => break,
                res = join_set.join_next(), if !join_set.is_empty() => {
                    if res.is_none() || join_set.is_empty() {
                        break;
                    }
                }
                _ = tick.tick() => {
                    let elapsed = start.elapsed();
                    let bytes = counter.load(Ordering::Relaxed);
                    if warm_bytes < 0 && elapsed >= Self::WARMUP {
                        warm_bytes = bytes;
                        warm_time = elapsed;
                    }
                    live(Self::rate(bytes, elapsed, warm_bytes, warm_time));
                    if bytes >= max_bytes {
                        break;
                    }
                }
            }
        }

        let bytes = counter.load(Ordering::Relaxed);
        let elapsed = start.elapsed();
        cancelled.store(true, Ordering::Relaxed);
        cancel_notify.notify_waiters();
        join_set.abort_all();
        while join_set.join_next().await.is_some() {}

        if bytes == 0 {
            let err = first_error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .unwrap_or_else(|| SpeedTestError::Message("No data came through.".to_string()));
            return Err(err);
        }
        Ok(Self::rate(bytes, elapsed, warm_bytes, warm_time))
    }

    async fn measure_upload_async(
        url: &str,
        phase_time: Duration,
        max_bytes: i64,
        up_chunk: usize,
        mut live: impl FnMut(f64),
    ) -> Result<f64, SpeedTestError> {
        let counter = Arc::new(AtomicI64::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_notify = Arc::new(Notify::new());
        let first_error: Arc<Mutex<Option<SpeedTestError>>> = Arc::new(Mutex::new(None));
        let start = Instant::now();
        let deadline = tokio::time::Instant::from_std(start + phase_time);

        let mut join_set = JoinSet::new();
        for _ in 0..Self::STREAMS {
            let c = Arc::clone(&counter);
            let cancel_flag = Arc::clone(&cancelled);
            let notify = Arc::clone(&cancel_notify);
            let err_slot = Arc::clone(&first_error);
            let u = url.to_string();
            join_set.spawn(async move {
                let client = Self::client(&u);
                tokio::select! {
                    _ = notify.notified() => {}
                    _ = async {
                        while !cancel_flag.load(Ordering::Relaxed)
                            && c.load(Ordering::Relaxed) < max_bytes
                        {
                            let req_sent = Arc::new(AtomicI64::new(0));
                            let body = reqwest::Body::wrap(ZeroBody {
                                remaining: up_chunk,
                                counter: Arc::clone(&c),
                                req_sent: Arc::clone(&req_sent),
                                cancelled: Arc::clone(&cancel_flag),
                                cancel_notify: Arc::clone(&notify),
                                max_bytes,
                            });
                            let res = client
                                .post(&u)
                                .header("Content-Type", "application/octet-stream")
                                .header("Content-Length", up_chunk.to_string())
                                .body(body)
                                .send()
                                .await;
                            match res {
                                Ok(resp) => {
                                    if let Err(e) = resp.error_for_status() {
                                        if !cancel_flag.load(Ordering::Relaxed) {
                                            let rolled_back = req_sent.swap(0, Ordering::Relaxed);
                                            if rolled_back > 0 {
                                                c.fetch_sub(rolled_back, Ordering::Relaxed);
                                            }
                                            record_first_error(&err_slot, SpeedTestError::Http(e));
                                        }
                                        break;
                                    }
                                }
                                Err(e) => {
                                    if !cancel_flag.load(Ordering::Relaxed) {
                                        let rolled_back = req_sent.swap(0, Ordering::Relaxed);
                                        if rolled_back > 0 {
                                            c.fetch_sub(rolled_back, Ordering::Relaxed);
                                        }
                                        record_first_error(&err_slot, SpeedTestError::Http(e));
                                    }
                                    break;
                                }
                            }
                        }
                    } => {}
                }
            });
        }

        let mut warm_bytes = -1i64;
        let mut warm_time = Duration::ZERO;
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tick.tick().await; // consume immediate initial tick

        loop {
            if tokio::time::Instant::now() >= deadline
                || counter.load(Ordering::Relaxed) >= max_bytes
                || join_set.is_empty()
            {
                break;
            }
            tokio::select! {
                _ = tokio::time::sleep_until(deadline) => break,
                _ = cancel_notify.notified() => break,
                res = join_set.join_next(), if !join_set.is_empty() => {
                    if res.is_none() || join_set.is_empty() {
                        break;
                    }
                }
                _ = tick.tick() => {
                    let elapsed = start.elapsed();
                    let bytes = counter.load(Ordering::Relaxed);
                    if warm_bytes < 0 && elapsed >= Self::WARMUP {
                        warm_bytes = bytes;
                        warm_time = elapsed;
                    }
                    live(Self::rate(bytes, elapsed, warm_bytes, warm_time));
                    if bytes >= max_bytes {
                        break;
                    }
                }
            }
        }

        let bytes = counter.load(Ordering::Relaxed).max(0);
        let elapsed = start.elapsed();
        cancelled.store(true, Ordering::Relaxed);
        cancel_notify.notify_waiters();
        join_set.abort_all();
        while join_set.join_next().await.is_some() {}

        if bytes == 0 {
            let err = first_error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .unwrap_or_else(|| SpeedTestError::Message("No data came through.".to_string()));
            return Err(err);
        }
        Ok(Self::rate(bytes, elapsed, warm_bytes, warm_time))
    }

    /// `"a5a57e1c9a8759fd-GVA"` -> `Some("GVA")`.
    pub fn server_of(ray: Option<&str>) -> Option<String> {
        let ray = ray?;
        let dash = ray.rfind('-')?;
        if dash + 1 >= ray.len() {
            return None;
        }
        let code = ray[dash + 1..].trim();
        if (3..=4).contains(&code.len()) && code.chars().all(|c| c.is_ascii_uppercase()) {
            Some(code.to_string())
        } else {
            None
        }
    }

    pub fn rate(bytes: i64, time: Duration, warm_bytes: i64, warm_time: Duration) -> f64 {
        if warm_bytes >= 0
            && let Some(rem) = time.checked_sub(warm_time)
            && rem >= Duration::from_secs(1)
        {
            return Self::mbps(bytes - warm_bytes, rem);
        }
        Self::mbps(bytes, time)
    }

    pub fn mbps(bytes: i64, time: Duration) -> f64 {
        let secs = time.as_secs_f64();
        if secs <= 0.0 || bytes <= 0 {
            0.0
        } else {
            (bytes as f64) * 8.0 / secs / 1_000_000.0
        }
    }

    pub fn median(values: &[f64]) -> f64 {
        if values.is_empty() {
            return 0.0;
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mid = sorted.len() / 2;
        if sorted.len() % 2 == 1 {
            sorted[mid]
        } else {
            (sorted[mid - 1] + sorted[mid]) / 2.0
        }
    }

    /// `"940"`, `"87.4"`, `"3.21"`.
    pub fn format_mbps(mbps: f64) -> String {
        if mbps >= 100.0 {
            format!("{:.0}", mbps.round())
        } else if mbps >= 10.0 {
            format!("{mbps:.1}")
        } else {
            format!("{mbps:.2}")
        }
    }

    pub fn format_ping(ms: f64) -> String {
        if ms < 10.0 {
            format!("{ms:.1}")
        } else {
            format!("{:.0}", ms.round())
        }
    }

    pub fn describe_link(link: Option<&NetworkLink>) -> String {
        let Some(link) = link else {
            return String::new();
        };
        let mut parts = vec![if link.is_wifi { "Wi-Fi" } else { "Ethernet" }.to_string()];
        if link.is_wifi
            && let Some(ssid) = &link.ssid
            && !ssid.trim().is_empty()
        {
            parts.push(ssid.trim().to_string());
        }
        if link.is_wifi
            && let Some(bars) = link.signal_bars
        {
            parts.push(format!("{bars} of 5 bars"));
        }
        if link.link_bits_per_second > 0 {
            parts.push(format!("link {}", Self::format_link_speed(link.link_bits_per_second)));
        }
        parts.join(" · ")
    }

    /// `"866 Mbps"`, `"1 Gbps"`.
    pub fn format_link_speed(bits_per_second: u64) -> String {
        let mbps = bits_per_second as f64 / 1_000_000.0;
        if mbps >= 1000.0 && bits_per_second.is_multiple_of(1_000_000_000) {
            format!("{} Gbps", bits_per_second / 1_000_000_000)
        } else {
            format!("{} Mbps", mbps.floor() as u64)
        }
    }
}

const ZERO_CHUNK: &[u8] = &[0u8; 64 * 1024];

struct ZeroBody {
    remaining: usize,
    counter: Arc<AtomicI64>,
    req_sent: Arc<AtomicI64>,
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    max_bytes: i64,
}

impl http_body::Body for ZeroBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Poll::Ready(Some(Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Speed test phase cancelled",
            ))));
        }
        if self.remaining == 0 {
            return Poll::Ready(None);
        }
        let n = self.remaining.min(ZERO_CHUNK.len());
        self.remaining -= n;
        let prev = self.counter.fetch_add(n as i64, Ordering::Relaxed);
        self.req_sent.fetch_add(n as i64, Ordering::Relaxed);
        if prev + (n as i64) >= self.max_bytes {
            self.cancelled.store(true, Ordering::Relaxed);
            self.cancel_notify.notify_waiters();
        }
        Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from_static(
            &ZERO_CHUNK[..n],
        )))))
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.remaining as u64)
    }

    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }
}

fn record_first_error(slot: &Arc<Mutex<Option<SpeedTestError>>>, err: SpeedTestError) {
    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        *guard = Some(err);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[test]
    fn server_of_parses_cf_ray() {
        assert_eq!(
            SpeedTest::server_of(Some("a5a57e1c9a8759fd-GVA")).as_deref(),
            Some("GVA")
        );
        assert_eq!(
            SpeedTest::server_of(Some("1234-FRA1")).as_deref(),
            None // digit not uppercase ASCII letter
        );
        assert_eq!(
            SpeedTest::server_of(Some("1234-ABCD")).as_deref(),
            Some("ABCD")
        );
        for bad in [None, Some("abc"), Some("abc-"), Some("abc-12"), Some("abc-toolong"), Some("abc-gva")] {
            assert_eq!(SpeedTest::server_of(bad), None);
        }
    }

    #[test]
    fn math_and_formatting_match_csharp() {
        assert_eq!(SpeedTest::median(&[]), 0.0);
        assert_eq!(SpeedTest::median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(SpeedTest::median(&[4.0, 1.0, 2.0, 3.0]), 2.5);

        assert_eq!(SpeedTest::mbps(0, Duration::from_secs(1)), 0.0);
        assert_eq!(SpeedTest::mbps(100, Duration::ZERO), 0.0);
        assert!((SpeedTest::mbps(1_000_000, Duration::from_secs(1)) - 8.0).abs() < 1e-9);
        assert!(
            (SpeedTest::rate(
                10_000_000,
                Duration::from_secs(4),
                2_000_000,
                Duration::from_secs(2)
            ) - 32.0)
                .abs()
                < 1e-9
        );

        assert_eq!(SpeedTest::format_mbps(940.4), "940");
        assert_eq!(SpeedTest::format_mbps(87.42), "87.4");
        assert_eq!(SpeedTest::format_mbps(3.214), "3.21");
        assert_eq!(SpeedTest::format_ping(4.26), "4.3");
        assert_eq!(SpeedTest::format_ping(18.7), "19");

        assert_eq!(SpeedTest::format_link_speed(1_000_000_000), "1 Gbps");
        assert_eq!(SpeedTest::format_link_speed(866_700_000), "866 Mbps");

        let wifi = NetworkLink {
            is_wifi: true,
            ssid: Some(" Home ".to_string()),
            signal_bars: Some(4),
            link_bits_per_second: 866_700_000,
            adapter_id: None,
        };
        assert_eq!(
            SpeedTest::describe_link(Some(&wifi)),
            "Wi-Fi · Home · 4 of 5 bars · link 866 Mbps"
        );
        assert_eq!(SpeedTest::describe_link(None), "");
    }

    async fn read_http_head(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
        let mut buf = Vec::with_capacity(4096);
        let mut tmp = [0u8; 2048];
        loop {
            let n = stream.read(&mut tmp).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..pos]).into_owned();
                let leftover = buf[pos + 4..].to_vec();
                return Some((head, leftover));
            }
            if buf.len() > 32 * 1024 {
                return None;
            }
        }
    }

    #[derive(Clone, Copy)]
    enum MockMode {
        Fast,
        StallTransfers,
        DropDownload,
        DropUpload,
    }

    async fn spawn_mock_server(mode: MockMode) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://127.0.0.1:{}/", addr.port());
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    while let Some((head, leftover)) = read_http_head(&mut stream).await {
                        let first = head.lines().next().unwrap_or("");
                        if first.starts_with("GET /__down?bytes=0 ") {
                            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\ncf-meta-ip: 203.0.113.7\r\ncf-ray: a5a57e1c9a8759fd-GVA\r\n\r\n";
                            if stream.write_all(resp.as_bytes()).await.is_err() {
                                break;
                            }
                        } else if first.starts_with("GET /__down?") {
                            match mode {
                                MockMode::DropDownload => {
                                    drop(stream);
                                    break;
                                }
                                MockMode::StallTransfers => {
                                    // Send partial headers + 16 KiB, then stall for 30s
                                    let hdr = "HTTP/1.1 200 OK\r\nContent-Length: 25000000\r\n\r\n";
                                    if stream.write_all(hdr.as_bytes()).await.is_err() {
                                        break;
                                    }
                                    if stream.write_all(&[0u8; 16 * 1024]).await.is_err() {
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_secs(30)).await;
                                    break;
                                }
                                MockMode::Fast | MockMode::DropUpload => {
                                    let bytes_param: usize = first
                                        .split("bytes=")
                                        .nth(1)
                                        .and_then(|s| s.split(' ').next())
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(1_000_000);
                                    let hdr = format!(
                                        "HTTP/1.1 200 OK\r\nContent-Length: {bytes_param}\r\n\r\n"
                                    );
                                    if stream.write_all(hdr.as_bytes()).await.is_err() {
                                        break;
                                    }
                                    let mut rem = bytes_param;
                                    while rem > 0 {
                                        let n = rem.min(ZERO_CHUNK.len());
                                        if stream.write_all(&ZERO_CHUNK[..n]).await.is_err() {
                                            return;
                                        }
                                        rem -= n;
                                    }
                                }
                            }
                        } else if first.starts_with("POST /__up ") {
                            match mode {
                                MockMode::DropUpload => {
                                    let _ = stream
                                        .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                        .await;
                                    break;
                                }
                                MockMode::StallTransfers => {
                                    // Read one small chunk and hold the connection open for 30s without answering
                                    let mut buf = [0u8; 64 * 1024];
                                    let _ = stream.read(&mut buf).await;
                                    tokio::time::sleep(Duration::from_secs(30)).await;
                                    break;
                                }
                                MockMode::Fast | MockMode::DropDownload => {
                                    let content_len: usize = head
                                        .lines()
                                        .find_map(|l| {
                                            let (k, v) = l.split_once(':')?;
                                            if k.trim().eq_ignore_ascii_case("Content-Length") {
                                                v.trim().parse().ok()
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or(0);
                                    let mut received = leftover.len();
                                    let mut buf = [0u8; 64 * 1024];
                                    while received < content_len {
                                        let Ok(n) = stream.read(&mut buf).await else {
                                            return;
                                        };
                                        if n == 0 {
                                            return;
                                        }
                                        received += n;
                                    }
                                    if stream
                                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                        } else {
                            break;
                        }
                    }
                });
            }
        });
        (base, handle)
    }

    #[tokio::test]
    async fn loopback_run_with_base_async_streams_download_and_upload() {
        let (base, server) = spawn_mock_server(MockMode::Fast).await;
        let mut events = Vec::new();
        let res = SpeedTest::run_with_base_async(&base, Some(&mut |p| events.push(p.clone())))
            .await
            .unwrap();
        server.abort();

        assert_eq!(res.phase, SpeedPhase::Done);
        assert!(res.ping_ms.is_some_and(|ms| ms >= 0.0));
        assert!(res.down_mbps.is_some_and(|mbps| mbps > 0.0));
        assert!(res.up_mbps.is_some_and(|mbps| mbps > 0.0));
        assert_eq!(res.public_ip.as_deref(), Some("203.0.113.7"));
        assert_eq!(res.server.as_deref(), Some("GVA"));
        assert!(events.iter().any(|e| e.phase == SpeedPhase::Ping));
        assert!(events.iter().any(|e| e.phase == SpeedPhase::Download));
        assert!(events.iter().any(|e| e.phase == SpeedPhase::Upload));
    }

    #[tokio::test]
    async fn loopback_phase_time_aborts_stalled_transfers_promptly_and_reports_live_upload() {
        let (base, server) = spawn_mock_server(MockMode::StallTransfers).await;
        let mut upload_updates = Vec::new();
        let start = Instant::now();
        let res = SpeedTest::run_with_config_async(
            &base,
            Duration::from_millis(600),
            SpeedTest::MAX_BYTES_PER_PHASE,
            SpeedTest::DOWN_CHUNK,
            SpeedTest::UP_CHUNK,
            Some(&mut |p| {
                if p.phase == SpeedPhase::Upload
                    && let Some(up) = p.up_mbps
                {
                    upload_updates.push(up);
                }
            }),
        )
        .await
        .unwrap();
        let total = start.elapsed();
        server.abort();

        // Must abort both 25MB/8MB stalled phases promptly (~1.2s total, far below 30s)
        assert!(total < Duration::from_secs(3), "took {total:?}");
        assert!(res.down_mbps.is_some_and(|d| d > 0.0));
        assert!(res.up_mbps.is_some_and(|u| u > 0.0));
        // Live upload progress updated continuously from 64 KiB ZeroBody chunks
        assert!(upload_updates.iter().any(|&u| u > 0.0));
    }

    #[tokio::test]
    async fn loopback_zero_bytes_or_dropped_connections_return_err() {
        let (base_down, srv_down) = spawn_mock_server(MockMode::DropDownload).await;
        let err_down = SpeedTest::run_with_config_async(
            &base_down,
            Duration::from_secs(2),
            10_000_000,
            1_000_000,
            1_000_000,
            None,
        )
        .await
        .unwrap_err();
        srv_down.abort();
        assert!(!err_down.to_string().is_empty());

        let (base_up, srv_up) = spawn_mock_server(MockMode::DropUpload).await;
        let err_up = SpeedTest::run_with_config_async(
            &base_up,
            Duration::from_secs(2),
            10_000_000,
            250_000,
            250_000,
            None,
        )
        .await
        .unwrap_err();
        srv_up.abort();
        assert!(!err_up.to_string().is_empty());
    }
}

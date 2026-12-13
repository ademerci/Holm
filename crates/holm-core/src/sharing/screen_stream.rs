use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use aws_lc_rs::digest;
use thiserror::Error;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::CancelToken;
use super::secure_channel::{ChannelError, SecureChannel};

#[derive(Debug, Error)]
pub enum StreamError {
    #[error("frame too large")]
    FrameTooLarge,
    /// The other side broke the protocol or flooded us (C# `InvalidDataException`).
    #[error("{0}")]
    InvalidData(&'static str),
    #[error("operation cancelled")]
    Cancelled,
    #[error("channel error: {0}")]
    Channel(#[from] ChannelError),
}

pub type ViewersChangedCallback = Arc<dyn Fn() + Send + Sync>;
pub type ViewerDroppedCallback = Arc<dyn Fn(String, String, bool) + Send + Sync>;

pub struct StreamProtocol;

impl StreamProtocol {
    pub const WATCH: u8 = b'W';
    pub const NO: u8 = b'N';
    pub const FRAME: u8 = b'F';
    pub const ALIVE: u8 = b'K';
    pub const END: u8 = b'E';
    pub const RECEIPTS: u8 = b'R';
    pub const PACED: u8 = b'P';
    pub const ACK: u8 = b'A';

    pub const START_QUALITY: i32 = 60;
    pub const MIN_QUALITY: i32 = 30;
    pub const MAX_QUALITY: i32 = 75;

    pub const SILENCE: Duration = Duration::from_secs(20);
    pub const ALIVE_EVERY: Duration = Duration::from_secs(3);
    pub const SEND_PATIENCE: Duration = Duration::from_secs(15);
    pub const RECEIPT_PATIENCE: Duration = Duration::from_secs(15);

    /// Hard per-second inbound caps protecting viewers from a flooding streamer.
    pub const MAX_WATCH_FRAMES_PER_SECOND: usize = 45;
    pub const MAX_WATCH_CONTROL_PER_SECOND: usize = 20;
    pub const MAX_WATCH_CONTROL_BYTES: usize = 16;
    pub const MAX_WATCH_BYTES_PER_SECOND: u64 = 24 * 1024 * 1024;

    /// Derives a deterministic 32-byte reconnect secret for attempt `1..=N` so both sides meet without a new invite.
    pub fn reconnect_secret(original_secret: &[u8], attempt: i32) -> [u8; 32] {
        let label = format!("holm-stream-reconnect:{attempt}");
        let mut ctx = digest::Context::new(&digest::SHA256);
        ctx.update(original_secret);
        ctx.update(label.as_bytes());
        let hash = ctx.finish();
        let mut out = [0u8; 32];
        out.copy_from_slice(hash.as_ref());
        out
    }

    pub fn next_quality(quality: i32, round_trip_ms: f64) -> i32 {
        let next = if round_trip_ms <= 0.0 {
            quality
        } else if round_trip_ms > 700.0 {
            quality - 10
        } else if round_trip_ms > 400.0 {
            quality - 4
        } else if round_trip_ms < 200.0 {
            quality + 3
        } else {
            quality
        };
        next.clamp(Self::MIN_QUALITY, Self::MAX_QUALITY)
    }

    pub fn fit_within(width: i32, height: i32, max: i32) -> (i32, i32) {
        let largest = width.max(height) as f64;
        let scale = if largest <= 0.0 {
            1.0
        } else {
            (max as f64 / largest).min(1.0)
        };
        let w = (width as f64 * scale).round_ties_even() as i32;
        let h = (height as f64 * scale).round_ties_even() as i32;
        (w.max(1), h.max(1))
    }

    pub fn frame_message(jpeg: &[u8]) -> Result<Vec<u8>, StreamError> {
        if jpeg.len() + 1 > SecureChannel::MAX_PLAINTEXT {
            return Err(StreamError::FrameTooLarge);
        }
        let mut msg = Vec::with_capacity(1 + jpeg.len());
        msg.push(Self::FRAME);
        msg.extend_from_slice(jpeg);
        Ok(msg)
    }

    pub async fn watch_async<F>(
        channel: &SecureChannel,
        mut on_frame: F,
        silence: Duration,
        cancel: &CancelToken,
    ) -> Result<bool, StreamError>
    where
        F: FnMut(&[u8]),
    {
        channel.send(&[Self::WATCH, Self::RECEIPTS]).await?;
        let mut paced = false;
        let mut window_start = Instant::now();
        let (mut frames_in_window, mut control_in_window, mut bytes_in_window) = (0usize, 0usize, 0u64);
        fn control(count: &mut usize, limit_text: &'static str) -> Result<(), StreamError> {
            *count += 1;
            if *count > StreamProtocol::MAX_WATCH_CONTROL_PER_SECOND {
                return Err(StreamError::InvalidData(limit_text));
            }
            Ok(())
        }
        loop {
            let recv_half = channel.recv_half();
            let mut read_handle = tokio::spawn(async move { recv_half.receive().await });
            let msg = tokio::select! {
                _ = cancel.cancelled() => {
                    Self::send_clean_end_async(channel).await;
                    return Err(StreamError::Cancelled);
                }
                _ = tokio::time::sleep(silence) => return Ok(false),
                res = &mut read_handle => {
                    res.map_err(|_| StreamError::Channel(ChannelError::Closed))??
                }
            };

            if window_start.elapsed() >= Duration::from_secs(1) {
                window_start = Instant::now();
                frames_in_window = 0;
                control_in_window = 0;
                bytes_in_window = 0;
            }
            bytes_in_window += msg.len() as u64;
            if bytes_in_window > Self::MAX_WATCH_BYTES_PER_SECOND {
                return Err(StreamError::InvalidData("Stream peer exceeded bandwidth limits."));
            }

            if msg.is_empty() {
                control(&mut control_in_window, "Stream peer exceeded control rate limits.")?;
                continue;
            }
            match msg[0] {
                Self::FRAME if msg.len() > 1 => {
                    frames_in_window += 1;
                    if frames_in_window > Self::MAX_WATCH_FRAMES_PER_SECOND {
                        return Err(StreamError::InvalidData("Stream peer exceeded frame rate limits."));
                    }
                    on_frame(&msg[1..]);
                    if paced {
                        tokio::select! {
                            _ = cancel.cancelled() => {
                                Self::send_clean_end_async(channel).await;
                                return Err(StreamError::Cancelled);
                            }
                            res = channel.send(&[Self::ACK]) => res?,
                        }
                    }
                }
                Self::PACED => {
                    if msg.len() > Self::MAX_WATCH_CONTROL_BYTES {
                        return Err(StreamError::InvalidData("Stream peer exceeded control limits."));
                    }
                    control(&mut control_in_window, "Stream peer exceeded control limits.")?;
                    paced = true;
                }
                Self::END => {
                    if msg.len() > Self::MAX_WATCH_CONTROL_BYTES {
                        return Err(StreamError::InvalidData("Malformed End message."));
                    }
                    return Ok(true);
                }
                Self::ALIVE => {
                    if msg.len() > Self::MAX_WATCH_CONTROL_BYTES {
                        return Err(StreamError::InvalidData("Stream peer exceeded keepalive limits."));
                    }
                    control(&mut control_in_window, "Stream peer exceeded keepalive limits.")?;
                }
                _ => control(
                    &mut control_in_window,
                    "Stream peer exceeded unknown control limits.",
                )?,
            }
        }
    }

    async fn send_clean_end_async(channel: &SecureChannel) {
        let _ = tokio::time::timeout(
            Duration::from_millis(350),
            channel.send(&[Self::END]),
        )
        .await;
    }

    pub async fn decline_async(channel: &SecureChannel) -> Result<(), StreamError> {
        channel.send(&[Self::NO]).await?;
        Ok(())
    }

    pub async fn answer_async(
        channel: &SecureChannel,
        cancel: &CancelToken,
    ) -> Result<(bool, bool), StreamError> {
        let msg = tokio::select! {
            _ = cancel.cancelled() => return Err(StreamError::Cancelled),
            res = channel.receive() => res?,
        };
        let watch = !msg.is_empty() && msg[0] == Self::WATCH;
        let receipts = watch && msg.len() > 1 && msg[1] == Self::RECEIPTS;
        Ok((watch, receipts))
    }
}

struct Viewer {
    key: String,
    name: String,
    channel: Arc<SecureChannel>,
    paced: bool,
    /// Set once the initial Paced handshake has been sent (or immediately for unpaced viewers).
    ready: AtomicBool,
    /// Set while a send task is actively writing to this viewer's channel.
    sending: AtomicBool,
    /// Set while awaiting an Ack for a sent paced frame; unsolicited Acks when clear are ignored.
    awaiting_receipt: AtomicBool,
    last_hash: Mutex<Option<u64>>,
    last_sent: Mutex<Option<Instant>>,
    sent_at_ns: AtomicU64,
    round_trip_ms: Mutex<f64>,
}

impl Viewer {
    fn is_busy(&self) -> bool {
        !self.ready.load(Ordering::Acquire)
            || self.sending.load(Ordering::Acquire)
            || self.awaiting_receipt.load(Ordering::Acquire)
    }
}

struct HostInner {
    epoch: Instant,
    receipt_patience: Duration,
    alive_every: Duration,
    receipts: AtomicI64,
    viewers: Mutex<Vec<Arc<Viewer>>>,
    in_flight: Mutex<HashSet<u64>>,
    next_task_id: AtomicU64,
    in_flight_notify: Notify,
    ended: AtomicBool,
    stop: CancelToken,
    on_viewers_changed: RwLock<Option<ViewersChangedCallback>>,
    on_viewer_dropped: RwLock<Option<ViewerDroppedCallback>>,
}

/// Manages active screen-stream viewers, adaptive RTT pacing, keepalive `Alive`, and graceful shutdown.
pub struct StreamHost {
    inner: Arc<HostInner>,
}

impl Default for StreamHost {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamHost {
    /// Hard cap on simultaneous stream viewers.
    pub const MAX_VIEWERS: usize = 16;
    pub const MAX_VIEWER_MESSAGES_PER_SECOND: usize = 45;
    pub const MAX_UNSOLICITED_MESSAGES_PER_SECOND: usize = 15;
    pub const MAX_VIEWER_CONTROL_BYTES: usize = 16;

    pub fn new() -> Self {
        Self::with_receipt_patience(StreamProtocol::RECEIPT_PATIENCE)
    }

    pub fn with_receipt_patience(receipt_patience: Duration) -> Self {
        Self::with_options(receipt_patience, StreamProtocol::ALIVE_EVERY)
    }

    pub(crate) fn with_options(receipt_patience: Duration, alive_every: Duration) -> Self {
        Self {
            inner: Arc::new(HostInner {
                epoch: Instant::now(),
                receipt_patience,
                alive_every,
                receipts: AtomicI64::new(0),
                viewers: Mutex::new(Vec::new()),
                in_flight: Mutex::new(HashSet::new()),
                next_task_id: AtomicU64::new(1),
                in_flight_notify: Notify::new(),
                ended: AtomicBool::new(false),
                stop: CancelToken::new(),
                on_viewers_changed: RwLock::new(None),
                on_viewer_dropped: RwLock::new(None),
            }),
        }
    }

    pub fn set_on_viewers_changed(&self, cb: Option<ViewersChangedCallback>) {
        *self
            .inner
            .on_viewers_changed
            .write()
            .unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn set_on_viewer_dropped(&self, cb: Option<ViewerDroppedCallback>) {
        *self
            .inner
            .on_viewer_dropped
            .write()
            .unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn names(&self) -> Vec<String> {
        self.inner
            .viewers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|v| v.name.clone())
            .collect()
    }

    pub fn has(&self, key: &str) -> bool {
        self.inner
            .viewers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|v| v.key == key)
    }

    pub fn receipts(&self) -> i64 {
        self.inner.receipts.load(Ordering::Acquire)
    }

    pub fn any_ready(&self) -> bool {
        let guard = self.inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
        guard.is_empty() || guard.iter().any(|v| !v.is_busy())
    }

    pub fn slowest_round_trip_ms(&self) -> f64 {
        let guard = self.inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .iter()
            .map(|v| *v.round_trip_ms.lock().unwrap_or_else(|p| p.into_inner()))
            .fold(0.0f64, f64::max)
    }

    pub fn add(&self, key: impl Into<String>, name: impl Into<String>, channel: SecureChannel, paced: bool) {
        let channel = Arc::new(channel);
        if self.inner.ended.load(Ordering::Acquire) {
            tokio::spawn(async move {
                channel.close().await;
            });
            return;
        }
        let now_ns = self.inner.epoch.elapsed().as_nanos() as u64;
        let viewer = Arc::new(Viewer {
            key: key.into(),
            name: name.into(),
            channel,
            paced,
            ready: AtomicBool::new(!paced),
            sending: AtomicBool::new(false),
            awaiting_receipt: AtomicBool::new(false),
            last_hash: Mutex::new(None),
            last_sent: Mutex::new(None),
            sent_at_ns: AtomicU64::new(now_ns),
            round_trip_ms: Mutex::new(0.0),
        });
        {
            let mut guard = self.inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
            if self.inner.ended.load(Ordering::Acquire) || guard.len() >= Self::MAX_VIEWERS {
                let ch = Arc::clone(&viewer.channel);
                tokio::spawn(async move {
                    ch.close().await;
                });
                return;
            }
            guard.push(Arc::clone(&viewer));
        }
        if paced {
            let inner = Arc::clone(&self.inner);
            let v = Arc::clone(&viewer);
            tokio::spawn(async move {
                Self::pace_loop(inner, v).await;
            });
        }
        Self::notify_viewers_changed(&self.inner);
    }

    pub fn drop_silent(&self) {
        let now_ns = self.inner.epoch.elapsed().as_nanos() as u64;
        let patience_ns = self.inner.receipt_patience.as_nanos() as u64;
        let overdue: Vec<Arc<Viewer>> = {
            let guard = self.inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
            guard
                .iter()
                .filter(|v| {
                    v.paced
                        && (!v.ready.load(Ordering::Acquire)
                            || v.awaiting_receipt.load(Ordering::Acquire))
                        && now_ns.saturating_sub(v.sent_at_ns.load(Ordering::Acquire)) > patience_ns
                })
                .cloned()
                .collect()
        };
        for v in overdue {
            Self::remove_viewer(&self.inner, &v, false);
        }
    }

    pub fn publish(&self, jpeg: &[u8]) {
        if self.inner.ended.load(Ordering::Acquire) {
            return;
        }
        let hash = hash_bytes(jpeg);
        let viewers: Vec<Arc<Viewer>> = self
            .inner
            .viewers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();

        let now = Instant::now();
        let mut frame_msg: Option<Arc<Vec<u8>>> = None;

        for viewer in viewers {
            if viewer.is_busy() {
                continue; // still sending or awaiting receipt
            }
            let same = {
                let mut lh = viewer.last_hash.lock().unwrap_or_else(|p| p.into_inner());
                let is_same = *lh == Some(hash);
                let skip = if is_same {
                    let ls = viewer.last_sent.lock().unwrap_or_else(|p| p.into_inner());
                    ls.is_some_and(|t| now.saturating_duration_since(t) < self.inner.alive_every)
                } else {
                    false
                };
                if skip {
                    continue;
                }
                if viewer
                    .sending
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    continue;
                }
                if !viewer.ready.load(Ordering::Acquire)
                    || viewer.awaiting_receipt.load(Ordering::Acquire)
                {
                    viewer.sending.store(false, Ordering::Release);
                    continue;
                }
                if !is_same && viewer.paced {
                    // Refresh sent_at before setting awaiting_receipt so a concurrent drop_silent() after a
                    // static screen never drops a healthy viewer.
                    viewer
                        .sent_at_ns
                        .store(self.inner.epoch.elapsed().as_nanos() as u64, Ordering::Release);
                    viewer.awaiting_receipt.store(true, Ordering::Release);
                }
                *lh = Some(hash);
                *viewer.last_sent.lock().unwrap_or_else(|p| p.into_inner()) = Some(now);
                is_same
            };

            let wait_for_receipt = !same && viewer.paced;
            let msg = if same {
                Arc::new(vec![StreamProtocol::ALIVE])
            } else {
                if frame_msg.is_none() {
                    let Ok(built) = StreamProtocol::frame_message(jpeg) else {
                        viewer.awaiting_receipt.store(false, Ordering::Release);
                        viewer.sending.store(false, Ordering::Release);
                        continue;
                    };
                    frame_msg = Some(Arc::new(built));
                }
                Arc::clone(frame_msg.as_ref().unwrap())
            };

            Self::start_tracked_send(&self.inner, viewer, msg, wait_for_receipt);
        }
    }

    fn start_tracked_send(
        inner: &Arc<HostInner>,
        viewer: Arc<Viewer>,
        message: Arc<Vec<u8>>,
        wait_for_receipt: bool,
    ) {
        let task_id = inner.next_task_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut inf = inner.in_flight.lock().unwrap_or_else(|p| p.into_inner());
            if inner.ended.load(Ordering::Acquire) {
                if wait_for_receipt {
                    viewer.awaiting_receipt.store(false, Ordering::Release);
                }
                viewer.sending.store(false, Ordering::Release);
                return;
            }
            inf.insert(task_id);
        }
        let inner_cl = Arc::clone(inner);
        tokio::spawn(async move {
            let now_ns = inner_cl.epoch.elapsed().as_nanos() as u64;
            viewer.sent_at_ns.store(now_ns, Ordering::Release);
            let send_fut = viewer.channel.send(&message);
            let res = tokio::select! {
                _ = inner_cl.stop.cancelled() => Err(ChannelError::Closed),
                _ = tokio::time::sleep(StreamProtocol::SEND_PATIENCE) => Err(ChannelError::Closed),
                r = send_fut => r,
            };
            if res.is_err() {
                if wait_for_receipt {
                    viewer.awaiting_receipt.store(false, Ordering::Release);
                }
                Self::remove_viewer(&inner_cl, &viewer, false); // they closed the window or the connection died
            }
            viewer.sending.store(false, Ordering::Release);
            {
                let mut inf = inner_cl.in_flight.lock().unwrap_or_else(|p| p.into_inner());
                inf.remove(&task_id);
            }
            inner_cl.in_flight_notify.notify_waiters();
        });
    }

    async fn pace_loop(inner: Arc<HostInner>, viewer: Arc<Viewer>) {
        let task_id = inner.next_task_id.fetch_add(1, Ordering::Relaxed);
        let tracked = {
            let mut inf = inner.in_flight.lock().unwrap_or_else(|p| p.into_inner());
            if inner.ended.load(Ordering::Acquire) {
                return;
            }
            inf.insert(task_id);
            true
        };

        let send_paced = tokio::select! {
            _ = inner.stop.cancelled() => Err(ChannelError::Closed),
            r = viewer.channel.send(&[StreamProtocol::PACED]) => r,
        };
        if tracked {
            let mut inf = inner.in_flight.lock().unwrap_or_else(|p| p.into_inner());
            inf.remove(&task_id);
            inner.in_flight_notify.notify_waiters();
        }
        if send_paced.is_err() {
            Self::remove_viewer(&inner, &viewer, false);
            return;
        }
        viewer.ready.store(true, Ordering::Release);
        let mut window_start = Instant::now();
        let (mut inbound_count, mut unsolicited_count) = (0usize, 0usize);

        loop {
            let recv_half = viewer.channel.recv_half();
            let mut read_handle: JoinHandle<Result<Vec<u8>, ChannelError>> =
                tokio::spawn(async move { recv_half.receive().await });
            let msg = tokio::select! {
                _ = inner.stop.cancelled() => {
                    drop(read_handle);
                    Self::remove_viewer(&inner, &viewer, false);
                    return;
                }
                res = &mut read_handle => match res {
                    Ok(Ok(m)) => m,
                    _ => {
                        Self::remove_viewer(&inner, &viewer, false);
                        return;
                    }
                }
            };
            if window_start.elapsed() >= Duration::from_secs(1) {
                window_start = Instant::now();
                inbound_count = 0;
                unsolicited_count = 0;
            }
            inbound_count += 1;
            if msg.len() > Self::MAX_VIEWER_CONTROL_BYTES
                || inbound_count > Self::MAX_VIEWER_MESSAGES_PER_SECOND
            {
                Self::remove_viewer(&inner, &viewer, false);
                return;
            }
            if msg.first() == Some(&StreamProtocol::END) {
                Self::remove_viewer(&inner, &viewer, true);
                return;
            }
            // Only accept an Ack when we actually sent a paced frame awaiting one; ignore and throttle
            // unsolicited Acks, empty messages and anything else.
            if msg.first() != Some(&StreamProtocol::ACK)
                || viewer
                    .awaiting_receipt
                    .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
            {
                unsolicited_count += 1;
                if unsolicited_count > Self::MAX_UNSOLICITED_MESSAGES_PER_SECOND {
                    Self::remove_viewer(&inner, &viewer, false);
                    return;
                }
                continue;
            }
            let now_ns = inner.epoch.elapsed().as_nanos() as u64;
            let sent_ns = viewer.sent_at_ns.load(Ordering::Acquire);
            let took_ms = (now_ns.saturating_sub(sent_ns)) as f64 / 1_000_000.0;
            {
                let mut rtt = viewer
                    .round_trip_ms
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                *rtt = if *rtt == 0.0 {
                    took_ms
                } else {
                    *rtt * 0.6 + took_ms * 0.4
                };
            }
            inner.receipts.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn remove_viewer(inner: &Arc<HostInner>, viewer: &Arc<Viewer>, clean_end: bool) {
        let (removed, ended) = {
            let mut guard = inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
            let before = guard.len();
            guard.retain(|v| !Arc::ptr_eq(v, viewer));
            (guard.len() != before, inner.ended.load(Ordering::Acquire))
        };
        if !removed {
            return;
        }
        let ch = Arc::clone(&viewer.channel);
        tokio::spawn(async move {
            ch.close().await;
        });
        if !ended {
            let cb = inner
                .on_viewer_dropped
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(cb) = cb {
                cb(viewer.key.clone(), viewer.name.clone(), clean_end);
            }
        }
        Self::notify_viewers_changed(inner);
    }

    fn notify_viewers_changed(inner: &Arc<HostInner>) {
        let cb = inner
            .on_viewers_changed
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    pub async fn shutdown(&self) {
        let viewers: Vec<Arc<Viewer>> = {
            if self.inner.ended.swap(true, Ordering::AcqRel) {
                return;
            }
            let mut guard = self.inner.viewers.lock().unwrap_or_else(|p| p.into_inner());
            let list = guard.clone();
            guard.clear();
            list
        };
        self.inner.stop.cancel();

        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let empty = self
                    .inner
                    .in_flight
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_empty();
                if empty {
                    break;
                }
                self.inner.in_flight_notify.notified().await;
            }
        })
        .await;

        for viewer in &viewers {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                viewer.channel.send(&[StreamProtocol::END]),
            )
            .await;
            viewer.channel.close().await;
        }
        if !viewers.is_empty() {
            Self::notify_viewers_changed(&self.inner);
        }
    }
}

fn hash_bytes(data: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    #[test]
    fn fit_within_bankers_rounding_and_frame_size_guard() {
        assert_eq!(StreamProtocol::fit_within(1920, 1080, 1280), (1280, 720));
        assert_eq!(StreamProtocol::fit_within(640, 480, 1280), (640, 480));
        // Exact .5 ties to even: 100 * 0.5 = 50, 3 * 0.5 = 1.5 -> 2 (even), 5 * 0.5 = 2.5 -> 2 (even)
        assert_eq!(StreamProtocol::fit_within(3, 5, 10), (3, 5));
        assert_eq!(StreamProtocol::fit_within(10, 3, 5), (5, 2)); // 3*0.5=1.5 -> 2
        assert_eq!(StreamProtocol::fit_within(10, 5, 5), (5, 2)); // 5*0.5=2.5 -> 2

        let too_large = vec![0u8; SecureChannel::MAX_PLAINTEXT];
        assert!(matches!(
            StreamProtocol::frame_message(&too_large),
            Err(StreamError::FrameTooLarge)
        ));
    }

    #[tokio::test]
    async fn host_paced_watch_ewma_alive_and_shutdown() {
        let (a_stream, b_stream) = duplex(1024 * 1024);
        let key = [0x55u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let c_watch = CancelToken::new();
        let frames = Arc::new(Mutex::new(Vec::new()));
        let frames_cl = Arc::clone(&frames);
        let cw = c_watch.clone();
        let watch_task = tokio::spawn(async move {
            StreamProtocol::watch_async(
                &viewer_ch,
                |f| frames_cl.lock().unwrap().push(f.to_vec()),
                Duration::from_secs(5),
                &cw,
            )
            .await
        });

        let (watch, receipts) = StreamProtocol::answer_async(&host_ch, &CancelToken::new())
            .await
            .unwrap();
        assert!(watch);
        assert!(receipts);

        let host = StreamHost::with_receipt_patience(Duration::from_millis(200));
        host.add("k1", "Alice", host_ch, true);
        assert!(host.has("k1"));
        assert_eq!(host.names(), vec!["Alice".to_string()]);

        // Wait briefly for PaceAsync to send Paced and clear busy
        for _ in 0..20 {
            if host.any_ready() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(host.any_ready());

        host.publish(b"jpeg1");
        for _ in 0..30 {
            if host.receipts() >= 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(host.receipts(), 1);
        assert!(host.slowest_round_trip_ms() > 0.0);
        assert_eq!(frames.lock().unwrap().as_slice(), &[b"jpeg1".to_vec()]);

        host.shutdown().await;
        assert!(watch_task.await.unwrap().unwrap());
    }

    #[tokio::test]
    async fn drop_silent_removes_overdue_and_watch_silence_times_out() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x66u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let _viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let host = StreamHost::with_receipt_patience(Duration::from_millis(40));
        host.add("v1", "SlowViewer", host_ch, true);
        for _ in 0..20 {
            if host.any_ready() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        host.publish(b"frame");
        // Never sends Ack, Wait > 40ms
        tokio::time::sleep(Duration::from_millis(80)).await;
        host.drop_silent();
        assert!(!host.has("v1"));

        // Silence timeout on WatchAsync returns Ok(false)
        let (c_s, s_s) = duplex(4096);
        let ch_c = SecureChannel::new(c_s, &key, true, None, true).unwrap();
        let _ch_s = SecureChannel::new(s_s, &key, false, None, true).unwrap();
        let res = StreamProtocol::watch_async(
            &ch_c,
            |_| {},
            Duration::from_millis(50),
            &CancelToken::new(),
        )
        .await
        .unwrap();
        assert!(!res);
    }

    #[tokio::test]
    async fn alive_frame_emission_and_decline_async() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x77u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let host = StreamHost::with_options(Duration::from_secs(5), Duration::from_millis(20));
        host.add("v1", "Viewer", host_ch, false);

        host.publish(b"same-frame");
        let first = viewer_ch.receive().await.unwrap();
        assert_eq!(first[0], StreamProtocol::FRAME);
        assert_eq!(&first[1..], b"same-frame");

        // Second publish with same hash after alive_every emits ALIVE (b'K')
        tokio::time::sleep(Duration::from_millis(30)).await;
        host.publish(b"same-frame");
        let alive = viewer_ch.receive().await.unwrap();
        assert_eq!(alive, vec![StreamProtocol::ALIVE]);
        host.shutdown().await;

        // decline_async sends NO and answer_async returns (false, false)
        let (c1, c2) = duplex(1024);
        let ch1 = SecureChannel::new(c1, &key, true, None, true).unwrap();
        let ch2 = SecureChannel::new(c2, &key, false, None, true).unwrap();
        StreamProtocol::decline_async(&ch1).await.unwrap();
        let (watch, receipts) = StreamProtocol::answer_async(&ch2, &CancelToken::new())
            .await
            .unwrap();
        assert!(!watch);
        assert!(!receipts);
    }

    // C# SharingSecurityHardeningTests.StreamHost_ignores_unsolicited_Acks_and_disconnects_ack_flooder
    #[tokio::test]
    async fn host_ignores_unsolicited_acks_and_disconnects_ack_flooder() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x91u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let host = StreamHost::new();
        let (drop_tx, drop_rx) = tokio::sync::oneshot::channel();
        let cell = Mutex::new(Some(drop_tx));
        host.set_on_viewer_dropped(Some(Arc::new(move |_, _, clean| {
            if let Some(tx) = cell.lock().unwrap().take() {
                let _ = tx.send(clean);
            }
        })));

        host.add("viewer-1", "Mallory", host_ch, true);
        let first = viewer_ch.receive().await.unwrap();
        assert_eq!(first[0], StreamProtocol::PACED);

        // Unsolicited Acks without any published frame must not count as receipts, and flooding disconnects the viewer.
        for _ in 0..StreamHost::MAX_UNSOLICITED_MESSAGES_PER_SECOND + 5 {
            if viewer_ch.send(&[StreamProtocol::ACK]).await.is_err() {
                break;
            }
        }
        let clean_end = tokio::time::timeout(Duration::from_secs(5), drop_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(!clean_end);
        assert_eq!(host.receipts(), 0);
        assert!(!host.has("viewer-1"));
    }

    // C# SharingSecurityHardeningTests.StreamHost_static_screen_then_new_frame_does_not_drop_healthy_viewer
    #[tokio::test]
    async fn host_static_screen_then_new_frame_does_not_drop_healthy_viewer() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x92u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let host = StreamHost::with_receipt_patience(Duration::from_millis(150));
        host.add("viewer-ok", "Lena", host_ch, true);

        let paced = viewer_ch.receive().await.unwrap();
        assert_eq!(paced[0], StreamProtocol::PACED);
        tokio::time::sleep(Duration::from_millis(30)).await;

        // Frame 1 + Ack.
        host.publish(&[0xFF, 0xD8, 1, 2, 3]);
        let f1 = viewer_ch.receive().await.unwrap();
        assert_eq!(f1[0], StreamProtocol::FRAME);
        viewer_ch.send(&[StreamProtocol::ACK]).await.unwrap();
        for _ in 0..50 {
            if host.any_ready() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(host.any_ready());

        // A static screen lasting longer than the receipt patience.
        tokio::time::sleep(Duration::from_millis(220)).await;

        // Publishing a new frame refreshes sent_at before awaiting its receipt, so drop_silent keeps the viewer.
        host.publish(&[0xFF, 0xD8, 4, 5, 6]);
        host.drop_silent();
        assert!(host.has("viewer-ok"));

        let f2 = viewer_ch.receive().await.unwrap();
        assert_eq!(f2[0], StreamProtocol::FRAME);
    }

    // C# SharingSecurityHardeningTests.StreamProtocol_WatchAsync_rejects_control_flood
    #[tokio::test]
    async fn watch_async_rejects_control_flood() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x93u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let watch = tokio::spawn(async move {
            StreamProtocol::watch_async(&viewer_ch, |_| {}, Duration::from_secs(5), &CancelToken::new())
                .await
        });
        let _ = host_ch.receive().await.unwrap(); // Watch + Receipts
        for _ in 0..StreamProtocol::MAX_WATCH_CONTROL_PER_SECOND + 5 {
            if host_ch.send(&[StreamProtocol::ALIVE]).await.is_err() {
                break;
            }
        }
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), watch).await.unwrap().unwrap(),
            Err(StreamError::InvalidData(_))
        ));
    }

    #[tokio::test]
    async fn host_caps_viewers() {
        let host = StreamHost::new();
        let key = [0x94u8; 32];
        let mut far_ends = Vec::new();
        for i in 0..StreamHost::MAX_VIEWERS + 2 {
            let (a_stream, b_stream) = duplex(1024);
            far_ends.push(b_stream);
            let channel = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
            host.add(format!("v{i}"), "Viewer", channel, false);
        }
        assert_eq!(host.names().len(), StreamHost::MAX_VIEWERS);
        assert!(!host.has(&format!("v{}", StreamHost::MAX_VIEWERS)));
        host.shutdown().await;
    }

    #[test]
    fn reconnect_secret_is_deterministic_32_bytes_and_unique_per_attempt_and_secret() {
        use crate::sharing::share_code::ShareCode;
        let a = ShareCode::new_secret();
        let b = ShareCode::new_secret();
        let a1 = StreamProtocol::reconnect_secret(&a, 1);
        let a1_again = StreamProtocol::reconnect_secret(&a, 1);
        let a2 = StreamProtocol::reconnect_secret(&a, 2);
        let b1 = StreamProtocol::reconnect_secret(&b, 1);
        assert_eq!(a1.len(), 32);
        assert_eq!(a1, a1_again);
        assert_ne!(a1, a2);
        assert_ne!(a1, b1);
        assert_ne!(a.as_slice(), a1.as_slice());
    }

    #[tokio::test]
    async fn closing_viewer_sends_end_and_reports_clean_drop() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x81u8; 32];
        let host_ch = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let host = StreamHost::new();
        let (drop_tx, drop_rx) = tokio::sync::oneshot::channel();
        let cell = Mutex::new(Some(drop_tx));
        host.set_on_viewer_dropped(Some(Arc::new(move |k, n, clean| {
            if let Some(tx) = cell.lock().unwrap().take() {
                let _ = tx.send((k, n, clean));
            }
        })));

        let stop_viewer = CancelToken::new();
        let sv_cl = stop_viewer.clone();
        let watch = tokio::spawn(async move {
            StreamProtocol::watch_async(&viewer_ch, |_| {}, Duration::from_secs(5), &sv_cl).await
        });

        let (watching, paced) = StreamProtocol::answer_async(&host_ch, &CancelToken::new())
            .await
            .unwrap();
        assert!(watching && paced);
        host.add("friend-1", "Lena", host_ch, paced);
        tokio::time::sleep(Duration::from_millis(50)).await;

        stop_viewer.cancel();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(5), watch)
                .await
                .unwrap()
                .unwrap(),
            Err(StreamError::Cancelled)
        ));
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), drop_rx)
                .await
                .unwrap()
                .unwrap(),
            ("friend-1".into(), "Lena".into(), true)
        );
    }

    #[tokio::test]
    async fn unexpected_drop_and_clean_host_shutdown_viewer_dropped_semantics() {
        let key = [0x82u8; 32];

        // 1. Unexpected drop without End -> ViewerDropped(..., clean_end = false)
        let (a1, b1) = duplex(64 * 1024);
        let host_ch = SecureChannel::new(a1, &key, true, None, true).unwrap();
        let viewer_ch = SecureChannel::new(b1, &key, false, None, true).unwrap();
        let host = StreamHost::new();
        let (drop_tx, drop_rx) = tokio::sync::oneshot::channel();
        let cell = Mutex::new(Some(drop_tx));
        host.set_on_viewer_dropped(Some(Arc::new(move |k, n, clean| {
            if let Some(tx) = cell.lock().unwrap().take() {
                let _ = tx.send((k, n, clean));
            }
        })));
        viewer_ch
            .send(&[StreamProtocol::WATCH, StreamProtocol::RECEIPTS])
            .await
            .unwrap();
        let (watching, paced) = StreamProtocol::answer_async(&host_ch, &CancelToken::new())
            .await
            .unwrap();
        assert!(watching && paced);
        host.add("friend-2", "Noah", host_ch, paced);
        tokio::time::sleep(Duration::from_millis(50)).await;
        viewer_ch.close().await;
        drop(viewer_ch);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), drop_rx)
                .await
                .unwrap()
                .unwrap(),
            ("friend-2".into(), "Noah".into(), false)
        );

        // 2. Host shutdown ends stream cleanly without triggering ViewerDropped
        let (a2, b2) = duplex(64 * 1024);
        let host_ch2 = SecureChannel::new(a2, &key, true, None, true).unwrap();
        let viewer_ch2 = SecureChannel::new(b2, &key, false, None, true).unwrap();
        let host2 = StreamHost::new();
        let drop_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let de_cl = Arc::clone(&drop_events);
        host2.set_on_viewer_dropped(Some(Arc::new(move |_, _, _| {
            de_cl.fetch_add(1, Ordering::SeqCst);
        })));
        let watch2 = tokio::spawn(async move {
            StreamProtocol::watch_async(&viewer_ch2, |_| {}, Duration::from_secs(5), &CancelToken::new())
                .await
        });
        let (w2, p2) = StreamProtocol::answer_async(&host_ch2, &CancelToken::new())
            .await
            .unwrap();
        assert!(w2);
        host2.add("friend-3", "Mia", host_ch2, p2);
        tokio::time::sleep(Duration::from_millis(50)).await;
        host2.shutdown().await;
        assert!(
            tokio::time::timeout(Duration::from_secs(5), watch2)
                .await
                .unwrap()
                .unwrap()
                .unwrap()
        );
        assert_eq!(drop_events.load(Ordering::SeqCst), 0);
    }
}

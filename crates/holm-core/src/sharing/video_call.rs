use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use aws_lc_rs::digest;
use thiserror::Error;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::diag::Diag;

use super::CancelToken;
use super::secure_channel::{ChannelError, SecureChannel};

#[derive(Debug, Error)]
pub enum CallError {
    #[error("bad picture size")]
    BadVideoSize,
    #[error("bad sound length")]
    BadAudioLength,
    #[error("operation cancelled")]
    Cancelled,
    #[error("Too many keepalive messages before call answer.")]
    TooManyKeepalives,
    #[error("Oversized call answer.")]
    OversizedAnswer,
    #[error("channel error: {0}")]
    Channel(#[from] ChannelError),
}

/// Answer to a call invitation, as received on the caller's side (or caller hangup on the callee's side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallAnswer {
    Accepted,
    Declined,
    Busy,
    NoAnswer,
    HungUp,
}

/// How a call (or one connection of it) ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallEnd {
    /// We hung up.
    Local,
    /// They hung up.
    HungUp,
    /// The connection dropped or went silent.
    Lost,
}

/// The messages of a video call and what they carry.
pub struct CallProtocol;

impl CallProtocol {
    pub const ACCEPT: u8 = b'A';
    pub const DECLINE: u8 = b'N';
    pub const VIDEO: u8 = b'V';
    pub const AUDIO: u8 = b'S';
    pub const STATE: u8 = b'M';
    pub const ALIVE: u8 = b'K';
    pub const END: u8 = b'E';
    pub const RECEIPT: u8 = b'Q';

    /// This Holm's call protocol version, sent after Accept.
    pub const VERSION: u8 = 1;

    /// Decline reasons. Anything else counts as declined.
    pub const DECLINED_BY_USER: u8 = 0;
    pub const DECLINED_BUSY: u8 = 1;
    pub const DECLINED_NO_ANSWER: u8 = 2;

    /// Sound: signed 16-bit little-endian samples, mono, 16 kHz.
    pub const SAMPLE_RATE: i32 = 16_000;
    /// Sound goes out in pieces of 40 ms.
    pub const CHUNK_SAMPLES: usize = (Self::SAMPLE_RATE as usize) / 25;
    /// Most sound one message may carry (half a second).
    pub const MAX_AUDIO_SAMPLES: usize = (Self::SAMPLE_RATE as usize) / 2;

    /// Video frame caps and pacing.
    pub const VIDEO_MAX_WIDTH: i32 = 640;
    pub const VIDEO_MAX_HEIGHT: i32 = 480;
    pub const VIDEO_FRAME_MS: u64 = 66;

    /// JPEG quality bounds.
    pub const START_QUALITY: i32 = 55;
    pub const MIN_QUALITY: i32 = 30;
    pub const MAX_QUALITY: i32 = 70;

    /// Connection timeouts and reconnect limits.
    pub const SILENCE: Duration = Duration::from_secs(12);
    pub const ALIVE_EVERY: Duration = Duration::from_secs(2);
    pub const RING: Duration = Duration::from_secs(45);
    pub const MAX_RECONNECTS: usize = 3;

    const CAMERA_ON: u8 = 1;
    const MICROPHONE_ON: u8 = 2;

    /// Deterministic 32-byte reconnect secret for attempt `1..=N` from the call's secret.
    pub fn reconnect_secret(secret: &[u8], attempt: i32) -> [u8; 32] {
        let label = format!("holm-call-reconnect:{attempt}");
        let mut ctx = digest::Context::new(&digest::SHA256);
        ctx.update(secret);
        ctx.update(label.as_bytes());
        let hash = ctx.finish();
        let mut out = [0u8; 32];
        out.copy_from_slice(hash.as_ref());
        out
    }

    /// Adaptive next JPEG quality from the last picture's round-trip time in milliseconds.
    pub fn next_quality(quality: i32, round_trip_ms: f64) -> i32 {
        let next = if round_trip_ms <= 0.0 {
            quality
        } else if round_trip_ms > 500.0 {
            quality - 10
        } else if round_trip_ms > 250.0 {
            quality - 4
        } else if round_trip_ms < 150.0 {
            quality + 2
        } else {
            quality
        };
        next.clamp(Self::MIN_QUALITY, Self::MAX_QUALITY)
    }

    /// Fits dimensions within `VIDEO_MAX_WIDTH x VIDEO_MAX_HEIGHT`, even-aligned, preserving aspect ratio.
    pub fn fit_video(width: i32, height: i32) -> (i32, i32) {
        let scale = (Self::VIDEO_MAX_WIDTH as f64 / (width.max(1) as f64))
            .min(Self::VIDEO_MAX_HEIGHT as f64 / (height.max(1) as f64))
            .min(1.0);
        let w = ((width as f64 * scale).round_ties_even() as i32) & !1;
        let h = ((height as f64 * scale).round_ties_even() as i32) & !1;
        (w.max(2), h.max(2))
    }

    pub fn accept_message() -> [u8; 2] {
        [Self::ACCEPT, Self::VERSION]
    }

    pub fn decline_message(reason: u8) -> [u8; 2] {
        [Self::DECLINE, reason]
    }

    pub fn read_answer(message: &[u8]) -> CallAnswer {
        if message.is_empty() {
            return CallAnswer::Declined;
        }
        match message[0] {
            Self::ACCEPT => CallAnswer::Accepted,
            Self::END => CallAnswer::HungUp,
            Self::DECLINE if message.len() > 1 && message[1] == Self::DECLINED_BUSY => {
                CallAnswer::Busy
            }
            Self::DECLINE if message.len() > 1 && message[1] == Self::DECLINED_NO_ANSWER => {
                CallAnswer::NoAnswer
            }
            _ => CallAnswer::Declined,
        }
    }

    pub fn video_message(jpeg: &[u8]) -> Result<Vec<u8>, CallError> {
        if jpeg.is_empty() || jpeg.len() + 1 > SecureChannel::MAX_PLAINTEXT {
            return Err(CallError::BadVideoSize);
        }
        let mut msg = Vec::with_capacity(1 + jpeg.len());
        msg.push(Self::VIDEO);
        msg.extend_from_slice(jpeg);
        Ok(msg)
    }

    pub fn audio_message(samples: &[i16]) -> Result<Vec<u8>, CallError> {
        if samples.is_empty() || samples.len() > Self::MAX_AUDIO_SAMPLES {
            return Err(CallError::BadAudioLength);
        }
        let mut msg = Vec::with_capacity(1 + samples.len() * 2);
        msg.push(Self::AUDIO);
        for &s in samples {
            msg.extend_from_slice(&s.to_le_bytes());
        }
        Ok(msg)
    }

    /// Decodes a sound message into PCM samples; `None` if malformed or oversized.
    pub fn read_audio(message: &[u8]) -> Option<Vec<i16>> {
        if message.len() < 3
            || message[0] != Self::AUDIO
            || !(message.len() - 1).is_multiple_of(2)
        {
            return None;
        }
        let count = (message.len() - 1) / 2;
        if count > Self::MAX_AUDIO_SAMPLES {
            return None;
        }
        let mut samples = Vec::with_capacity(count);
        for chunk in message[1..].as_chunks::<2>().0 {
            samples.push(i16::from_le_bytes(*chunk));
        }
        Some(samples)
    }

    pub fn state_message(camera: bool, microphone: bool) -> [u8; 2] {
        let mut bits = 0u8;
        if camera {
            bits |= Self::CAMERA_ON;
        }
        if microphone {
            bits |= Self::MICROPHONE_ON;
        }
        [Self::STATE, bits]
    }

    pub fn read_state(message: &[u8]) -> Option<(bool, bool)> {
        if message.len() >= 2 && message[0] == Self::STATE {
            Some((
                (message[1] & Self::CAMERA_ON) != 0,
                (message[1] & Self::MICROPHONE_ON) != 0,
            ))
        } else {
            None
        }
    }

    /// Waits for Accept, Decline, or Busy from the callee, skipping keepalive frames.
    pub async fn wait_for_answer_async(
        channel: &SecureChannel,
        cancel: &CancelToken,
    ) -> Result<CallAnswer, CallError> {
        let mut ignored = 0;
        loop {
            let recv_half = channel.recv_half();
            let mut handle = tokio::spawn(async move { recv_half.receive().await });
            let msg = tokio::select! {
                _ = cancel.cancelled() => return Err(CallError::Cancelled),
                res = &mut handle => {
                    res.map_err(|_| CallError::Channel(ChannelError::Closed))??
                }
            };
            if msg.is_empty() || (msg[0] == Self::ALIVE && msg.len() <= 8) {
                ignored += 1;
                if ignored > 60 {
                    return Err(CallError::TooManyKeepalives);
                }
                continue;
            }
            if msg.len() > 16 {
                return Err(CallError::OversizedAnswer);
            }
            return Ok(Self::read_answer(&msg));
        }
    }

    /// Sends `End`, giving up after 1 second if the connection is already gone.
    pub async fn say_end_async(channel: &SecureChannel) {
        let _ = tokio::time::timeout(Duration::from_secs(1), channel.send(&[Self::END])).await;
    }
}

pub type CallVideoCallback = Arc<dyn Fn(&[u8]) + Send + Sync>;
pub type CallAudioCallback = Arc<dyn Fn(&[i16]) + Send + Sync>;
pub type CallStateCallback = Arc<dyn Fn(bool, bool) + Send + Sync>;

struct QueueState {
    pending_state: Option<[u8; 2]>,
    receipt_pending: bool,
    audio: VecDeque<Vec<u8>>,
    video: Option<Vec<u8>>,
    video_on_the_way: bool,
    video_sent_at: Option<Instant>,
    round_trip_ms: f64,
}

type PendingFirstReceive = Option<JoinHandle<Result<Vec<u8>, ChannelError>>>;

struct SessionInner {
    channel: Arc<SecureChannel>,
    first_receive: Mutex<PendingFirstReceive>,
    receipt_patience: Duration,
    silence: Duration,
    alive_every: Duration,
    send_patience: Duration,
    q: Mutex<QueueState>,
    wake: Notify,
    dropped_audio: AtomicUsize,
    on_video: RwLock<Option<CallVideoCallback>>,
    on_audio: RwLock<Option<CallAudioCallback>>,
    on_state: RwLock<Option<CallStateCallback>>,
}

/// One connection of an accepted video call: exchanges audio, video, control state, and keepalives.
#[derive(Clone)]
pub struct CallSession {
    inner: Arc<SessionInner>,
}

impl CallSession {
    pub const MAX_QUEUED_AUDIO: usize = 6;
    /// Inbound per-second frame and byte caps to protect against a flooding peer.
    pub const MAX_VIDEO_PER_SECOND: u32 = 30;
    pub const MAX_AUDIO_PER_SECOND: u32 = 60;
    pub const MAX_STATE_PER_SECOND: u32 = 15;
    pub const MAX_RECEIPT_PER_SECOND: u32 = 40;
    pub const MAX_ALIVE_PER_SECOND: u32 = 15;
    pub const MAX_OTHER_PER_SECOND: u32 = 15;
    pub const MAX_TOTAL_FRAMES_PER_SECOND: u32 = 120;
    pub const MAX_INBOUND_BYTES_PER_SECOND: usize = 8 * 1024 * 1024;
    const MAX_CONTROL_PAYLOAD_BYTES: usize = 8;
    pub const DEFAULT_RECEIPT_PATIENCE: Duration = Duration::from_secs(4);
    const SEND_PATIENCE: Duration = Duration::from_secs(8);

    pub fn new(channel: Arc<SecureChannel>) -> Self {
        Self::with_first_receive(channel, None)
    }

    pub fn with_first_receive(
        channel: Arc<SecureChannel>,
        first_receive: Option<JoinHandle<Result<Vec<u8>, ChannelError>>>,
    ) -> Self {
        Self::with_options(
            channel,
            first_receive,
            Self::DEFAULT_RECEIPT_PATIENCE,
            CallProtocol::SILENCE,
            CallProtocol::ALIVE_EVERY,
        )
    }

    pub(crate) fn with_options(
        channel: Arc<SecureChannel>,
        first_receive: Option<JoinHandle<Result<Vec<u8>, ChannelError>>>,
        receipt_patience: Duration,
        silence: Duration,
        alive_every: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(SessionInner {
                channel,
                first_receive: Mutex::new(first_receive),
                receipt_patience,
                silence,
                alive_every,
                send_patience: Self::SEND_PATIENCE,
                q: Mutex::new(QueueState {
                    pending_state: None,
                    receipt_pending: false,
                    audio: VecDeque::new(),
                    video: None,
                    video_on_the_way: false,
                    video_sent_at: None,
                    round_trip_ms: 0.0,
                }),
                wake: Notify::new(),
                dropped_audio: AtomicUsize::new(0),
                on_video: RwLock::new(None),
                on_audio: RwLock::new(None),
                on_state: RwLock::new(None),
            }),
        }
    }

    pub fn set_on_video_received(&self, cb: Option<CallVideoCallback>) {
        *self.inner.on_video.write().unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn set_on_audio_received(&self, cb: Option<CallAudioCallback>) {
        *self.inner.on_audio.write().unwrap_or_else(|p| p.into_inner()) = cb;
    }

    pub fn set_on_state_received(&self, cb: Option<CallStateCallback>) {
        *self.inner.on_state.write().unwrap_or_else(|p| p.into_inner()) = cb;
    }

    /// True if a new picture can be queued now (last one was receipted or overdue and none is queued).
    pub fn video_ready(&self) -> bool {
        let mut q = self.inner.q.lock().unwrap_or_else(|p| p.into_inner());
        if q.video.is_some() {
            return false;
        }
        if q.video_on_the_way
            && q.video_sent_at
                .is_some_and(|t| t.elapsed() > self.inner.receipt_patience)
        {
            q.video_on_the_way = false;
        }
        !q.video_on_the_way
    }

    pub fn round_trip_ms(&self) -> f64 {
        self.inner
            .q
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .round_trip_ms
    }

    pub fn dropped_audio(&self) -> usize {
        self.inner.dropped_audio.load(Ordering::Acquire)
    }

    /// Queues a JPEG frame if [`Self::video_ready`]; returns `false` if dropped.
    pub fn send_video(&self, jpeg: &[u8]) -> bool {
        let Ok(msg) = CallProtocol::video_message(jpeg) else {
            return false;
        };
        {
            let mut q = self.inner.q.lock().unwrap_or_else(|p| p.into_inner());
            if q.video.is_some() {
                return false;
            }
            if q.video_on_the_way
                && q.video_sent_at
                    .is_some_and(|t| t.elapsed() <= self.inner.receipt_patience)
            {
                return false;
            }
            q.video_on_the_way = false;
            q.video = Some(msg);
        }
        self.inner.wake.notify_one();
        true
    }

    /// Queues audio samples, dropping oldest queued pieces when behind.
    pub fn send_audio(&self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        let Ok(msg) = CallProtocol::audio_message(samples) else {
            return;
        };
        {
            let mut q = self.inner.q.lock().unwrap_or_else(|p| p.into_inner());
            while q.audio.len() >= Self::MAX_QUEUED_AUDIO {
                q.audio.pop_front();
                self.inner.dropped_audio.fetch_add(1, Ordering::AcqRel);
            }
            q.audio.push_back(msg);
        }
        self.inner.wake.notify_one();
    }

    /// Tells them whether our camera and microphone are on (coalesced to the latest state).
    pub fn send_state(&self, camera: bool, microphone: bool) {
        let message = CallProtocol::state_message(camera, microphone);
        self.inner.q.lock().unwrap_or_else(|p| p.into_inner()).pending_state = Some(message);
        self.inner.wake.notify_one();
    }

    fn request_receipt(&self) {
        self.inner.q.lock().unwrap_or_else(|p| p.into_inner()).receipt_pending = true;
        self.inner.wake.notify_one();
    }

    /// Runs the read and write loops until local cancel, remote hangup, or connection loss.
    pub async fn run_async(&self, cancel: &CancelToken) -> CallEnd {
        let inner_cancel = cancel.child_token();
        let reader_fut = self.read_loop_async(&inner_cancel);
        let writer_fut = self.write_loop_async(&inner_cancel);
        tokio::pin!(reader_fut);
        tokio::pin!(writer_fut);

        let end = tokio::select! {
            r = &mut reader_fut => {
                inner_cancel.cancel();
                let _ = writer_fut.await;
                r
            }
            w = &mut writer_fut => {
                inner_cancel.cancel();
                let _ = reader_fut.await;
                w
            }
        };

        if cancel.is_cancelled() {
            CallProtocol::say_end_async(&self.inner.channel).await;
            return CallEnd::Local;
        }
        end
    }

    async fn read_loop_async(&self, cancel: &CancelToken) -> CallEnd {
        let mut pending = self
            .inner
            .first_receive
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        let mut window_start = Instant::now();
        let (mut video_in_win, mut audio_in_win, mut state_in_win) = (0u32, 0u32, 0u32);
        let (mut receipt_in_win, mut alive_in_win, mut other_in_win) = (0u32, 0u32, 0u32);
        let mut total_in_win = 0u32;
        let mut bytes_in_win = 0usize;

        loop {
            let mut read_handle = match pending.take() {
                Some(h) => h,
                None => {
                    let recv_half = self.inner.channel.recv_half();
                    tokio::spawn(async move { recv_half.receive().await })
                }
            };

            let msg = tokio::select! {
                _ = cancel.cancelled() => {
                    drop(read_handle);
                    return CallEnd::Local;
                }
                _ = tokio::time::sleep(self.inner.silence) => {
                    drop(read_handle);
                    return CallEnd::Lost;
                }
                res = &mut read_handle => match res {
                    Ok(Ok(m)) => m,
                    Ok(Err(e)) => {
                        Diag::log(&format!("Call: {e}"));
                        return CallEnd::Lost;
                    }
                    Err(_) => return CallEnd::Lost,
                }
            };

            if window_start.elapsed() >= Duration::from_secs(1) {
                window_start = Instant::now();
                video_in_win = 0;
                audio_in_win = 0;
                state_in_win = 0;
                receipt_in_win = 0;
                alive_in_win = 0;
                other_in_win = 0;
                total_in_win = 0;
                bytes_in_win = 0;
            }
            bytes_in_win += msg.len();
            total_in_win += 1;
            if total_in_win > Self::MAX_TOTAL_FRAMES_PER_SECOND
                || bytes_in_win > Self::MAX_INBOUND_BYTES_PER_SECOND
            {
                Diag::log("Call: peer exceeded inbound rate/bandwidth limits");
                return CallEnd::Lost;
            }
            // One more of a kind in this second; true once that is over its cap.
            let over = |count: &mut u32, max: u32| {
                *count += 1;
                *count > max
            };

            if msg.is_empty() {
                if over(&mut other_in_win, Self::MAX_OTHER_PER_SECOND) {
                    return CallEnd::Lost;
                }
                continue;
            }
            match msg[0] {
                CallProtocol::VIDEO if msg.len() > 1 => {
                    if over(&mut video_in_win, Self::MAX_VIDEO_PER_SECOND) {
                        return CallEnd::Lost;
                    }
                    self.request_receipt();
                    let cb = self
                        .inner
                        .on_video
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone();
                    if let Some(cb) = cb {
                        cb(&msg[1..]);
                    }
                }
                CallProtocol::AUDIO => {
                    if over(&mut audio_in_win, Self::MAX_AUDIO_PER_SECOND) {
                        return CallEnd::Lost;
                    }
                    if let Some(samples) = CallProtocol::read_audio(&msg) {
                        let cb = self
                            .inner
                            .on_audio
                            .read()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone();
                        if let Some(cb) = cb {
                            cb(&samples);
                        }
                    }
                }
                CallProtocol::STATE => {
                    if msg.len() > Self::MAX_CONTROL_PAYLOAD_BYTES
                        || over(&mut state_in_win, Self::MAX_STATE_PER_SECOND)
                    {
                        return CallEnd::Lost;
                    }
                    if let Some((cam, mic)) = CallProtocol::read_state(&msg) {
                        let cb = self
                            .inner
                            .on_state
                            .read()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone();
                        if let Some(cb) = cb {
                            cb(cam, mic);
                        }
                    }
                }
                CallProtocol::RECEIPT => {
                    if msg.len() > Self::MAX_CONTROL_PAYLOAD_BYTES
                        || over(&mut receipt_in_win, Self::MAX_RECEIPT_PER_SECOND)
                    {
                        return CallEnd::Lost;
                    }
                    let mut q = self.inner.q.lock().unwrap_or_else(|p| p.into_inner());
                    if q.video_on_the_way {
                        let took = q
                            .video_sent_at
                            .map(|t| (t.elapsed().as_secs_f64() * 1000.0).max(1e-6))
                            .unwrap_or(1e-6);
                        q.round_trip_ms = if q.round_trip_ms == 0.0 {
                            took
                        } else {
                            q.round_trip_ms * 0.6 + took * 0.4
                        };
                        q.video_on_the_way = false;
                    }
                }
                CallProtocol::END => {
                    if msg.len() > Self::MAX_CONTROL_PAYLOAD_BYTES {
                        return CallEnd::Lost;
                    }
                    return CallEnd::HungUp;
                }
                CallProtocol::ALIVE => {
                    if msg.len() > Self::MAX_CONTROL_PAYLOAD_BYTES
                        || over(&mut alive_in_win, Self::MAX_ALIVE_PER_SECOND)
                    {
                        return CallEnd::Lost;
                    }
                }
                _ => {
                    if over(&mut other_in_win, Self::MAX_OTHER_PER_SECOND) {
                        return CallEnd::Lost;
                    }
                }
            }
        }
    }

    async fn write_loop_async(&self, cancel: &CancelToken) -> CallEnd {
        let mut last_sent = Instant::now();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => return CallEnd::Local,
                _ = self.inner.wake.notified() => {}
                _ = tokio::time::sleep(self.inner.alive_every) => {}
            }

            while let Some(msg) = self.next_outgoing() {
                match self.send_with_patience(&msg, cancel).await {
                    Ok(()) => last_sent = Instant::now(),
                    Err(end) => return end,
                }
            }

            if last_sent.elapsed() >= self.inner.alive_every {
                match self
                    .send_with_patience(&[CallProtocol::ALIVE], cancel)
                    .await
                {
                    Ok(()) => last_sent = Instant::now(),
                    Err(end) => return end,
                }
            }
        }
    }

    async fn send_with_patience(&self, msg: &[u8], cancel: &CancelToken) -> Result<(), CallEnd> {
        tokio::select! {
            _ = cancel.cancelled() => Err(CallEnd::Local),
            _ = tokio::time::sleep(self.inner.send_patience) => Err(CallEnd::Lost),
            res = self.inner.channel.send(msg) => res.map_err(|_| CallEnd::Lost),
        }
    }

    /// Control first (coalesced state and receipt), then audio, then video.
    fn next_outgoing(&self) -> Option<Vec<u8>> {
        let mut q = self.inner.q.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(state) = q.pending_state.take() {
            return Some(state.to_vec());
        }
        if q.receipt_pending {
            q.receipt_pending = false;
            return Some(vec![CallProtocol::RECEIPT]);
        }
        if let Some(aud) = q.audio.pop_front() {
            return Some(aud);
        }
        if let Some(video) = q.video.take() {
            q.video_on_the_way = true;
            q.video_sent_at = Some(Instant::now());
            return Some(video);
        }
        None
    }
}

/// Collects microphone samples into fixed [`CallProtocol::CHUNK_SAMPLES`] chunks.
pub struct AudioChunker {
    chunk: [i16; CallProtocol::CHUNK_SAMPLES],
    filled: usize,
}

impl Default for AudioChunker {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioChunker {
    pub fn new() -> Self {
        Self {
            chunk: [0i16; CallProtocol::CHUNK_SAMPLES],
            filled: 0,
        }
    }

    pub fn add<F>(&mut self, mut samples: &[i16], mut on_chunk: F)
    where
        F: FnMut(&[i16]),
    {
        while !samples.is_empty() {
            let take = samples.len().min(self.chunk.len() - self.filled);
            self.chunk[self.filled..self.filled + take].copy_from_slice(&samples[..take]);
            self.filled += take;
            samples = &samples[take..];
            if self.filled < self.chunk.len() {
                continue;
            }
            on_chunk(&self.chunk);
            self.filled = 0;
        }
    }

    pub fn clear(&mut self) {
        self.filled = 0;
    }
}

/// Keeps incoming call audio on time: short silence cushion when dry, drop when far behind.
pub struct CallPlayout;

impl CallPlayout {
    pub const CUSHION_MS: i32 = 60;
    pub const MAX_BUFFERED_MS: i32 = 240;

    /// Returns `(silence_ms, drop)` for a piece of `piece_ms` given `buffered_ms` currently waiting.
    pub fn plan(buffered_ms: i32, piece_ms: i32) -> (i32, bool) {
        if buffered_ms + piece_ms > Self::MAX_BUFFERED_MS {
            (0, true)
        } else if buffered_ms <= 0 {
            (Self::CUSHION_MS, false)
        } else {
            (0, false)
        }
    }

    pub fn samples(ms: i32) -> i32 {
        CallProtocol::SAMPLE_RATE / 1000 * ms
    }

    pub fn milliseconds(samples: i32) -> i32 {
        samples * 1000 / CallProtocol::SAMPLE_RATE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::friends::{FriendIdentity, FriendNote, FriendNoteKind, FriendNotes};
    use crate::sharing::screen_stream::StreamProtocol;
    use crate::sharing::share_code::ShareCode;
    use tokio::io::duplex;

    #[test]
    fn call_note_opens_with_secret_and_rejects_missing_or_short_secret() {
        let noah = FriendIdentity::create("Noah", None).unwrap();
        let lena = FriendIdentity::create("Lena", None).unwrap();
        let secret = ShareCode::new_secret().to_vec();

        let mut note = FriendNote::new(FriendNoteKind::VideoCall, "Noah", 5);
        note.secret = Some(secret.clone());
        let wire = FriendNotes::seal(&noah, &lena.as_friend(), &note).unwrap();
        let (opened, sender) = FriendNotes::open(&lena, &wire).unwrap();
        assert_eq!(opened.kind, FriendNoteKind::VideoCall);
        assert_eq!(opened.secret.as_deref(), Some(secret.as_slice()));
        assert_eq!(sender, noah.public_key);

        let missing = FriendNotes::seal_kind(&noah, &lena.as_friend(), "video-call", "Noah", 5).unwrap();
        assert!(FriendNotes::open(&lena, &missing).is_none());

        let mut short_note = FriendNote::new(FriendNoteKind::VideoCall, "Noah", 5);
        short_note.secret = Some(vec![1, 2, 3, 4, 5]);
        let short_wire = FriendNotes::seal(&noah, &lena.as_friend(), &short_note).unwrap();
        assert!(FriendNotes::open(&lena, &short_wire).is_none());
    }

    #[test]
    fn reconnect_secrets_are_per_attempt_and_differ_from_streams() {
        let secret = ShareCode::new_secret();
        let c1 = CallProtocol::reconnect_secret(&secret, 1);
        let c1_again = CallProtocol::reconnect_secret(&secret, 1);
        let c2 = CallProtocol::reconnect_secret(&secret, 2);
        let s1 = StreamProtocol::reconnect_secret(&secret, 1);

        assert_eq!(c1.len(), 32);
        assert_eq!(c1, c1_again);
        assert_ne!(c1, c2);
        assert_ne!(c1, s1);
    }

    #[test]
    fn audio_roundtrip_and_invalid_rejected() {
        let samples = [0i16, 1, -1, i16::MAX, i16::MIN, 1234];
        let msg = CallProtocol::audio_message(&samples).unwrap();
        assert_eq!(CallProtocol::read_audio(&msg).as_deref(), Some(samples.as_slice()));

        assert!(CallProtocol::read_audio(&[CallProtocol::AUDIO, 1, 2, 3]).is_none());
        assert!(CallProtocol::read_audio(&[CallProtocol::AUDIO]).is_none());
        assert!(CallProtocol::read_audio(&[CallProtocol::VIDEO, 1, 2]).is_none());

        let mut too_long = vec![0u8; 1 + (CallProtocol::MAX_AUDIO_SAMPLES + 1) * 2];
        too_long[0] = CallProtocol::AUDIO;
        assert!(CallProtocol::read_audio(&too_long).is_none());

        let too_many = vec![0i16; CallProtocol::MAX_AUDIO_SAMPLES + 1];
        assert!(matches!(
            CallProtocol::audio_message(&too_many),
            Err(CallError::BadAudioLength)
        ));
    }

    #[test]
    fn state_answers_fit_video_and_quality_control() {
        for (cam, mic) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(
                CallProtocol::read_state(&CallProtocol::state_message(cam, mic)),
                Some((cam, mic))
            );
        }

        assert_eq!(
            CallProtocol::read_answer(&CallProtocol::accept_message()),
            CallAnswer::Accepted
        );
        assert_eq!(
            CallProtocol::read_answer(&CallProtocol::decline_message(CallProtocol::DECLINED_BY_USER)),
            CallAnswer::Declined
        );
        assert_eq!(
            CallProtocol::read_answer(&CallProtocol::decline_message(CallProtocol::DECLINED_BUSY)),
            CallAnswer::Busy
        );
        assert_eq!(
            CallProtocol::read_answer(&CallProtocol::decline_message(CallProtocol::DECLINED_NO_ANSWER)),
            CallAnswer::NoAnswer
        );
        assert_eq!(
            CallProtocol::read_answer(&[CallProtocol::END]),
            CallAnswer::HungUp
        );
        assert_eq!(
            CallProtocol::read_answer(&[CallProtocol::DECLINE]),
            CallAnswer::Declined
        );
        assert_eq!(CallProtocol::read_answer(&[]), CallAnswer::Declined);

        for ((w, h), expected) in [
            ((1280, 720), (640, 360)),
            ((640, 480), (640, 480)),
            ((320, 240), (320, 240)),
            ((1920, 1440), (640, 480)),
            ((480, 640), (360, 480)),
        ] {
            assert_eq!(CallProtocol::fit_video(w, h), expected);
        }

        assert_eq!(
            CallProtocol::next_quality(CallProtocol::START_QUALITY, 800.0),
            CallProtocol::START_QUALITY - 10
        );
        assert_eq!(
            CallProtocol::next_quality(CallProtocol::START_QUALITY, 300.0),
            CallProtocol::START_QUALITY - 4
        );
        assert_eq!(
            CallProtocol::next_quality(CallProtocol::START_QUALITY, 50.0),
            CallProtocol::START_QUALITY + 2
        );
        assert_eq!(
            CallProtocol::next_quality(CallProtocol::START_QUALITY, 0.0),
            CallProtocol::START_QUALITY
        );
        assert_eq!(
            CallProtocol::next_quality(CallProtocol::MIN_QUALITY, 5000.0),
            CallProtocol::MIN_QUALITY
        );
        assert_eq!(
            CallProtocol::next_quality(CallProtocol::MAX_QUALITY, 10.0),
            CallProtocol::MAX_QUALITY
        );
    }

    #[test]
    fn chunker_and_playout_planning() {
        let mut chunker = AudioChunker::new();
        let mut pieces = Vec::new();
        let input: Vec<i16> = (0..(CallProtocol::CHUNK_SAMPLES * 2 + 17))
            .map(|i| i as i16)
            .collect();

        chunker.add(&input[..100], |p| pieces.push(p.to_vec()));
        chunker.add(&input[100..], |p| pieces.push(p.to_vec()));

        assert_eq!(pieces.len(), 2);
        let joined: Vec<i16> = pieces.into_iter().flatten().collect();
        assert_eq!(joined, input[..CallProtocol::CHUNK_SAMPLES * 2]);

        assert_eq!(CallPlayout::plan(0, 40), (CallPlayout::CUSHION_MS, false));
        assert_eq!(CallPlayout::plan(100, 40), (0, false));
        assert_eq!(CallPlayout::plan(CallPlayout::MAX_BUFFERED_MS, 40), (0, true));
        assert_eq!(CallPlayout::samples(40), 640);
        assert_eq!(CallPlayout::milliseconds(640), 40);
    }

    #[tokio::test]
    async fn call_session_disconnects_peer_on_inbound_flood() {
        let (a_stream, b_stream) = duplex(1024 * 1024);
        let key = [0x62u8; 32];
        let caller = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let callee = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());

        let session = CallSession::new(callee);
        let cancel = CancelToken::new();
        let run = tokio::spawn(async move { session.run_async(&cancel).await });
        for _ in 0..CallSession::MAX_ALIVE_PER_SECOND + 5 {
            if caller.send(&[CallProtocol::ALIVE]).await.is_err() {
                break;
            }
        }
        let end = tokio::time::timeout(Duration::from_secs(5), run).await.unwrap().unwrap();
        assert_eq!(end, CallEnd::Lost);
    }

    #[tokio::test]
    async fn wait_for_answer_gives_up_on_keepalive_floods_and_oversized_answers() {
        let key = [0x63u8; 32];
        let cancel = CancelToken::new();
        let (a_stream, b_stream) = duplex(1024 * 1024);
        let caller = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let callee = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        for _ in 0..61 {
            callee.send(&[CallProtocol::ALIVE]).await.unwrap();
        }
        assert!(matches!(
            CallProtocol::wait_for_answer_async(&caller, &cancel).await,
            Err(CallError::TooManyKeepalives)
        ));

        let (a_stream, b_stream) = duplex(1024 * 1024);
        let caller = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let callee = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        callee.send(&[CallProtocol::ALIVE]).await.unwrap();
        callee.send(&[CallProtocol::ACCEPT; 17]).await.unwrap();
        assert!(matches!(
            CallProtocol::wait_for_answer_async(&caller, &cancel).await,
            Err(CallError::OversizedAnswer)
        ));
    }

    #[tokio::test]
    async fn call_session_exchanges_audio_video_state_receipts_and_hangup() {
        let (a_stream, b_stream) = duplex(1024 * 1024);
        let key = [0x61u8; 32];
        let caller = Arc::new(SecureChannel::new(a_stream, &key, true, None, true).unwrap());
        let callee = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());

        let a = CallSession::new(Arc::clone(&caller));
        let b = CallSession::new(Arc::clone(&callee));

        let (sound_tx, sound_rx) = tokio::sync::oneshot::channel();
        let (pic_tx, pic_rx) = tokio::sync::oneshot::channel();
        let (state_tx, state_rx) = tokio::sync::oneshot::channel();

        let stx = Mutex::new(Some(sound_tx));
        b.set_on_audio_received(Some(Arc::new(move |s| {
            if let Some(tx) = stx.lock().unwrap().take() {
                let _ = tx.send(s.to_vec());
            }
        })));
        let ptx = Mutex::new(Some(pic_tx));
        a.set_on_video_received(Some(Arc::new(move |p| {
            if let Some(tx) = ptx.lock().unwrap().take() {
                let _ = tx.send(p.to_vec());
            }
        })));
        let st_tx = Mutex::new(Some(state_tx));
        a.set_on_state_received(Some(Arc::new(move |c, m| {
            if let Some(tx) = st_tx.lock().unwrap().take() {
                let _ = tx.send((c, m));
            }
        })));

        let stop_a = CancelToken::new();
        let stop_b = CancelToken::new();
        let a_cl = a.clone();
        let b_cl = b.clone();
        let sa_cl = stop_a.clone();
        let sb_cl = stop_b.clone();
        let run_a = tokio::spawn(async move { a_cl.run_async(&sa_cl).await });
        let run_b = tokio::spawn(async move { b_cl.run_async(&sb_cl).await });

        let samples: Vec<i16> = (0..CallProtocol::CHUNK_SAMPLES)
            .map(|i| (i as i16).wrapping_mul(7))
            .collect();
        a.send_audio(&samples);
        assert!(b.send_video(&[0xFF, 0xD8, 1, 2, 3]));
        assert!(!b.send_video(&[9]));
        b.send_state(false, true);

        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), sound_rx)
                .await
                .unwrap()
                .unwrap(),
            samples
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), pic_rx)
                .await
                .unwrap()
                .unwrap(),
            vec![0xFF, 0xD8, 1, 2, 3]
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), state_rx)
                .await
                .unwrap()
                .unwrap(),
            (false, true)
        );

        for _ in 0..100 {
            if b.video_ready() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(b.video_ready());
        assert!(b.round_trip_ms() > 0.0);

        stop_a.cancel();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), run_a)
                .await
                .unwrap()
                .unwrap(),
            CallEnd::Local
        );
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), run_b)
                .await
                .unwrap()
                .unwrap(),
            CallEnd::HungUp
        );
    }

    #[tokio::test]
    async fn dropped_connection_and_ringing_receive_and_audio_queue_drop() {
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x62u8; 32];
        let caller = Arc::new(SecureChannel::new(a_stream, &key, true, None, true).unwrap());
        let callee = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());
        let a_sess = CallSession::new(Arc::clone(&caller));
        let run = tokio::spawn(async move { a_sess.run_async(&CancelToken::new()).await });
        callee.close().await;
        drop(callee);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), run)
                .await
                .unwrap()
                .unwrap(),
            CallEnd::Lost
        );

        // First receive started while ringing carries into CallSession
        let (a2, b2) = duplex(64 * 1024);
        let caller2 = Arc::new(SecureChannel::new(a2, &key, true, None, true).unwrap());
        let callee2 = Arc::new(SecureChannel::new(b2, &key, false, None, true).unwrap());
        let recv_half = callee2.recv_half();
        let ringing = tokio::spawn(async move { recv_half.receive().await });
        callee2.send(&CallProtocol::accept_message()).await.unwrap();
        assert_eq!(
            CallProtocol::wait_for_answer_async(&caller2, &CancelToken::new())
                .await
                .unwrap(),
            CallAnswer::Accepted
        );

        let b_sess = CallSession::with_first_receive(Arc::clone(&callee2), Some(ringing));
        let (tx, rx) = tokio::sync::oneshot::channel();
        let tx_cell = Mutex::new(Some(tx));
        b_sess.set_on_audio_received(Some(Arc::new(move |s| {
            if let Some(t) = tx_cell.lock().unwrap().take() {
                let _ = t.send(s.to_vec());
            }
        })));
        let stop = CancelToken::new();
        let b_cl = b_sess.clone();
        let stop_cl = stop.clone();
        let run_b = tokio::spawn(async move { b_cl.run_async(&stop_cl).await });
        caller2
            .send(&CallProtocol::audio_message(&[5, 6]).unwrap())
            .await
            .unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), rx)
                .await
                .unwrap()
                .unwrap(),
            vec![5, 6]
        );
        stop.cancel();
        assert_eq!(run_b.await.unwrap(), CallEnd::Local);

        // Unrunning session drops oldest audio beyond MaxQueuedAudio
        let (a3, _b3) = duplex(1024);
        let ch3 = Arc::new(SecureChannel::new(a3, &key, true, None, true).unwrap());
        let idle_sess = CallSession::new(ch3);
        for i in 0..(CallSession::MAX_QUEUED_AUDIO + 5) {
            idle_sess.send_audio(&[i as i16]);
        }
        assert_eq!(idle_sess.dropped_audio(), 5);
    }
}

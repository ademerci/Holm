//! Active video call coordinator (`LiveCall.cs`): opens speaker, microphone, and camera via
//! [`CallMediaPlatform`], pumps audio/video/state over [`CallSession`], reconnects via
//! [`CallProtocol::reconnect_secret`] up to [`CallProtocol::MAX_RECONNECTS`] consecutive drops,
//! and tears down all devices cleanly when the call ends.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle as StdJoinHandle;
use std::time::{Duration, Instant};

use holm_core::diag::Diag;
use holm_core::settings::Friend;
use holm_core::sharing::video_call::{
    AudioChunker, CallEnd, CallPlayout, CallProtocol, CallSession,
};
use holm_core::sharing::{CancelToken, ChannelError, RelayLink, SecureChannel, ShareCode};
use holm_platform::{
    CallDeviceProblem, CallMediaPlatform, CallSamples, CameraCapture, CameraFrame,
    MicrophoneCapture, ScreenImage, SpeakerOutput, UiDispatcher,
};
use tokio::task::JoinHandle;

use crate::social::beam_stream::encode_bgra_to_jpeg;
use crate::social::call_window::CallWindowController;

#[derive(Default)]
struct DeviceProblems {
    microphone: CallDeviceProblem,
    speaker: CallDeviceProblem,
    camera: CallDeviceProblem,
}

/// An accepted video call from the first connection to hang-up (`LiveCall.cs`).
pub struct LiveCall {
    friend: Friend,
    secret: Mutex<Vec<u8>>,
    initiator: bool,
    media: Arc<dyn CallMediaPlatform>,
    relay_fn: Arc<dyn Fn() -> (String, u16) + Send + Sync>,
    window: Arc<CallWindowController>,
    dispatcher: Arc<dyn UiDispatcher>,
    runtime_handle: Option<tokio::runtime::Handle>,
    hang_up: CancelToken,
    started: Instant,
    microphone_on: AtomicBool,
    camera_on: AtomicBool,
    has_mic: AtomicBool,
    has_camera: AtomicBool,
    camera_opening: AtomicBool,
    session: Arc<Mutex<Option<CallSession>>>,
    speaker: Arc<Mutex<Option<Box<dyn SpeakerOutput>>>>,
    microphone: Mutex<Option<Box<dyn MicrophoneCapture>>>,
    camera_state: Mutex<(Option<CancelToken>, Option<StdJoinHandle<()>>)>,
    problems: Mutex<DeviceProblems>,
}

impl LiveCall {
    pub fn new(
        friend: Friend,
        secret: Vec<u8>,
        initiator: bool,
        media: Arc<dyn CallMediaPlatform>,
        relay_fn: Arc<dyn Fn() -> (String, u16) + Send + Sync>,
        dispatcher: Arc<dyn UiDispatcher>,
        runtime_handle: Option<tokio::runtime::Handle>,
    ) -> Arc<Self> {
        let friend_name = friend.name.clone();
        let friend_color = friend.color.clone();
        Arc::new_cyclic(|weak: &std::sync::Weak<LiveCall>| {
            let w_mic = weak.clone();
            let w_cam = weak.clone();
            let w_hang = weak.clone();
            let window = CallWindowController::new(
                friend_name,
                friend_color,
                Arc::new(move || {
                    if let Some(call) = w_mic.upgrade() {
                        call.toggle_microphone();
                    }
                }),
                Arc::new(move || {
                    if let Some(call) = w_cam.upgrade() {
                        call.toggle_camera();
                    }
                }),
                Arc::new(move || {
                    if let Some(call) = w_hang.upgrade() {
                        call.hang_up();
                    }
                }),
            );
            Self {
                friend,
                secret: Mutex::new(secret),
                initiator,
                media,
                relay_fn,
                window,
                dispatcher,
                runtime_handle,
                hang_up: CancelToken::new(),
                started: Instant::now(),
                microphone_on: AtomicBool::new(true),
                camera_on: AtomicBool::new(true),
                has_mic: AtomicBool::new(false),
                has_camera: AtomicBool::new(false),
                camera_opening: AtomicBool::new(false),
                session: Arc::new(Mutex::new(None)),
                speaker: Arc::new(Mutex::new(None)),
                microphone: Mutex::new(None),
                camera_state: Mutex::new((None, None)),
                problems: Mutex::new(DeviceProblems::default()),
            }
        })
    }

    pub fn friend(&self) -> &Friend {
        &self.friend
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn window(&self) -> &Arc<CallWindowController> {
        &self.window
    }

    pub fn hang_up(&self) {
        self.hang_up.cancel();
    }

    /// Runs the call over `channel` (and reconnects after connection drops) until end or hang-up.
    pub async fn run_async(
        self: &Arc<Self>,
        channel: SecureChannel,
        mut first_receive: Option<JoinHandle<Result<Vec<u8>, ChannelError>>>,
    ) -> String {
        self.window.show_mine(true, true);
        self.open_devices_async().await;

        let why;
        let mut attempt: i32 = 0;
        let mut tries: usize = 0;
        let mut current = Some(Arc::new(channel));

        loop {
            if let Some(ch) = current.take() {
                let session = CallSession::with_first_receive(Arc::clone(&ch), first_receive.take());

                // Wire inbound audio playout
                let spk_slot = Arc::clone(&self.speaker);
                session.set_on_audio_received(Some(Arc::new(move |samples| {
                    let g = spk_slot.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(ref speaker) = *g else {
                        return;
                    };
                    let (silence_ms, drop_piece) = CallPlayout::plan(
                        speaker.buffered_ms(),
                        CallPlayout::milliseconds(samples.len() as i32),
                    );
                    if drop_piece {
                        return;
                    }
                    if silence_ms > 0 {
                        let zeros = vec![0i16; CallPlayout::samples(silence_ms).max(0) as usize];
                        speaker.write(&zeros);
                    }
                    speaker.write(samples);
                })));

                // Wire inbound video frames
                let win_v = Arc::clone(&self.window);
                let rt_v = self.runtime_handle.clone();
                let disp_v = Arc::clone(&self.dispatcher);
                session.set_on_video_received(Some(Arc::new(move |jpeg| {
                    win_v.show_their_picture(jpeg, rt_v.as_ref(), Some(&disp_v));
                })));

                // Wire remote camera/mic state updates
                // A burst of state messages is one update on the UI thread, with the last state.
                let win_s = Arc::clone(&self.window);
                let disp_s = Arc::clone(&self.dispatcher);
                let hang_s = self.hang_up.clone();
                let pending_state = Arc::new(AtomicI32::new(-1));
                let state_posted = Arc::new(AtomicBool::new(false));
                session.set_on_state_received(Some(Arc::new(move |cam, mic| {
                    pending_state.store(i32::from(cam) | (i32::from(mic) << 1), Ordering::Release);
                    if state_posted.swap(true, Ordering::AcqRel) {
                        return;
                    }
                    let (win, hang) = (Arc::clone(&win_s), hang_s.clone());
                    let (pending, posted) = (Arc::clone(&pending_state), Arc::clone(&state_posted));
                    disp_s.post(Box::new(move || {
                        posted.store(false, Ordering::Release);
                        let state = pending.swap(-1, Ordering::AcqRel);
                        if state >= 0 && !hang.is_cancelled() {
                            win.show_theirs(state & 1 != 0, state & 2 != 0);
                        }
                    }));
                })));

                let cam_now = self.camera_on.load(Ordering::Acquire) && self.has_camera.load(Ordering::Acquire);
                let mic_now = self.microphone_on.load(Ordering::Acquire) && self.has_mic.load(Ordering::Acquire);
                session.send_state(cam_now, mic_now);

                *self.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session.clone());
                self.window.connected();

                let close_tok = self.window.window_closed();
                let run = session.run_async(&self.hang_up);
                tokio::pin!(run);
                let end = tokio::select! {
                    e = &mut run => e,
                    _ = close_tok.cancelled() => {
                        self.hang_up.cancel();
                        // Let the session say goodbye, so the friend's call ends too (C# LiveCall).
                        let _ = tokio::time::timeout(Duration::from_secs(2), &mut run).await;
                        CallEnd::Local
                    }
                };

                *self.session.lock().unwrap_or_else(|e| e.into_inner()) = None;
                ch.close().await;

                match end {
                    CallEnd::Local => {
                        why = "Call ended".to_string();
                        break;
                    }
                    CallEnd::HungUp => {
                        why = format!("{} hung up", self.friend.name);
                        break;
                    }
                    CallEnd::Lost => {
                        Diag::log(&format!("Call with {}: connection lost", self.friend.name));
                        tries = 0;
                    }
                }
            }

            if self.hang_up.is_cancelled() || self.window.window_closed().is_cancelled() {
                why = "Call ended".to_string();
                break;
            }
            tries += 1;
            if tries > CallProtocol::MAX_RECONNECTS {
                why = "The connection was lost".to_string();
                break;
            }
            self.window.reconnecting(tries, CallProtocol::MAX_RECONNECTS);
            attempt += 1;
            current = self.reconnect_async(attempt).await.map(Arc::new);
        }

        self.hang_up();
        if let Some(leftover) = current.take() {
            leftover.close().await;
        }
        self.close_devices();
        self.secret.lock().unwrap_or_else(|e| e.into_inner()).fill(0);
        self.window.ended(&why);
        why
    }

    async fn reconnect_async(&self, attempt: i32) -> Option<SecureChannel> {
        let mut secret = {
            let own = self.secret.lock().unwrap_or_else(|e| e.into_inner());
            CallProtocol::reconnect_secret(&own, attempt)
        };
        let derived = (ShareCode::relay_token(&secret), ShareCode::key(&secret));
        secret.fill(0);
        let (Ok(token), Ok(key)) = derived else {
            return None;
        };
        let (host, port) = (self.relay_fn)();
        let wait_cancel = self.hang_up.child_token();
        let fut = RelayLink::connect_with_retry(
            &host,
            port,
            &token,
            Duration::from_secs(18),
            RelayLink::DEFAULT_RETRY_DELAY,
            &wait_cancel,
        );
        match tokio::time::timeout(Duration::from_secs(20), fut).await {
            Ok(Ok(stream)) => {
                Diag::log(&format!(
                    "Call with {}: reconnected ({attempt})",
                    self.friend.name
                ));
                SecureChannel::new(stream, &*key, self.initiator, None, true).ok()
            }
            Ok(Err(e)) => {
                if !self.hang_up.is_cancelled() {
                    Diag::log(&format!("Call reconnect {attempt}: {e}"));
                }
                None
            }
            Err(_) => {
                wait_cancel.cancel();
                Diag::log(&format!("Call reconnect {attempt}: timed out"));
                None
            }
        }
    }

    async fn open_devices_async(self: &Arc<Self>) {
        let me_mic = Arc::clone(self);
        let chunker = Arc::new(Mutex::new(AudioChunker::new()));
        let mic_cb: CallSamples = Arc::new(move |samples| {
            if !me_mic.microphone_on.load(Ordering::Acquire) {
                chunker.lock().unwrap_or_else(|e| e.into_inner()).clear();
                return;
            }
            let sess = me_mic
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let Some(session) = sess else {
                chunker.lock().unwrap_or_else(|e| e.into_inner()).clear();
                return;
            };
            let mut c = chunker.lock().unwrap_or_else(|e| e.into_inner());
            c.add(samples, |piece| session.send_audio(piece));
        });

        let spk_fut = self.media.open_speaker_async(CallProtocol::SAMPLE_RATE);
        let mic_fut = self.media.open_microphone_async(CallProtocol::SAMPLE_RATE, mic_cb);
        let (spk_dev, mic_dev) = tokio::join!(spk_fut, mic_fut);

        {
            let mut p = self.problems.lock().unwrap_or_else(|e| e.into_inner());
            p.speaker = spk_dev.problem;
            p.microphone = mic_dev.problem;
        }
        if let Some(spk) = spk_dev.device {
            *self.speaker.lock().unwrap_or_else(|e| e.into_inner()) = Some(spk);
        }
        let has_mic = mic_dev.device.is_some();
        self.has_mic.store(has_mic, Ordering::Release);
        *self.microphone.lock().unwrap_or_else(|e| e.into_inner()) = mic_dev.device;

        if self.hang_up.is_cancelled() {
            return;
        }
        self.show_problems();
        self.window.show_mine(
            self.microphone_on.load(Ordering::Acquire) && has_mic,
            self.camera_on.load(Ordering::Acquire),
        );
        self.start_camera();
    }

    fn start_camera(self: &Arc<Self>) {
        if self.hang_up.is_cancelled()
            || !self.camera_on.load(Ordering::Acquire)
            || self
                .camera_opening
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            return;
        }

        let me = Arc::clone(self);
        let open_task = async move {
            let opened = me
                .media
                .open_camera_async(CallProtocol::VIDEO_MAX_WIDTH, CallProtocol::VIDEO_MAX_HEIGHT)
                .await;
            {
                let mut p = me.problems.lock().unwrap_or_else(|e| e.into_inner());
                p.camera = opened.problem;
            }
            let Some(camera) = opened.device else {
                me.camera_on.store(false, Ordering::Release);
                me.has_camera.store(false, Ordering::Release);
                me.camera_opening.store(false, Ordering::Release);
                me.window
                    .show_mine(me.microphone_on.load(Ordering::Acquire) && me.has_mic.load(Ordering::Acquire), false);
                me.show_problems();
                if let Some(ref s) = *me.session.lock().unwrap_or_else(|e| e.into_inner()) {
                    s.send_state(
                        false,
                        me.microphone_on.load(Ordering::Acquire) && me.has_mic.load(Ordering::Acquire),
                    );
                }
                return;
            };
            if !me.camera_on.load(Ordering::Acquire) || me.hang_up.is_cancelled() {
                drop(camera);
                me.camera_opening.store(false, Ordering::Release);
                return;
            }
            let stop = CancelToken::new();
            let stop_loop = stop.clone();
            let cam_me = Arc::clone(&me);
            let join = std::thread::Builder::new()
                .name("holm-call-camera".to_string())
                .spawn(move || {
                    cam_me.camera_loop(camera, stop_loop);
                })
                .ok();
            {
                let mut cs = me.camera_state.lock().unwrap_or_else(|e| e.into_inner());
                *cs = (Some(stop), join);
            }
            me.has_camera.store(true, Ordering::Release);
            me.camera_opening.store(false, Ordering::Release);
            me.show_problems();
            if let Some(ref s) = *me.session.lock().unwrap_or_else(|e| e.into_inner()) {
                s.send_state(
                    true,
                    me.microphone_on.load(Ordering::Acquire) && me.has_mic.load(Ordering::Acquire),
                );
            }
        };

        if let Some(ref rt) = self.runtime_handle {
            rt.spawn(open_task);
        } else {
            let me2 = Arc::clone(self);
            std::thread::Builder::new()
                .name("holm-call-open-camera".to_string())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build()
                    {
                        rt.block_on(open_task);
                    } else {
                        me2.camera_opening.store(false, Ordering::Release);
                    }
                })
                .ok();
        }
    }

    fn stop_camera(&self) {
        self.has_camera.store(false, Ordering::Release);
        let (stop, join) = {
            let mut cs = self.camera_state.lock().unwrap_or_else(|e| e.into_inner());
            (cs.0.take(), cs.1.take())
        };
        if let Some(s) = stop {
            s.cancel();
        }
        if let Some(j) = join {
            let _ = j.join();
        }
    }

    fn close_devices(&self) {
        self.stop_camera();
        *self.microphone.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.has_mic.store(false, Ordering::Release);
        *self.speaker.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn toggle_microphone(self: &Arc<Self>) {
        if !self.has_mic.load(Ordering::Acquire) {
            return;
        }
        let prev = self.microphone_on.load(Ordering::Acquire);
        let next = !prev;
        self.microphone_on.store(next, Ordering::Release);
        let cam = self.camera_on.load(Ordering::Acquire) && self.has_camera.load(Ordering::Acquire);
        self.window.show_mine(next, cam);
        if let Some(ref s) = *self.session.lock().unwrap_or_else(|e| e.into_inner()) {
            s.send_state(cam, next);
        }
    }

    pub fn toggle_camera(self: &Arc<Self>) {
        let prev = self.camera_on.load(Ordering::Acquire);
        let next = !prev;
        self.camera_on.store(next, Ordering::Release);
        let mic = self.microphone_on.load(Ordering::Acquire) && self.has_mic.load(Ordering::Acquire);
        if next {
            {
                let mut p = self.problems.lock().unwrap_or_else(|e| e.into_inner());
                p.camera = CallDeviceProblem::None;
            }
            self.window.show_mine(mic, true);
            self.start_camera();
        } else {
            self.stop_camera();
            self.window.show_mine(mic, false);
            if let Some(ref s) = *self.session.lock().unwrap_or_else(|e| e.into_inner()) {
                s.send_state(false, mic);
            }
        }
    }

    fn show_problems(&self) {
        let p = self.problems.lock().unwrap_or_else(|e| e.into_inner());
        let text = if p.microphone != CallDeviceProblem::None {
            Some(problem_words("Microphone", p.microphone))
        } else if p.speaker != CallDeviceProblem::None {
            Some(problem_words("Speakers", p.speaker))
        } else if p.camera != CallDeviceProblem::None {
            Some(problem_words("Camera", p.camera))
        } else {
            None
        };
        self.window.notice(text.as_deref());
    }

    fn camera_loop(&self, camera: Box<dyn CameraCapture>, stop: CancelToken) {
        let mut quality = CallProtocol::START_QUALITY;
        let mut last_sent = Instant::now() - Duration::from_millis(CallProtocol::VIDEO_FRAME_MS);

        while !stop.is_cancelled() && !self.hang_up.is_cancelled() {
            let Some(frame) = camera.next(200) else {
                continue;
            };
            if stop.is_cancelled() || self.hang_up.is_cancelled() {
                break;
            }
            self.window.show_my_picture(&frame);
            let session = self
                .session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let Some(session) = session else {
                continue;
            };
            if !session.video_ready()
                || last_sent.elapsed() < Duration::from_millis(CallProtocol::VIDEO_FRAME_MS)
            {
                continue;
            }
            quality = CallProtocol::next_quality(quality, session.round_trip_ms());
            if let Some(img) = fit_camera_frame_bgra(&frame)
                && let Ok(jpeg) = encode_bgra_to_jpeg(&img, quality.clamp(1, 100) as u8)
                && session.send_video(&jpeg)
            {
                last_sent = Instant::now();
            }
        }
    }
}

pub fn problem_words(device: &str, problem: CallDeviceProblem) -> String {
    match problem {
        CallDeviceProblem::Missing => format!("{device}: none found"),
        CallDeviceProblem::Blocked => {
            format!("{device}: blocked by the system's privacy settings")
        }
        CallDeviceProblem::InUse => format!("{device}: another app is using it"),
        _ => format!("{device}: couldn't be opened"),
    }
}

/// Resizes `frame` to `CallProtocol::fit_video(w, h)` using bilinear filtering when needed,
/// returning a `ScreenImage` ready for [`encode_bgra_to_jpeg`].
pub fn fit_camera_frame_bgra(frame: &CameraFrame) -> Option<ScreenImage> {
    if frame.width <= 0 || frame.height <= 0 {
        return None;
    }
    let sw = frame.width as usize;
    let sh = frame.height as usize;
    let expected = sw.checked_mul(sh)?.checked_mul(4)?;
    if frame.bgra.len() < expected {
        return None;
    }
    let (dw, dh) = CallProtocol::fit_video(frame.width, frame.height);
    if dw == frame.width && dh == frame.height {
        return Some(ScreenImage {
            width: frame.width,
            height: frame.height,
            bgra: frame.bgra[..expected].to_vec(),
        });
    }
    let dw_u = dw as usize;
    let dh_u = dh as usize;
    let mut out = vec![0u8; dw_u * dh_u * 4];
    for y in 0..dh_u {
        let sy_f = ((y as f32 + 0.5) * (sh as f32 / dh_u as f32) - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy_f.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy_f - y0 as f32;
        for x in 0..dw_u {
            let sx_f = ((x as f32 + 0.5) * (sw as f32 / dw_u as f32) - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx_f.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx_f - x0 as f32;

            let i00 = (y0 * sw + x0) * 4;
            let i10 = (y0 * sw + x1) * 4;
            let i01 = (y1 * sw + x0) * 4;
            let i11 = (y1 * sw + x1) * 4;
            let dst = (y * dw_u + x) * 4;
            for c in 0..4 {
                let top = f32::from(frame.bgra[i00 + c]) * (1.0 - fx)
                    + f32::from(frame.bgra[i10 + c]) * fx;
                let bot = f32::from(frame.bgra[i01 + c]) * (1.0 - fx)
                    + f32::from(frame.bgra[i11 + c]) * fx;
                out[dst + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some(ScreenImage {
        width: dw,
        height: dh,
        bgra: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::sharing::video_call::CallProtocol;
    use holm_ui::QueueUiDispatcher;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;

    struct FakeMic;
    impl MicrophoneCapture for FakeMic {}

    struct FakeCam {
        frames: Mutex<VecDeque<CameraFrame>>,
    }

    impl CameraCapture for FakeCam {
        fn next(&self, _timeout_ms: i32) -> Option<CameraFrame> {
            let f = self.frames.lock().unwrap().pop_front();
            if f.is_none() {
                std::thread::sleep(Duration::from_millis(20));
            }
            f
        }
    }

    struct FakeCallMedia {
        speaker_problem: CallDeviceProblem,
        mic_problem: CallDeviceProblem,
        cam_problem: CallDeviceProblem,
        mic_sink: Mutex<Option<CallSamples>>,
        speaker_samples: Arc<Mutex<Vec<i16>>>,
        cam_frames: Mutex<VecDeque<CameraFrame>>,
    }

    impl FakeCallMedia {
        fn ok() -> Arc<Self> {
            Arc::new(Self {
                speaker_problem: CallDeviceProblem::None,
                mic_problem: CallDeviceProblem::None,
                cam_problem: CallDeviceProblem::None,
                mic_sink: Mutex::new(None),
                speaker_samples: Arc::new(Mutex::new(Vec::new())),
                cam_frames: Mutex::new(VecDeque::new()),
            })
        }
    }

    struct SharedSpeaker(Arc<Mutex<Vec<i16>>>);
    impl SpeakerOutput for SharedSpeaker {
        fn write(&self, samples: &[i16]) {
            self.0.lock().unwrap().extend_from_slice(samples);
        }
        fn buffered_ms(&self) -> i32 {
            0
        }
    }

    impl CallMediaPlatform for FakeCallMedia {
        fn is_supported(&self) -> bool {
            true
        }

        fn open_camera_async(
            &self,
            _max_width: i32,
            _max_height: i32,
        ) -> holm_platform::BoxFuture<'_, holm_platform::CallDevice<Box<dyn CameraCapture>>> {
            let prob = self.cam_problem;
            let frames = self.cam_frames.lock().unwrap().drain(..).collect();
            Box::pin(async move {
                if prob != CallDeviceProblem::None {
                    holm_platform::CallDevice::fail(prob)
                } else {
                    holm_platform::CallDevice::ok(Box::new(FakeCam {
                        frames: Mutex::new(frames),
                    }) as Box<dyn CameraCapture>)
                }
            })
        }

        fn open_microphone_async(
            &self,
            _sample_rate: i32,
            samples: CallSamples,
        ) -> holm_platform::BoxFuture<'_, holm_platform::CallDevice<Box<dyn MicrophoneCapture>>> {
            let prob = self.mic_problem;
            if prob == CallDeviceProblem::None {
                *self.mic_sink.lock().unwrap() = Some(samples);
            }
            Box::pin(async move {
                if prob != CallDeviceProblem::None {
                    holm_platform::CallDevice::fail(prob)
                } else {
                    holm_platform::CallDevice::ok(Box::new(FakeMic) as Box<dyn MicrophoneCapture>)
                }
            })
        }

        fn open_speaker_async(
            &self,
            _sample_rate: i32,
        ) -> holm_platform::BoxFuture<'_, holm_platform::CallDevice<Box<dyn SpeakerOutput>>> {
            let prob = self.speaker_problem;
            let spk = Arc::clone(&self.speaker_samples);
            Box::pin(async move {
                if prob != CallDeviceProblem::None {
                    holm_platform::CallDevice::fail(prob)
                } else {
                    holm_platform::CallDevice::ok(Box::new(SharedSpeaker(spk)) as Box<dyn SpeakerOutput>)
                }
            })
        }
    }

    #[test]
    fn problem_words_and_fit_camera_frame_bgra() {
        assert_eq!(
            problem_words("Microphone", CallDeviceProblem::Blocked),
            "Microphone: blocked by the system's privacy settings"
        );
        assert_eq!(
            problem_words("Camera", CallDeviceProblem::InUse),
            "Camera: another app is using it"
        );
        let big = CameraFrame {
            width: 1280,
            height: 720,
            bgra: vec![0x80u8; 1280 * 720 * 4],
        };
        let fitted = fit_camera_frame_bgra(&big).unwrap();
        assert_eq!((fitted.width, fitted.height), (640, 360));
    }

    #[tokio::test]
    async fn live_call_streams_audio_video_state_and_reports_hangup() {
        let media = FakeCallMedia::ok();
        media.cam_frames.lock().unwrap().push_back(CameraFrame {
            width: 16,
            height: 12,
            bgra: vec![0x44u8; 16 * 12 * 4],
        });

        let (a_stream, b_stream) = tokio::io::duplex(256 * 1024);
        let key = [0x33u8; 32];
        let mine = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let peer_ch = Arc::new(SecureChannel::new(b_stream, &key, false, None, true).unwrap());

        let friend = Friend {
            key: "k_ada".into(),
            name: "Ada".into(),
            topic: "t_ada".into(),
            ..Default::default()
        };
        let call = LiveCall::new(
            friend,
            b"secret-16-bytes!".to_vec(),
            true,
            media.clone(),
            Arc::new(|| ("127.0.0.1".into(), 4001)),
            Arc::new(QueueUiDispatcher::new()),
            Some(tokio::runtime::Handle::current()),
        );

        let peer_session = CallSession::new(Arc::clone(&peer_ch));
        let peer_got_video = Arc::new(AtomicUsize::new(0));
        let peer_got_audio = Arc::new(AtomicUsize::new(0));
        let gv = Arc::clone(&peer_got_video);
        let ga = Arc::clone(&peer_got_audio);
        peer_session.set_on_video_received(Some(Arc::new(move |_| {
            gv.fetch_add(1, Ordering::Relaxed);
        })));
        peer_session.set_on_audio_received(Some(Arc::new(move |_| {
            ga.fetch_add(1, Ordering::Relaxed);
        })));

        let peer_cancel = CancelToken::new();
        let peer_cancel_task = peer_cancel.clone();
        let ps = peer_session.clone();
        let peer_task = tokio::spawn(async move { ps.run_async(&peer_cancel_task).await });

        let call_run = Arc::clone(&call);
        let run_task = tokio::spawn(async move { call_run.run_async(mine, None).await });

        // Wait until mic callback registered & camera sent at least 1 frame
        for _ in 0..40 {
            if media.mic_sink.lock().unwrap().is_some()
                && call.window().snapshot().connected
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert!(call.window().snapshot().connected);

        // Push 1 chunk of mic samples and peer audio back
        if let Some(ref sink) = *media.mic_sink.lock().unwrap() {
            let chunk = vec![500i16; CallProtocol::CHUNK_SAMPLES];
            sink(&chunk);
        }
        peer_session.send_audio(&vec![123i16; CallProtocol::CHUNK_SAMPLES]);

        for _ in 0..50 {
            if peer_got_audio.load(Ordering::Relaxed) > 0
                && !media.speaker_samples.lock().unwrap().is_empty()
                && peer_got_video.load(Ordering::Relaxed) > 0
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert!(peer_got_audio.load(Ordering::Relaxed) > 0);
        assert!(peer_got_video.load(Ordering::Relaxed) > 0);
        assert!(!media.speaker_samples.lock().unwrap().is_empty());

        peer_cancel.cancel();
        let _ = peer_task.await;
        let why = run_task.await.unwrap();
        assert_eq!(why, "Ada hung up");
        assert_eq!(call.window().snapshot().end_reason.as_deref(), Some("Ada hung up"));
    }

    #[tokio::test]
    async fn live_call_reconnects_over_relay_with_deterministic_secret() {
        // The relay of this test is on this computer.
        holm_core::security::SecurityGuards::set_allow_loopback_for_tests(true);
        let secret = *b"0123456789abcdef";
        let reconnect_sec = CallProtocol::reconnect_secret(&secret, 1);
        let token = ShareCode::relay_token(&reconnect_sec).unwrap();
        let r_key = ShareCode::key(&reconnect_sec).unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        // Spawn simulated magic-wormhole relay for attempt 1
        let srv = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let mut n = 0;
            while !buf[..n].contains(&b'\n') {
                n += s1.read(&mut buf[n..]).await.unwrap();
            }
            let expected = holm_core::sharing::hex_lower(&token);
            assert!(std::str::from_utf8(&buf[..n]).unwrap().contains(&expected));
            s1.write_all(b"ok\n").await.unwrap();
            s1.flush().await.unwrap();

            let peer = Arc::new(SecureChannel::new(s1, &*r_key, false, None, true).unwrap());
            peer.send(&[CallProtocol::END]).await.unwrap();
            peer
        });

        let media = FakeCallMedia::ok();
        let (a_stream, b_stream) = tokio::io::duplex(64 * 1024);
        let init_key = [0x11u8; 32];
        let mine = SecureChannel::new(a_stream, &init_key, true, None, true).unwrap();
        drop(b_stream); // immediate drop -> CallEnd::Lost triggers reconnect attempt 1!

        let call = LiveCall::new(
            Friend {
                key: "k_bob".into(),
                name: "Bob".into(),
                topic: "t_bob".into(),
                ..Default::default()
            },
            secret.to_vec(),
            true,
            media,
            Arc::new(move || ("127.0.0.1".into(), port)),
            Arc::new(QueueUiDispatcher::new()),
            Some(tokio::runtime::Handle::current()),
        );

        let why = call.run_async(mine, None).await;
        let _ = srv.await.unwrap();
        assert_eq!(why, "Bob hung up");
    }
}

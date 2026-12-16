//! Video call window model, JPEG decoder (`MaxSide = 4096`), mirrored self-view converter,
//! and interactive `holm-ui::Scene` builder (`CallWindow.cs`).

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_core::sharing::CancelToken;
use holm_platform::{CameraFrame, UiDispatcher};
use holm_ui::display_list::{Brush, Color32, Rect, TextureFilter, TextureId};
use holm_ui::text::TextStyle;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, ImageNodeData, Look, NodeId, NodeKind, NodeTransform,
    PointerButton, Scene, TextNodeData, TextureStore,
};
use image::ImageReader;
use taffy::prelude::*;

use crate::windows::notch::home::clear_children;
use crate::windows::settings::social_shell::{avatar_color, initials_of};

pub const CALL_WINDOW_WIDTH: i32 = 960;
pub const CALL_WINDOW_HEIGHT: i32 = 620;
pub const CALL_WINDOW_MIN_WIDTH: i32 = 480;
pub const CALL_WINDOW_MIN_HEIGHT: i32 = 360;
pub const CALL_MAX_SIDE: u32 = 4096;
pub const CALL_MAX_PIXELS: u64 = 16_777_216;
pub const CALL_CLOSE_DELAY_MS: u64 = 3_000;

pub const CALL_RED: Color32 = Color32(0xFFFF_453A);

pub const CALL_MIC_GLYPH: char = '\u{E720}';
pub const CALL_MIC_OFF_GLYPH: char = '\u{EC54}';
pub const CALL_VIDEO_GLYPH: char = '\u{E714}';
pub const CALL_PHONE_GLYPH: char = '\u{E717}';
pub const CALL_FULLSCREEN_GLYPH: char = '\u{E740}';

pub const STAGE_BG: Color32 = Color32(0xFF10_1012);
pub const OVERLAY_BG: Color32 = Color32(0x9910_1012);
pub const BUTTON_FILL: Color32 = Color32(0x33FF_FFFF);
pub const BUTTON_HOVER: Color32 = Color32(0x55FF_FFFF);
pub const OFF_FILL: Color32 = Color32(0xEEFF_FFFF);
pub const ON_STAGE_INK: Color32 = Color32(0xFFFF_FFFF);
pub const OFF_INK: Color32 = Color32(0xFF10_1012);

static NEXT_CALL_TEX_ID: AtomicU64 = AtomicU64::new(1_800_000);

fn alloc_call_tex_id() -> TextureId {
    TextureId(NEXT_CALL_TEX_ID.fetch_add(1, Ordering::Relaxed))
}

#[derive(Debug, Clone)]
pub struct DecodedCallFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_premul: Vec<u8>,
}

/// Decodes a JPEG picture from the peer's camera while enforcing [`CALL_MAX_SIDE`] and pixel caps
/// before pixel allocation (`SafeBitmapDecode(jpeg, MaxSide = 4096)`).
pub fn decode_bounded_call_jpeg(bytes: &[u8]) -> Result<DecodedCallFrame, String> {
    if bytes.is_empty() {
        return Err("empty frame".to_string());
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("invalid call image header: {e}"))?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| format!("unreadable call image dimensions: {e}"))?;
    if w == 0 || h == 0 || w > CALL_MAX_SIDE || h > CALL_MAX_SIDE {
        return Err(format!(
            "call picture dimensions {w}x{h} exceed max side {CALL_MAX_SIDE}"
        ));
    }
    let pixels = u64::from(w) * u64::from(h);
    if pixels > CALL_MAX_PIXELS {
        return Err(format!(
            "call picture pixel count {pixels} exceeds cap {CALL_MAX_PIXELS}"
        ));
    }

    let reader2 = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("invalid call image header: {e}"))?;
    let dyn_img = reader2
        .decode()
        .map_err(|e| format!("call image decode failed: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let (dw, dh) = rgba.dimensions();
    if dw == 0
        || dh == 0
        || dw > CALL_MAX_SIDE
        || dh > CALL_MAX_SIDE
        || u64::from(dw) * u64::from(dh) > CALL_MAX_PIXELS
    {
        return Err("decoded call image dimensions exceed safety limits".to_string());
    }
    let raw = rgba.into_raw();
    let mut premul = Vec::with_capacity(raw.len());
    for px in raw.as_chunks::<4>().0 {
        let a = u16::from(px[3]);
        if a == 255 {
            premul.extend_from_slice(px);
        } else if a == 0 {
            premul.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            premul.push(((u16::from(px[0]) * a + 127) / 255) as u8);
            premul.push(((u16::from(px[1]) * a + 127) / 255) as u8);
            premul.push(((u16::from(px[2]) * a + 127) / 255) as u8);
            premul.push(px[3]);
        }
    }
    Ok(DecodedCallFrame {
        width: dw,
        height: dh,
        rgba_premul: premul,
    })
}

/// Converts a local BGRA camera frame into opaque RGBA pixels, mirrored horizontally for self-view.
pub fn camera_frame_to_rgba_mirrored(frame: &CameraFrame) -> Option<DecodedCallFrame> {
    if frame.width <= 0 || frame.height <= 0 {
        return None;
    }
    let w = frame.width as usize;
    let h = frame.height as usize;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if frame.bgra.len() < expected {
        return None;
    }
    let mut rgba_premul = vec![0u8; expected];
    let row_bytes = w * 4;
    for y in 0..h {
        let row_off = y * row_bytes;
        for x in 0..w {
            let src = row_off + (w - 1 - x) * 4;
            let dst = row_off + x * 4;
            rgba_premul[dst] = frame.bgra[src + 2];
            rgba_premul[dst + 1] = frame.bgra[src + 1];
            rgba_premul[dst + 2] = frame.bgra[src];
            rgba_premul[dst + 3] = 0xFF;
        }
    }
    Some(DecodedCallFrame {
        width: frame.width as u32,
        height: frame.height as u32,
        rgba_premul,
    })
}

pub fn format_elapsed(span: Duration) -> String {
    let total_secs = span.as_secs();
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours >= 1 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallWindowSnapshot {
    pub friend_name: String,
    pub friend_color: Option<String>,
    pub title: String,
    pub connected: bool,
    pub ended: bool,
    pub end_reason: Option<String>,
    pub status_text: String,
    pub placeholder_visible: bool,
    pub placeholder_note: String,
    pub their_camera: bool,
    pub their_mic: bool,
    pub my_camera: bool,
    pub my_mic: bool,
    pub notice: Option<String>,
    pub remote_opacity: f32,
    pub fullscreen: bool,
    pub close_requested: bool,
    pub got_remote_picture: bool,
    pub remote_frame_seq: u64,
    pub self_frame_seq: u64,
}

#[derive(Debug, Clone)]
pub struct CallWindowSceneRefs {
    pub remote_node: NodeId,
    pub self_node: NodeId,
    pub placeholder_node: NodeId,
    pub status_node: NodeId,
    pub their_mic_node: NodeId,
    pub notice_node: NodeId,
    pub mic_button: NodeId,
    pub cam_button: NodeId,
    pub hangup_button: NodeId,
    pub fullscreen_button: NodeId,
    pub remote_tex: Option<TextureId>,
    pub self_tex: Option<TextureId>,
}

enum StageClickStamp {
    Real(Instant),
    HostMs(u64),
}

struct CallWindowInner {
    friend_name: String,
    friend_color: Option<String>,
    connected: bool,
    connected_at: Option<Instant>,
    ended: bool,
    end_reason: Option<String>,
    ended_at: Option<Instant>,
    close_requested: bool,
    their_camera: bool,
    their_mic: bool,
    my_camera: bool,
    my_mic: bool,
    got_remote_picture: bool,
    reconnecting: Option<(usize, usize)>,
    status_text: String,
    notice: Option<String>,
    fullscreen: bool,
    remote_frame: Option<DecodedCallFrame>,
    remote_frame_seq: u64,
    self_frame: Option<DecodedCallFrame>,
    self_frame_seq: u64,
    remote_tex: Option<TextureId>,
    self_tex: Option<TextureId>,
    uploaded_remote_seq: u64,
    uploaded_self_seq: u64,
    on_toggle_mic: Option<Arc<dyn Fn() + Send + Sync>>,
    on_toggle_cam: Option<Arc<dyn Fn() + Send + Sync>>,
    on_hang_up: Option<Arc<dyn Fn() + Send + Sync>>,
    host_time_ms: Option<u64>,
    last_stage_click: Option<(StageClickStamp, f64, f64)>,
    ui_dispatcher: Option<Arc<dyn UiDispatcher>>,
}

/// Controller and scene state for an active video call window (`CallWindow.cs`).
pub struct CallWindowController {
    inner: Mutex<CallWindowInner>,
    decoding: AtomicBool,
    self_pending: AtomicBool,
    window_closed: CancelToken,
}

impl CallWindowController {
    pub fn new(
        friend_name: String,
        friend_color: Option<String>,
        on_toggle_mic: Arc<dyn Fn() + Send + Sync>,
        on_toggle_cam: Arc<dyn Fn() + Send + Sync>,
        on_hang_up: Arc<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(CallWindowInner {
                friend_name,
                friend_color,
                connected: false,
                connected_at: None,
                ended: false,
                end_reason: None,
                ended_at: None,
                close_requested: false,
                their_camera: true,
                their_mic: true,
                my_camera: true,
                my_mic: true,
                got_remote_picture: false,
                reconnecting: None,
                status_text: String::new(),
                notice: None,
                fullscreen: false,
                remote_frame: None,
                remote_frame_seq: 0,
                self_frame: None,
                self_frame_seq: 0,
                remote_tex: None,
                self_tex: None,
                uploaded_remote_seq: 0,
                uploaded_self_seq: 0,
                on_toggle_mic: Some(on_toggle_mic),
                on_toggle_cam: Some(on_toggle_cam),
                on_hang_up: Some(on_hang_up),
                host_time_ms: None,
                last_stage_click: None,
                ui_dispatcher: None,
            }),
            decoding: AtomicBool::new(false),
            self_pending: AtomicBool::new(false),
            window_closed: CancelToken::new(),
        })
    }

    pub fn window_closed(&self) -> CancelToken {
        self.window_closed.clone()
    }

    pub fn set_dispatcher(&self, dispatcher: Arc<dyn UiDispatcher>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ui_dispatcher = Some(dispatcher);
    }

    fn notify_ui(&self) {
        let disp = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ui_dispatcher
            .clone();
        if let Some(d) = disp {
            d.post(Box::new(|| {}));
        }
    }

    /// Marks the call as connected and starts the call timer (`CallWindow.Connected`).
    pub fn connected(&self) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ended {
                return;
            }
            g.reconnecting = None;
            if !g.connected {
                g.connected = true;
                g.connected_at = Some(Instant::now());
            }
            if let Some(at) = g.connected_at {
                g.status_text = format_elapsed(at.elapsed());
            }
        }
        self.notify_ui();
    }

    /// Shows the reconnecting status and dims the remote frame (`CallWindow.Reconnecting`).
    pub fn reconnecting(&self, attempt: usize, of: usize) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ended {
                return;
            }
            g.reconnecting = Some((attempt, of));
            g.status_text = format!("Reconnecting ({attempt}/{of})…");
        }
        self.notify_ui();
    }

    /// Updates or clears the device notice banner (`CallWindow.Notice`).
    pub fn notice(&self, text: Option<&str>) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.notice = text
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
        self.notify_ui();
    }

    /// Marks the call as ended and schedules automatic window close after 3 s (`CallWindow.Ended`).
    pub fn ended(&self, why: &str) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ended {
                return;
            }
            g.ended = true;
            g.reconnecting = None;
            g.end_reason = Some(why.to_string());
            g.status_text = why.to_string();
            g.ended_at = Some(Instant::now());
        }
        self.notify_ui();
    }

    /// Updates local microphone and camera state indicators (`CallWindow.ShowMine`).
    pub fn show_mine(&self, microphone: bool, camera: bool) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.my_mic = microphone;
            g.my_camera = camera;
            if !camera {
                g.self_frame = None;
            }
        }
        self.notify_ui();
    }

    /// Updates remote peer camera and microphone state indicators (`CallWindow.ShowTheirs`).
    pub fn show_theirs(&self, camera: bool, microphone: bool) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.their_camera = camera;
            g.their_mic = microphone;
        }
        self.notify_ui();
    }

    /// Decodes a remote JPEG picture off the UI thread (`CallWindow.ShowTheirPicture`).
    /// Drops incoming frames if a previous decode is still running.
    pub fn show_their_picture(
        self: &Arc<Self>,
        jpeg: &[u8],
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Option<&Arc<dyn UiDispatcher>>,
    ) {
        if self.window_closed.is_cancelled() {
            return;
        }
        {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.ended {
                return;
            }
        }
        if self
            .decoding
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let bytes = jpeg.to_vec();
        let me = Arc::clone(self);
        let disp = dispatcher.cloned();
        let decode_task = move || {
            let decoded = decode_bounded_call_jpeg(&bytes);
            if let Ok(frame) = decoded {
                let mut g = me.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !me.window_closed.is_cancelled() && !g.ended {
                    g.remote_frame = Some(frame);
                    g.remote_frame_seq = g.remote_frame_seq.saturating_add(1);
                    g.got_remote_picture = true;
                }
            }
            me.decoding.store(false, Ordering::Release);
            if let Some(d) = disp {
                d.post(Box::new(|| {}));
            }
        };
        if let Some(handle) = rt {
            handle.spawn_blocking(decode_task);
        } else {
            decode_task();
        }
    }

    /// Stores a mirrored self-view frame (`CallWindow.ShowMyPicture`), skipping if one is pending.
    pub fn show_my_picture(&self, frame: &CameraFrame) {
        if self.window_closed.is_cancelled() {
            return;
        }
        if self
            .self_pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let converted = camera_frame_to_rgba_mirrored(frame);
        let stored = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.my_camera
                && !g.ended
                && !self.window_closed.is_cancelled()
                && let Some(decoded) = converted
            {
                g.self_frame = Some(decoded);
                g.self_frame_seq = g.self_frame_seq.saturating_add(1);
                true
            } else {
                false
            }
        };
        self.self_pending.store(false, Ordering::Release);
        if stored {
            self.notify_ui();
        }
    }

    /// Advances the call clock and handles the 3-second auto-close countdown after end.
    pub fn tick(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.ended && g.connected && g.reconnecting.is_none()
            && let Some(at) = g.connected_at
        {
            g.status_text = format_elapsed(at.elapsed());
        }
        if g.ended
            && !g.close_requested
            && let Some(at) = g.ended_at
            && at.elapsed() >= Duration::from_millis(CALL_CLOSE_DELAY_MS)
        {
            g.close_requested = true;
        }
    }

    /// Force-completes auto-close timing cleanly for deterministic tests.
    #[cfg(test)]
    pub(crate) fn force_close_timer_elapsed_for_test(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.ended {
            g.ended_at = Some(Instant::now() - Duration::from_millis(CALL_CLOSE_DELAY_MS + 10));
            g.close_requested = true;
        }
    }

    pub fn toggle_microphone(&self) {
        let cb = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.on_toggle_mic.clone()
        };
        if let Some(cb) = cb {
            cb();
        }
    }

    pub fn toggle_camera(&self) {
        let cb = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.on_toggle_cam.clone()
        };
        if let Some(cb) = cb {
            cb();
        }
    }

    pub fn hang_up(&self) {
        let cb = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.on_hang_up.clone()
        };
        if let Some(cb) = cb {
            cb();
        }
    }

    pub fn toggle_fullscreen(&self) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.fullscreen = !g.fullscreen;
        }
        self.notify_ui();
    }

    /// Updates the monotonic host clock used to measure double-click timing deterministically.
    pub fn set_host_time_s(&self, now_s: f64) {
        if now_s.is_finite() && now_s >= 0.0 {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .host_time_ms = Some((now_s * 1000.0).round() as u64);
        }
    }

    pub fn on_stage_pointer_down(&self, x: f64, y: f64) {
        let toggled = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let now_stamp = match g.host_time_ms {
                Some(ms) => StageClickStamp::HostMs(ms),
                None => StageClickStamp::Real(Instant::now()),
            };
            let is_dbl = g.last_stage_click.as_ref().is_some_and(|(at, px, py)| {
                let within_time = match (at, &now_stamp) {
                    (StageClickStamp::HostMs(prev), StageClickStamp::HostMs(cur)) => {
                        *cur >= *prev && cur.saturating_sub(*prev) <= 450
                    }
                    (StageClickStamp::Real(prev), StageClickStamp::Real(cur)) => {
                        cur.saturating_duration_since(*prev) <= Duration::from_millis(450)
                    }
                    _ => false,
                };
                within_time && (x - px).abs() <= 6.0 && (y - py).abs() <= 6.0
            });
            if is_dbl {
                g.last_stage_click = None;
                g.fullscreen = !g.fullscreen;
                true
            } else {
                g.last_stage_click = Some((now_stamp, x, y));
                false
            }
        };
        if toggled {
            self.notify_ui();
        }
    }

    pub fn handle_key(&self, key_name: &str) -> bool {
        match key_name {
            "F11" | "f11" => {
                self.toggle_fullscreen();
                true
            }
            "Escape" | "escape" => {
                let exited = {
                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.fullscreen {
                        g.fullscreen = false;
                        true
                    } else {
                        false
                    }
                };
                if exited {
                    self.notify_ui();
                }
                exited
            }
            "M" | "m" => {
                self.toggle_microphone();
                true
            }
            "V" | "v" => {
                self.toggle_camera();
                true
            }
            _ => false,
        }
    }

    /// Marks the OS window closed, cancels `window_closed`, hangs up, and drops UI callbacks.
    pub fn mark_closed_by_user(&self) {
        self.window_closed.cancel();
        let hang_cb = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.close_requested = true;
            g.remote_frame = None;
            g.self_frame = None;
            let cb = g.on_hang_up.take();
            g.on_toggle_mic = None;
            g.on_toggle_cam = None;
            g.ui_dispatcher = None;
            cb
        };
        if let Some(cb) = hang_cb {
            cb();
        }
    }

    pub fn release_textures(&self, textures: &mut TextureStore) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = g.remote_tex.take() {
            textures.remove(id);
        }
        if let Some(id) = g.self_tex.take() {
            textures.remove(id);
        }
    }

    pub fn latest_remote_frame(&self) -> Option<DecodedCallFrame> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remote_frame
            .clone()
    }

    pub fn latest_self_frame(&self) -> Option<DecodedCallFrame> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .self_frame
            .clone()
    }

    pub fn snapshot(&self) -> CallWindowSnapshot {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let placeholder_visible = g.ended || !g.their_camera || !g.got_remote_picture;
        let placeholder_note = if let Some(ref reason) = g.end_reason {
            reason.clone()
        } else if !g.connected {
            "Connecting…".to_string()
        } else if !g.their_camera {
            "Camera off".to_string()
        } else {
            "Waiting for their camera…".to_string()
        };
        let remote_opacity = if g.ended || !g.got_remote_picture || !g.their_camera {
            0.0
        } else if g.reconnecting.is_some() {
            0.4
        } else {
            1.0
        };
        CallWindowSnapshot {
            friend_name: g.friend_name.clone(),
            friend_color: g.friend_color.clone(),
            title: format!("Video call with {}", g.friend_name),
            connected: g.connected,
            ended: g.ended,
            end_reason: g.end_reason.clone(),
            status_text: g.status_text.clone(),
            placeholder_visible,
            placeholder_note,
            their_camera: g.their_camera,
            their_mic: g.their_mic,
            my_camera: g.my_camera,
            my_mic: g.my_mic,
            notice: g.notice.clone(),
            remote_opacity,
            fullscreen: g.fullscreen,
            close_requested: g.close_requested,
            got_remote_picture: g.got_remote_picture,
            remote_frame_seq: g.remote_frame_seq,
            self_frame_seq: g.self_frame_seq,
        }
    }

    /// Builds an interactive `holm-ui::Scene` matching `CallWindow.cs` and uploads updated remote/self textures.
    pub fn render_scene(
        self: &Arc<Self>,
        scene: &mut Scene,
        mut textures: Option<&mut TextureStore>,
        width: f32,
        height: f32,
        font_family: &str,
    ) -> CallWindowSceneRefs {
        let snap = self.snapshot();
        let (remote_tex, self_tex, remote_dims, self_dims) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref mut tex_store) = textures {
                if g.remote_frame_seq != g.uploaded_remote_seq {
                    if g.remote_tex.is_none() && g.remote_frame.is_some() {
                        g.remote_tex = Some(alloc_call_tex_id());
                    }
                    if let (Some(id), Some(frame)) = (g.remote_tex, g.remote_frame.as_ref()) {
                        tex_store.insert_rgba_premul(
                            id,
                            frame.width,
                            frame.height,
                            frame.rgba_premul.clone(),
                        );
                        g.uploaded_remote_seq = g.remote_frame_seq;
                    }
                }
                if g.self_frame_seq != g.uploaded_self_seq {
                    if g.self_tex.is_none() && g.self_frame.is_some() {
                        g.self_tex = Some(alloc_call_tex_id());
                    }
                    if let (Some(id), Some(frame)) = (g.self_tex, g.self_frame.as_ref()) {
                        tex_store.insert_rgba_premul(
                            id,
                            frame.width,
                            frame.height,
                            frame.rgba_premul.clone(),
                        );
                        g.uploaded_self_seq = g.self_frame_seq;
                    }
                }
            }
            (
                g.remote_tex,
                g.self_tex,
                g.remote_frame.as_ref().map(|f| (f.width, f.height)),
                g.self_frame.as_ref().map(|f| (f.width, f.height)),
            )
        };

        let root = scene.root;
        clear_children(scene, root);

        let stage = scene.add_node(
            root,
            Style {
                size: Size {
                    width: length(width.max(1.0)),
                    height: length(height.max(1.0)),
                },
                position: Position::Relative,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(STAGE_BG)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let ctrl_stage = Arc::clone(self);
        if let Some(n) = scene.nodes.get_mut(stage) {
            n.handlers.on_pointer_down = Some(Arc::new(move |_id, ev| {
                if ev.button == Some(PointerButton::Left) {
                    ev.handled = true;
                    ctrl_stage.on_stage_pointer_down(f64::from(ev.x), f64::from(ev.y));
                }
            }));
        }

        let fill_argb = snap
            .friend_color
            .as_deref()
            .and_then(holm_core::design::Designs::try_color)
            .unwrap_or_else(|| avatar_color(&snap.friend_name));
        let face_fill = Color32(fill_argb);
        let initials = initials_of(&snap.friend_name);

        // Placeholder column (friend's face while camera is off or before first picture)
        let placeholder_node = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(0.0),
                    height: length(12.0),
                },
                display: if snap.placeholder_visible {
                    Display::Flex
                } else {
                    Display::None
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let big_face = scene.add_node(
            placeholder_node,
            Style {
                size: Size {
                    width: length(112.0),
                    height: length(112.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(face_fill)),
                border: None,
                radii: [56.0; 4],
                shadow: None,
            },
        );
        let big_face_txt = scene.add_node(
            big_face,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                initials.clone(),
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 42.0,
                    weight: 600,
                    color: Look::ink_on_color(face_fill),
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(big_face_txt) {
            n.handlers.transparent_to_hit = true;
        }
        scene.add_node(
            placeholder_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                snap.friend_name.clone(),
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 20.0,
                    weight: 600,
                    color: ON_STAGE_INK,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            placeholder_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                snap.placeholder_note.clone(),
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 13.0,
                    color: Color32(0xAAFF_FFFF),
                    ..TextStyle::default()
                },
            ))),
        );

        // Remote video frame (centered uniform fit, opacity driven by remote_opacity)
        let remote_node = if let (Some(tid), Some((rw, rh))) = (remote_tex, remote_dims) {
            let scale = (width.max(1.0) / rw.max(1) as f32).min(height.max(1.0) / rh.max(1) as f32);
            let fit_w = (rw as f32 * scale).max(1.0);
            let fit_h = (rh as f32 * scale).max(1.0);
            let n = scene.add_node(
                stage,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(((width - fit_w) * 0.5).max(0.0)),
                        top: length(((height - fit_h) * 0.5).max(0.0)),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(fit_w),
                        height: length(fit_h),
                    },
                    display: if snap.remote_opacity > 0.0 {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..Default::default()
                },
                NodeKind::Image(ImageNodeData {
                    texture: tid,
                    intrinsic_size: [rw as f32, rh as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Linear,
                    radii: [0.0; 4],
                }),
            );
            scene.set_transform(
                n,
                NodeTransform {
                    opacity: snap.remote_opacity,
                    ..NodeTransform::default()
                },
            );
            n
        } else {
            scene.add_node(
                stage,
                Style {
                    display: Display::None,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            )
        };
        if let Some(n) = scene.nodes.get_mut(remote_node) {
            n.handlers.transparent_to_hit = true;
        }

        // Device notice banner
        let notice_node = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(16.0),
                    top: auto(),
                    right: length(16.0),
                    bottom: length(92.0),
                },
                align_self: Some(AlignSelf::CENTER),
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                display: if snap.notice.is_some() {
                    Display::Flex
                } else {
                    Display::None
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(ref text) = snap.notice {
            let box_pill = scene.add_node(
                notice_node,
                Style {
                    padding: taffy::Rect {
                        left: length(12.0),
                        right: length(12.0),
                        top: length(6.0),
                        bottom: length(7.0),
                    },
                    max_size: Size {
                        width: length(484.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(OVERLAY_BG)),
                    border: None,
                    radii: [10.0; 4],
                    shadow: None,
                },
            );
            scene.add_node(
                box_pill,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    text.clone(),
                    TextStyle {
                        font_family: font_family.to_string(),
                        font_size: 12.0,
                        color: ON_STAGE_INK,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        // Self camera mirror box (208x128 bottom-right)
        let self_frame = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: auto(),
                    top: auto(),
                    right: length(16.0),
                    bottom: length(92.0),
                },
                size: Size {
                    width: length(208.0),
                    height: length(128.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                overflow: taffy::Point {
                    x: taffy::Overflow::Clip,
                    y: taffy::Overflow::Clip,
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(OVERLAY_BG)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(Color32(0x40FF_FFFF)),
                    width: 1.0,
                }),
                radii: [12.0; 4],
                shadow: None,
            },
        );
        let self_node = if snap.my_camera
            && let (Some(tid), Some((sw, sh))) = (self_tex, self_dims)
        {
            scene.add_node(
                self_frame,
                Style {
                    size: Size {
                        width: length(208.0),
                        height: length(128.0),
                    },
                    ..Default::default()
                },
                NodeKind::Image(ImageNodeData {
                    texture: tid,
                    intrinsic_size: [sw as f32, sh as f32],
                    uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: TextureFilter::Linear,
                    radii: [11.0; 4],
                }),
            )
        } else {
            scene.add_node(
                self_frame,
                Style::default(),
                NodeKind::Icon {
                    codepoint: CALL_VIDEO_GLYPH,
                    size: 22.0,
                    color: Color32(0xAAFF_FFFF),
                },
            )
        };

        // Top-left friend + mute + elapsed pill
        let top_pill = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(14.0),
                    top: length(14.0),
                    right: auto(),
                    bottom: auto(),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(14.0),
                    top: length(5.0),
                    bottom: length(5.0),
                },
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(OVERLAY_BG)),
                border: None,
                radii: [16.0; 4],
                shadow: None,
            },
        );
        let small_face = scene.add_node(
            top_pill,
            Style {
                size: Size {
                    width: length(24.0),
                    height: length(24.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(face_fill)),
                border: None,
                radii: [12.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            small_face,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                initials,
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 9.5,
                    weight: 600,
                    color: Look::ink_on_color(face_fill),
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            top_pill,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                snap.friend_name,
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 13.0,
                    weight: 600,
                    color: ON_STAGE_INK,
                    ..TextStyle::default()
                },
            ))),
        );
        let their_mic_node = scene.add_node(
            top_pill,
            Style {
                display: if snap.their_mic {
                    Display::None
                } else {
                    Display::Flex
                },
                ..Default::default()
            },
            NodeKind::Icon {
                codepoint: CALL_MIC_OFF_GLYPH,
                size: 13.0,
                color: CALL_RED,
            },
        );
        let status_node = scene.add_node(
            top_pill,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                snap.status_text,
                TextStyle {
                    font_family: font_family.to_string(),
                    font_size: 12.0,
                    color: Color32(0xAAFF_FFFF),
                    ..TextStyle::default()
                },
            ))),
        );

        // Top-right fullscreen toggle button
        let fullscreen_button = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: auto(),
                    top: length(14.0),
                    right: length(14.0),
                    bottom: auto(),
                },
                size: Size {
                    width: length(34.0),
                    height: length(34.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(BUTTON_FILL)),
                border: None,
                radii: [17.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            fullscreen_button,
            Style::default(),
            NodeKind::Icon {
                codepoint: CALL_FULLSCREEN_GLYPH,
                size: 13.0,
                color: ON_STAGE_INK,
            },
        );
        scene.set_tooltip(fullscreen_button, Some("Full screen (F11)"));
        let ctrl_fs = Arc::clone(self);
        if let Some(n) = scene.nodes.get_mut(fullscreen_button) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_pointer_down = Some(Arc::new(|_id, ev| {
                ev.handled = true;
            }));
            n.handlers.on_pointer_up = Some(Arc::new(move |_id, ev| {
                if ev.button == Some(PointerButton::Left) {
                    ev.handled = true;
                    ctrl_fs.toggle_fullscreen();
                }
            }));
        }

        // Bottom controls bar
        let controls = scene.add_node(
            stage,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: auto(),
                    right: length(0.0),
                    bottom: length(22.0),
                },
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(18.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let mic_button = scene.add_node(
            controls,
            Style {
                size: Size {
                    width: length(54.0),
                    height: length(54.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(if snap.my_mic { BUTTON_FILL } else { OFF_FILL })),
                border: None,
                radii: [27.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            mic_button,
            Style::default(),
            NodeKind::Icon {
                codepoint: if snap.my_mic {
                    CALL_MIC_GLYPH
                } else {
                    CALL_MIC_OFF_GLYPH
                },
                size: 20.0,
                color: if snap.my_mic { ON_STAGE_INK } else { OFF_INK },
            },
        );
        scene.set_tooltip(
            mic_button,
            Some(if snap.my_mic { "Mute (M)" } else { "Unmute (M)" }),
        );
        let ctrl_mic = Arc::clone(self);
        if let Some(n) = scene.nodes.get_mut(mic_button) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_pointer_down = Some(Arc::new(|_id, ev| {
                ev.handled = true;
            }));
            n.handlers.on_pointer_up = Some(Arc::new(move |_id, ev| {
                if ev.button == Some(PointerButton::Left) {
                    ev.handled = true;
                    ctrl_mic.toggle_microphone();
                }
            }));
        }

        let cam_button = scene.add_node(
            controls,
            Style {
                size: Size {
                    width: length(54.0),
                    height: length(54.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                position: Position::Relative,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(if snap.my_camera { BUTTON_FILL } else { OFF_FILL })),
                border: None,
                radii: [27.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            cam_button,
            Style::default(),
            NodeKind::Icon {
                codepoint: CALL_VIDEO_GLYPH,
                size: 20.0,
                color: if snap.my_camera { ON_STAGE_INK } else { OFF_INK },
            },
        );
        if !snap.my_camera {
            let slash = scene.add_node(
                cam_button,
                Style {
                    position: Position::Absolute,
                    size: Size {
                        width: length(2.5),
                        height: length(26.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(OFF_INK)),
                    border: None,
                    radii: [1.0; 4],
                    shadow: None,
                },
            );
            scene.set_transform(
                slash,
                NodeTransform {
                    rotation_deg: -45.0,
                    ..NodeTransform::default()
                },
            );
        }
        scene.set_tooltip(
            cam_button,
            Some(if snap.my_camera { "Turn camera off (V)" } else { "Turn camera on (V)" }),
        );
        let ctrl_cam = Arc::clone(self);
        if let Some(n) = scene.nodes.get_mut(cam_button) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_pointer_down = Some(Arc::new(|_id, ev| {
                ev.handled = true;
            }));
            n.handlers.on_pointer_up = Some(Arc::new(move |_id, ev| {
                if ev.button == Some(PointerButton::Left) {
                    ev.handled = true;
                    ctrl_cam.toggle_camera();
                }
            }));
        }

        let hangup_button = scene.add_node(
            controls,
            Style {
                size: Size {
                    width: length(54.0),
                    height: length(54.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(CALL_RED)),
                border: None,
                radii: [27.0; 4],
                shadow: None,
            },
        );
        let hang_glyph = scene.add_node(
            hangup_button,
            Style::default(),
            NodeKind::Icon {
                codepoint: CALL_PHONE_GLYPH,
                size: 22.0,
                color: ON_STAGE_INK,
            },
        );
        scene.set_transform(
            hang_glyph,
            NodeTransform {
                rotation_deg: 135.0,
                ..NodeTransform::default()
            },
        );
        scene.set_tooltip(hangup_button, Some("Hang up"));
        let ctrl_hang = Arc::clone(self);
        if let Some(n) = scene.nodes.get_mut(hangup_button) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_pointer_down = Some(Arc::new(|_id, ev| {
                ev.handled = true;
            }));
            n.handlers.on_pointer_up = Some(Arc::new(move |_id, ev| {
                if ev.button == Some(PointerButton::Left) {
                    ev.handled = true;
                    ctrl_hang.hang_up();
                }
            }));
        }
        scene.mark_dirty(stage, DirtyFlags::LAYOUT | DirtyFlags::PAINT);

        CallWindowSceneRefs {
            remote_node,
            self_node,
            placeholder_node,
            status_node,
            their_mic_node,
            notice_node,
            mic_button,
            cam_button,
            hangup_button,
            fullscreen_button,
            remote_tex,
            self_tex,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::ExtendedColorType;
    use std::sync::atomic::{AtomicUsize, Ordering as AOrdering};

    fn make_test_jpeg(w: u32, h: u32) -> Vec<u8> {
        let rgb = vec![120u8; (w as usize) * (h as usize) * 3];
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 75)
            .encode(&rgb, w, h, ExtendedColorType::Rgb8)
            .unwrap();
        out
    }

    #[test]
    fn format_elapsed_matches_clock_rules() {
        assert_eq!(format_elapsed(Duration::from_secs(0)), "0:00");
        assert_eq!(format_elapsed(Duration::from_secs(65)), "1:05");
        assert_eq!(format_elapsed(Duration::from_secs(3723)), "1:02:03");
    }

    #[test]
    fn decode_bounded_call_jpeg_decodes_valid_and_rejects_invalid() {
        let jpeg = make_test_jpeg(16, 12);
        let frame = decode_bounded_call_jpeg(&jpeg).unwrap();
        assert_eq!((frame.width, frame.height), (16, 12));
        assert_eq!(frame.rgba_premul.len(), 16 * 12 * 4);
        assert!(decode_bounded_call_jpeg(&[]).is_err());
        assert!(decode_bounded_call_jpeg(b"not a jpeg").is_err());
    }

    #[test]
    fn camera_frame_to_rgba_mirrored_flips_horizontal_and_swizzles_bgra() {
        // 2x1 frame: left pixel = Blue (B=255,G=0,R=0,A=0), right pixel = Red (B=0,G=0,R=255,A=0)
        let frame = CameraFrame {
            width: 2,
            height: 1,
            bgra: vec![255, 0, 0, 0, 0, 0, 255, 0],
        };
        let out = camera_frame_to_rgba_mirrored(&frame).unwrap();
        // Mirrored: left output pixel should be Red (255, 0, 0, 255), right output should be Blue (0, 0, 255, 255)
        assert_eq!(out.rgba_premul, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn call_window_lifecycle_shortcuts_and_scene_build() {
        let mic_hits = Arc::new(AtomicUsize::new(0));
        let cam_hits = Arc::new(AtomicUsize::new(0));
        let hang_hits = Arc::new(AtomicUsize::new(0));
        let ctrl = CallWindowController::new(
            "Ada".to_string(),
            Some("#FF2D55".to_string()),
            {
                let c = Arc::clone(&mic_hits);
                Arc::new(move || {
                    c.fetch_add(1, AOrdering::Relaxed);
                })
            },
            {
                let c = Arc::clone(&cam_hits);
                Arc::new(move || {
                    c.fetch_add(1, AOrdering::Relaxed);
                })
            },
            {
                let c = Arc::clone(&hang_hits);
                Arc::new(move || {
                    c.fetch_add(1, AOrdering::Relaxed);
                })
            },
        );

        assert_eq!(ctrl.snapshot().placeholder_note, "Connecting…");
        assert!(ctrl.snapshot().placeholder_visible);

        ctrl.connected();
        assert_eq!(ctrl.snapshot().placeholder_note, "Waiting for their camera…");

        ctrl.show_theirs(false, false);
        let snap = ctrl.snapshot();
        assert_eq!(snap.placeholder_note, "Camera off");
        assert!(!snap.their_mic);

        ctrl.show_theirs(true, true);
        let jpeg = make_test_jpeg(32, 24);
        ctrl.show_their_picture(&jpeg, None, None);
        let snap = ctrl.snapshot();
        assert!(!snap.placeholder_visible);
        assert_eq!(snap.remote_opacity, 1.0);

        ctrl.reconnecting(2, 3);
        let snap = ctrl.snapshot();
        assert_eq!(snap.status_text, "Reconnecting (2/3)…");
        assert!((snap.remote_opacity - 0.4).abs() < 1e-4);

        ctrl.show_my_picture(&CameraFrame {
            width: 8,
            height: 6,
            bgra: vec![0xAA; 8 * 6 * 4],
        });
        assert!(ctrl.latest_self_frame().is_some());

        assert!(ctrl.handle_key("F11"));
        assert!(ctrl.snapshot().fullscreen);
        assert!(ctrl.handle_key("Escape"));
        assert!(!ctrl.snapshot().fullscreen);
        assert!(ctrl.handle_key("M"));
        assert!(ctrl.handle_key("V"));
        assert_eq!(mic_hits.load(AOrdering::Relaxed), 1);
        assert_eq!(cam_hits.load(AOrdering::Relaxed), 1);

        let mut scene = Scene::new();
        let mut textures = TextureStore::new();
        let refs = ctrl.render_scene(&mut scene, Some(&mut textures), 960.0, 620.0, "Inter");
        assert!(refs.remote_tex.is_some());
        assert!(refs.self_tex.is_some());

        ctrl.ended("Ada hung up");
        ctrl.force_close_timer_elapsed_for_test();
        let snap = ctrl.snapshot();
        assert!(snap.ended);
        assert!(snap.close_requested);
        assert_eq!(snap.placeholder_note, "Ada hung up");
        assert_eq!(snap.remote_opacity, 0.0);

        ctrl.mark_closed_by_user();
        assert!(ctrl.window_closed().is_cancelled());
        assert_eq!(hang_hits.load(AOrdering::Relaxed), 1);
    }
}

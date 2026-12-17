//! `GifPlayer` surface adapter wired directly to `holm_gif::{GifCache, GifAnimation,
//! GifFrame, GifPlaybackState, PixelFormat}`, enforcing the 25 fps (`>= 40 ms`) delay
//! floor, strict gating (`attached && visible && window_active && (!hover_only || hovered)`),
//! lazy premultiplied RGBA8 texture upload, `fit_height` clamping, `PlayBrush` stop handle,
//! and `release_decoded()` on Hub close.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub use holm_gif::{GifAnimation, GifCache, GifFrame, GifPlaybackState, PixelFormat};
use taffy::AvailableSpace;

use crate::display_list::{
    Brush, Color32, DisplayCommand, DisplayList, PositionedGlyph, Rect, TextureFilter, TextureId,
};
use crate::renderer::TextureStore;
use crate::scene::CustomControl;
use crate::text::{TextAlign, TextEngine, TextStyle};

/// 25 fps cap (`Gifs.cs:447`, `GifPlaybackState::MIN_FRAME_DELAY_MS`).
pub const MIN_FRAME_DELAY_MS: u32 = GifPlaybackState::MIN_FRAME_DELAY_MS;

static NEXT_GIF_TEXTURE_ID: AtomicU64 = AtomicU64::new(0x5000_0000_0000_0001);

#[inline]
pub fn effective_frame_delay_ms(delay_ms: u32) -> u32 {
    delay_ms.max(MIN_FRAME_DELAY_MS)
}

/// Computes `fit_height` clamped to `[width / 3, width * 1.4]` (`Gifs.cs:554`).
#[inline]
pub fn fit_gif_height(width: f32, gif_width: u32, gif_height: u32) -> f32 {
    if !width.is_finite() || width <= 0.0 {
        return 0.0;
    }
    let gw = gif_width.max(1) as f64;
    let gh = gif_height as f64;
    let w = width as f64;
    (w * gh / gw).clamp(w / 3.0, w * 1.4) as f32
}

fn frame_to_rgba_premul(frame: &GifFrame, format: PixelFormat) -> Vec<u8> {
    match format {
        PixelFormat::Rgba8Premul => frame.pixels.clone(),
        PixelFormat::Bgra8Premul => {
            let mut out = Vec::with_capacity(frame.pixels.len());
            for px in frame.pixels.as_chunks::<4>().0 {
                out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            out
        }
    }
}

#[derive(Clone, Debug)]
pub struct GifPlayerInner {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub animate: bool,
    pub fit_height: bool,
    pub hover_only: bool,
    pub attached: bool,
    pub visible: bool,
    pub window_active: bool,
    pub hovered: bool,
    pub placeholder: String,
    pub placeholder_font_size: f32,
    pub placeholder_color: Color32,
    pub card_bg: Color32,
    pub unavailable: bool,
    pub playback: Option<GifPlaybackState>,
    pub uploaded_frames: Vec<Option<TextureId>>,
    pub stale_textures: Vec<TextureId>,
    pub timer_active: bool,
}

impl GifPlayerInner {
    pub fn should_tick(&self) -> bool {
        self.playback
            .as_ref()
            .is_some_and(GifPlaybackState::should_tick)
    }

    pub fn update_gating(&mut self, now_ms: u64) {
        let Some(ref mut pb) = self.playback else {
            self.timer_active = false;
            return;
        };
        pb.set_attached(self.attached);
        pb.set_visible(self.visible);
        pb.set_window_active(self.window_active);
        pb.set_hovered(self.hovered);
        pb.set_animate_enabled(self.animate);

        let want = pb.should_tick();
        if want == self.timer_active {
            return;
        }
        self.timer_active = want;
        if want {
            // Establish fresh baseline at `now_ms` without skipping a frame after pauses.
            let _ = pb.advance_if_due(now_ms);
        }
    }

    pub fn flush_stale_textures(&mut self, textures: &mut TextureStore) {
        for id in self.stale_textures.drain(..) {
            textures.remove(id);
        }
    }

    pub fn ensure_current_uploaded(&mut self, textures: &mut TextureStore) -> Option<TextureId> {
        self.flush_stale_textures(textures);
        let pb = self.playback.as_ref()?;
        let anim = pb.animation();
        if anim.frames.is_empty() {
            return None;
        }
        let idx = pb.frame_index().min(anim.frames.len() - 1);
        if self.uploaded_frames.len() != anim.frames.len() {
            self.uploaded_frames.resize(anim.frames.len(), None);
        }
        if let Some(id) = self.uploaded_frames[idx]
            && textures.get(id).is_some()
        {
            return Some(id);
        }
        // Only the shown frame stays uploaded: the decoded animation already holds every frame,
        // and a second copy of all of them doubled each GIF's memory.
        for slot in &mut self.uploaded_frames {
            if let Some(old) = slot.take() {
                textures.remove(old);
            }
        }
        let frame = &anim.frames[idx];
        let id = TextureId(NEXT_GIF_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
        let pixels = frame_to_rgba_premul(frame, anim.format);
        textures.insert_rgba_premul(id, frame.width, frame.height, pixels);
        self.uploaded_frames[idx] = Some(id);
        Some(id)
    }

    pub fn release_uploaded(&mut self, textures: &mut TextureStore) {
        self.flush_stale_textures(textures);
        for slot in &mut self.uploaded_frames {
            if let Some(id) = slot.take() {
                textures.remove(id);
            }
        }
        self.uploaded_frames.clear();
        self.timer_active = false;
    }
}

/// Retained `GifPlayer` surface adapter (`Gifs.cs:445-583`).
#[derive(Clone)]
pub struct GifPlayer {
    inner: Arc<Mutex<GifPlayerInner>>,
}

impl GifPlayer {
    pub fn new(
        width: f32,
        height: f32,
        radius: f32,
        card_bg: Color32,
        placeholder_color: Color32,
    ) -> Self {
        let placeholder_font_size = (height / 5.0).clamp(9.0, 13.0);
        Self {
            inner: Arc::new(Mutex::new(GifPlayerInner {
                width,
                height,
                radius,
                animate: true,
                fit_height: false,
                hover_only: false,
                attached: false,
                visible: true,
                window_active: true,
                hovered: false,
                placeholder: "GIF".to_string(),
                placeholder_font_size,
                placeholder_color,
                card_bg,
                unavailable: false,
                playback: None,
                uploaded_frames: Vec::new(),
                stale_textures: Vec::new(),
                timer_active: false,
            })),
        }
    }

    pub fn with_options(self, animate: bool, fit_height: bool, hover_only: bool) -> Self {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.animate = animate;
            g.fit_height = fit_height;
            g.hover_only = hover_only;
        }
        self
    }

    pub fn set_animation(&self, anim: Option<Arc<GifAnimation>>, now_ms: u64) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let g = &mut *guard;
        for id in g.uploaded_frames.drain(..).flatten() {
            g.stale_textures.push(id);
        }
        match anim {
            Some(a) if !a.frames.is_empty() => {
                if g.fit_height {
                    g.height = fit_gif_height(g.width, a.width, a.height);
                }
                g.unavailable = false;
                g.placeholder.clear();
                g.playback = Some(GifPlaybackState::new(a, g.animate, g.hover_only));
                g.timer_active = false;
                g.update_gating(now_ms);
            }
            _ => {
                g.playback = None;
                g.unavailable = true;
                g.placeholder = "GIF unavailable".to_string();
                g.placeholder_font_size = 11.0;
                g.timer_active = false;
            }
        }
    }

    pub fn flush_stale_textures(&self, textures: &mut TextureStore) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .flush_stale_textures(textures);
    }

    pub fn set_animation_with_store(
        &self,
        anim: Option<Arc<GifAnimation>>,
        now_ms: u64,
        textures: &mut TextureStore,
    ) {
        self.set_animation(anim, now_ms);
        self.flush_stale_textures(textures);
    }

    pub fn set_attached(&self, attached: bool, now_ms: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.attached = attached;
        g.update_gating(now_ms);
    }

    pub fn set_visible(&self, visible: bool, now_ms: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.visible = visible;
        g.update_gating(now_ms);
    }

    pub fn set_window_active(&self, active: bool, now_ms: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.window_active = active;
        g.update_gating(now_ms);
    }

    pub fn set_hovered(&self, hovered: bool, now_ms: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.hovered = hovered;
        g.update_gating(now_ms);
    }

    pub fn set_animate(&self, animate: bool, now_ms: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.animate = animate;
        g.update_gating(now_ms);
    }

    pub fn is_timer_active(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .timer_active
    }

    pub fn current_frame_index(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playback
            .as_ref()
            .map_or(0, GifPlaybackState::frame_index)
    }

    pub fn current_delay_ms(&self) -> Option<u32> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playback
            .as_ref()
            .map(GifPlaybackState::current_delay_ms)
    }

    pub fn snapshot_size(&self) -> (f32, f32) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (g.width, g.height)
    }

    pub fn snapshot_placeholder(&self) -> (String, f32, bool) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (g.placeholder.clone(), g.placeholder_font_size, g.unavailable)
    }

    pub fn uploaded_frame_count(&self) -> usize {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.uploaded_frames.iter().filter(|x| x.is_some()).count()
    }

    /// Uploads the currently selected frame lazily into `TextureStore` if needed.
    pub fn upload_current_frame(&self, textures: &mut TextureStore) -> Option<TextureId> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ensure_current_uploaded(textures)
    }

    /// Advances playback via `holm_gif::GifPlaybackState::advance_if_due(now_ms)` when gated on,
    /// lazily uploading the newly shown frame into `textures`. Returns `true` if the visible frame changed.
    pub fn tick(&self, now_ms: u64, textures: &mut TextureStore) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.update_gating(now_ms);
        if !g.timer_active {
            return false;
        }
        let advanced = match g.playback.as_mut() {
            Some(pb) => pb.advance_if_due(now_ms).is_some(),
            None => {
                g.timer_active = false;
                return false;
            }
        };
        if !advanced {
            return false;
        }
        let _ = g.ensure_current_uploaded(textures);
        true
    }

    /// Loads from a `holm_gif::GifCache` asynchronously (`Gifs.cs:560-582`).
    pub async fn load_from_cache(
        &self,
        cache: &GifCache,
        url: &str,
        max_side: u32,
        max_frames: usize,
        now_ms: u64,
    ) {
        let req_frames = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.animate { max_frames } else { 1 }
        };
        let loaded = cache.load(url, max_side, req_frames).await;
        self.set_animation(loaded, now_ms);
    }

    /// Releases decoded GPU/CPU frame textures held by this player.
    pub fn release_textures(&self, textures: &mut TextureStore) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.release_uploaded(textures);
        g.playback = None;
    }

    /// Hook called when `HubWindow` / `SettingsWindow` closes (`NotchWindow.Settings.cs:151`):
    /// clears `holm_gif::GifCache` decoded entries AND drops all uploaded textures from `GifPlayer`s.
    pub fn release_decoded(
        cache: &GifCache,
        players: &[&GifPlayer],
        textures: &mut TextureStore,
    ) {
        cache.release_decoded();
        for p in players {
            p.release_textures(textures);
        }
    }
}

impl CustomControl for GifPlayer {
    fn measure(
        &self,
        _known: taffy::Size<Option<f32>>,
        _available: AvailableSpaceSize,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        taffy::Size {
            width: g.width,
            height: g.height,
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let radii = [g.radius; 4];
        list.push(DisplayCommand::FillRoundedRect {
            rect: bounds,
            radii,
            brush: Brush::Solid(g.card_bg),
            shadow: None,
        });

        let mut drew_frame = false;
        if let Some(ref pb) = g.playback {
            let anim = pb.animation();
            if !anim.frames.is_empty() {
                let idx = pb.frame_index().min(anim.frames.len() - 1);
                if let Some(tex) = g.uploaded_frames.get(idx).copied().flatten() {
                    let frame = &anim.frames[idx];
                    let uv = uniform_to_fill_uv(
                        bounds.width,
                        bounds.height,
                        frame.width as f32,
                        frame.height as f32,
                    );
                    list.push(DisplayCommand::DrawTexturedQuad {
                        dst: bounds,
                        uv,
                        texture: tex,
                        tint: Color32::WHITE,
                        filter: TextureFilter::Linear,
                        radii,
                    });
                    drew_frame = true;
                }
            }
        }

        if !drew_frame && !g.placeholder.is_empty() {
            let style = TextStyle {
                font_family: "sans".to_string(),
                font_size: g.placeholder_font_size,
                weight: 700,
                color: g.placeholder_color,
                align: TextAlign::Center,
                ..TextStyle::default()
            };
            let laid = text.layout_text(&g.placeholder, &style, Some(bounds.width));
            let ox = bounds.x + ((bounds.width - laid.width) * 0.5).max(0.0);
            let oy = bounds.y + ((bounds.height - laid.height) * 0.5).max(0.0);
            for batch in &laid.runs {
                let glyphs = batch
                    .glyphs
                    .iter()
                    .map(|gl| PositionedGlyph {
                        glyph_key: gl.glyph_key,
                        x: ox + gl.x,
                        y: oy + gl.y,
                    })
                    .collect();
                list.push(DisplayCommand::DrawGlyphRun {
                    color: batch.color,
                    glyphs,
                });
            }
        }
    }

    fn needs_frames(&self) -> bool {
        self.is_timer_active()
    }
}

type AvailableSpaceSize = taffy::Size<AvailableSpace>;

fn uniform_to_fill_uv(dst_w: f32, dst_h: f32, src_w: f32, src_h: f32) -> Rect {
    if dst_w <= 0.0 || dst_h <= 0.0 || src_w <= 0.0 || src_h <= 0.0 {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }
    let dst_ar = dst_w / dst_h;
    let src_ar = src_w / src_h;
    if src_ar > dst_ar {
        let u_w = (dst_ar / src_ar).clamp(0.0, 1.0);
        Rect::new((1.0 - u_w) * 0.5, 0.0, u_w, 1.0)
    } else {
        let u_h = (src_ar / dst_ar).clamp(0.0, 1.0);
        Rect::new(0.0, (1.0 - u_h) * 0.5, 1.0, u_h)
    }
}

/// Cancellation/stop handle returned by `PlayBrush::start` (`Gifs.cs:514-531`).
#[derive(Clone)]
pub struct GifStopHandle {
    stopped: Arc<AtomicBool>,
}

impl GifStopHandle {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// Notification-thumbnail GIF brush player (`GifPlayer.PlayBrush`).
pub struct PlayBrush {
    playback: GifPlaybackState,
    stopped: Arc<AtomicBool>,
    uploaded_frames: Vec<Option<TextureId>>,
}

impl PlayBrush {
    pub fn start(animation: Arc<GifAnimation>, now_ms: u64) -> (Self, GifStopHandle) {
        let len = animation.frames.len();
        let mut playback = GifPlaybackState::new(animation, true, false);
        let valid = playback.should_tick();
        if valid {
            let _ = playback.advance_if_due(now_ms);
        }
        let stopped = Arc::new(AtomicBool::new(!valid));
        let handle = GifStopHandle {
            stopped: Arc::clone(&stopped),
        };
        (
            Self {
                playback,
                stopped,
                uploaded_frames: vec![None; len],
            },
            handle,
        )
    }

    pub fn is_running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }

    pub fn current_index(&self) -> usize {
        self.playback.frame_index()
    }

    pub fn tick(&mut self, now_ms: u64, textures: &mut TextureStore) -> Option<TextureId> {
        if self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let _ = self.playback.advance_if_due(now_ms);
        let idx = self.playback.frame_index();
        let anim = self.playback.animation();
        if anim.frames.is_empty() {
            return None;
        }
        if let Some(id) = self.uploaded_frames[idx]
            && textures.get(id).is_some()
        {
            return Some(id);
        }
        let f = &anim.frames[idx];
        let id = TextureId(NEXT_GIF_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
        let pixels = frame_to_rgba_premul(f, anim.format);
        textures.insert_rgba_premul(id, f.width, f.height, pixels);
        self.uploaded_frames[idx] = Some(id);
        Some(id)
    }
}

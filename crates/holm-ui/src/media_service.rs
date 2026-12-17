//! Event-driven `MediaService` over `Arc<dyn holm_platform::MediaPlatform>` and
//! `Arc<dyn holm_platform::UiDispatcher>`, matching `Holm.App/MediaService.cs`:
//! 120 ms debounce coalescing, 500 ms `same_timeline` fast-path, `spawn_blocking`
//! cover decode with `CoverMath` 24x24 backdrop + accent, stale-track discard,
//! and `same_as` snapshot deduplication.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::cover_math::CoverMath;
use image::ImageReader;
use image::imageops::FilterType;

use crate::adapters::{MediaPlatform, Subscription, UiDispatcher};
use crate::display_list::{Color32, TextureId};
use crate::renderer::TextureStore;

pub const MAX_ART_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ART_SIDE: u32 = 8192;
pub const MAX_ART_PIXELS: u64 = 32_000_000;
pub const TARGET_ART_WIDTH: u32 = 160;
pub const TARGET_ART_MAX_SIDE: u32 = 320;
pub const DEBOUNCE_MS: u64 = 120;
pub const TIMELINE_TOLERANCE_MS: i64 = 500;
/// Delayed cover fetch retries when players send metadata before album art (`MediaService.cs`).
pub const COVER_RETRY_DELAYS_MS: &[u64] = &[350, 900, 1800, 3500];

static NEXT_MEDIA_TEXTURE_ID: AtomicU64 = AtomicU64::new(0x4000_0000_0000_0001);

/// Decoded premultiplied RGBA8888 bitmap ready for `TextureStore` upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaBitmap {
    pub texture_id: TextureId,
    pub width: u32,
    pub height: u32,
    pub rgba_premul: Vec<u8>,
}

impl MediaBitmap {
    pub fn upload_to(&self, store: &mut TextureStore) {
        store.insert_rgba_premul(
            self.texture_id,
            self.width,
            self.height,
            self.rgba_premul.clone(),
        );
    }
}

/// Snapshot of what the notch displays for the active media player (`MediaInfo`).
#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub app_id: String,
    pub is_playing: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<i32>,
    pub can_shuffle: bool,
    pub can_repeat: bool,
    pub can_seek: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub rate: f64,
    pub position: jiff::SignedDuration,
    pub duration: jiff::SignedDuration,
    pub position_stamp: Option<jiff::Timestamp>,
    pub art: Option<Arc<MediaBitmap>>,
    pub accent: Color32,
    pub backdrop: Option<Arc<MediaBitmap>>,
    pub backdrop_shade: f64,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            app: String::new(),
            app_id: String::new(),
            is_playing: false,
            shuffle: None,
            repeat: None,
            can_shuffle: false,
            can_repeat: false,
            can_seek: false,
            can_previous: false,
            can_next: false,
            can_play_pause: false,
            rate: 1.0,
            position: jiff::SignedDuration::ZERO,
            duration: jiff::SignedDuration::ZERO,
            position_stamp: None,
            art: None,
            accent: Color32::WHITE,
            backdrop: None,
            backdrop_shade: 0.5,
        }
    }
}

impl MediaInfo {
    /// Extrapolated playback position at `now` (`MediaInfo.CurrentPosition`).
    pub fn current_position_at(&self, now: jiff::Timestamp) -> jiff::SignedDuration {
        let mut pos = self.position;
        if self.is_playing
            && self.rate.is_finite()
            && self.rate >= 0.0
            && let Some(stamp) = self.position_stamp
        {
            let elapsed_ns = now.duration_since(stamp).as_nanos() as f64;
            let scaled_ns = (elapsed_ns * self.rate).round() as i128;
            let clamped = scaled_ns.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            pos += jiff::SignedDuration::from_nanos(clamped);
        }
        if pos < jiff::SignedDuration::ZERO {
            pos = jiff::SignedDuration::ZERO;
        }
        if self.duration > jiff::SignedDuration::ZERO && pos > self.duration {
            pos = self.duration;
        }
        pos
    }

    pub fn current_position(&self) -> jiff::SignedDuration {
        self.current_position_at(jiff::Timestamp::now())
    }

    /// Same duration and extrapolated position within `< 500 ms`.
    pub fn same_timeline_at(&self, other: &Self, now: jiff::Timestamp) -> bool {
        self.duration == other.duration
            && (self.current_position_at(now) - other.current_position_at(now)).abs()
                < jiff::SignedDuration::from_millis(TIMELINE_TOLERANCE_MS)
    }

    pub fn same_timeline(&self, other: &Self) -> bool {
        self.same_timeline_at(other, jiff::Timestamp::now())
    }

    /// Exact UI equivalence check (`MediaInfo.SameAs`), ignoring redundant timeline reports.
    pub fn same_as_at(&self, other: &Self, now: jiff::Timestamp) -> bool {
        let same_arc = |a: &Option<Arc<MediaBitmap>>, b: &Option<Arc<MediaBitmap>>| match (a, b) {
            (None, None) => true,
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        };
        self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.app == other.app
            && self.app_id == other.app_id
            && self.is_playing == other.is_playing
            && self.shuffle == other.shuffle
            && self.repeat == other.repeat
            && self.rate == other.rate
            && self.can_shuffle == other.can_shuffle
            && self.can_repeat == other.can_repeat
            && self.can_seek == other.can_seek
            && self.can_previous == other.can_previous
            && self.can_next == other.can_next
            && self.can_play_pause == other.can_play_pause
            && same_arc(&self.art, &other.art)
            && same_arc(&self.backdrop, &other.backdrop)
            && self.accent == other.accent
            && (self.backdrop_shade - other.backdrop_shade).abs() < 1e-12
            && self.same_timeline_at(other, now)
    }

    pub fn same_as(&self, other: &Self) -> bool {
        self.same_as_at(other, jiff::Timestamp::now())
    }
}

#[derive(Clone, Debug)]
pub struct DecodedCover {
    pub art: Arc<MediaBitmap>,
    pub accent: Color32,
    pub backdrop: Arc<MediaBitmap>,
    pub shade: f64,
}

type ChangedCallback = Arc<dyn Fn(Option<Arc<MediaInfo>>, bool) + Send + Sync>;

#[derive(Default)]
struct LoopFlags {
    refreshing: bool,
    refresh_again: bool,
}

struct MediaStateCache {
    published: bool,
    shown: Option<Arc<MediaInfo>>,
    track_key: String,
    art: Option<Arc<MediaBitmap>>,
    backdrop: Option<Arc<MediaBitmap>>,
    accent: Color32,
    shade: f64,
    cover_retries: usize,
    cover_retry_scheduled: bool,
    cover_retry_gen: u64,
    listeners: Vec<ChangedCallback>,
}

impl Default for MediaStateCache {
    fn default() -> Self {
        Self {
            published: false,
            shown: None,
            track_key: String::new(),
            art: None,
            backdrop: None,
            accent: Color32::WHITE,
            shade: 0.5,
            cover_retries: 0,
            cover_retry_scheduled: false,
            cover_retry_gen: 0,
            listeners: Vec::new(),
        }
    }
}

struct Inner {
    platform: Arc<dyn MediaPlatform>,
    dispatcher: Arc<dyn UiDispatcher>,
    texture_store: Option<Arc<Mutex<TextureStore>>>,
    full_refresh: AtomicBool,
    debounce_gen: AtomicU64,
    loop_flags: Mutex<LoopFlags>,
    refresh_done: tokio::sync::watch::Sender<u64>,
    cache: Mutex<MediaStateCache>,
    runtime: Option<tokio::runtime::Handle>,
}

/// Follows the OS media sessions through `MediaPlatform` with coalesced 120 ms debouncing,
/// 500 ms timeline fast-path, `spawn_blocking` cover decode, stale-cover discard, and dedupe.
#[derive(Clone)]
pub struct MediaService {
    inner: Arc<Inner>,
    _subscription: Arc<Subscription>,
}

impl MediaService {
    pub fn new(platform: Arc<dyn MediaPlatform>, dispatcher: Arc<dyn UiDispatcher>) -> Self {
        Self::create(platform, dispatcher, None)
    }

    pub fn with_texture_store(
        platform: Arc<dyn MediaPlatform>,
        dispatcher: Arc<dyn UiDispatcher>,
        texture_store: Arc<Mutex<TextureStore>>,
    ) -> Self {
        Self::create(platform, dispatcher, Some(texture_store))
    }

    fn create(
        platform: Arc<dyn MediaPlatform>,
        dispatcher: Arc<dyn UiDispatcher>,
        texture_store: Option<Arc<Mutex<TextureStore>>>,
    ) -> Self {
        let (refresh_done, _) = tokio::sync::watch::channel(0u64);
        let inner = Arc::new(Inner {
            platform: Arc::clone(&platform),
            dispatcher,
            texture_store,
            full_refresh: AtomicBool::new(true),
            debounce_gen: AtomicU64::new(0),
            loop_flags: Mutex::new(LoopFlags::default()),
            refresh_done,
            cache: Mutex::new(MediaStateCache::default()),
            runtime: tokio::runtime::Handle::try_current().ok(),
        });

        let weak = Arc::downgrade(&inner);
        let sub = platform.subscribe_changed(Arc::new(move |full| {
            if let Some(strong) = weak.upgrade() {
                Self::poke_inner(&strong, full);
            }
        }));

        Self {
            inner,
            _subscription: Arc::new(sub),
        }
    }

    pub fn on_changed(&self, cb: ChangedCallback) {
        let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
        guard.listeners.push(cb);
    }

    pub async fn start(&self) {
        self.inner.platform.start_async().await;
    }

    pub fn shown(&self) -> Option<Arc<MediaInfo>> {
        self.inner
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shown
            .clone()
    }

    pub fn poke(&self, full: bool) {
        Self::poke_inner(&self.inner, full);
    }

    fn poke_inner(inner: &Arc<Inner>, full: bool) {
        if full {
            inner.full_refresh.store(true, Ordering::Release);
        }
        let generation = inner.debounce_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let handle = inner
            .runtime
            .clone()
            .or_else(|| tokio::runtime::Handle::try_current().ok());
        if let Some(rt) = handle {
            let weak = Arc::downgrade(inner);
            rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
                if let Some(strong) = weak.upgrade()
                    && strong.debounce_gen.load(Ordering::Acquire) == generation
                {
                    Self::refresh_inner(&strong, false).await;
                }
            });
        }
    }

    /// Runs a coalesced refresh immediately (awaitable for deterministic tests).
    ///
    /// Preserves the `full_refresh` flag (`poke(false)` exercises the `same_timeline` fast-path;
    /// callers expecting a forced full read should call `poke(true)` before `refresh_now()`).
    /// Concurrent `refresh_now().await` calls coalesce via `refresh_again` and await completion
    /// of the active refresh loop.
    pub async fn refresh_now(&self) {
        Self::refresh_inner(&self.inner, true).await;
    }

    async fn refresh_inner(inner: &Arc<Inner>, wait_if_busy: bool) {
        let maybe_rx = {
            let mut flags = inner.loop_flags.lock().unwrap_or_else(|e| e.into_inner());
            if flags.refreshing {
                flags.refresh_again = true;
                if wait_if_busy {
                    Some(inner.refresh_done.subscribe())
                } else {
                    None
                }
            } else {
                flags.refreshing = true;
                flags.refresh_again = false;
                None
            }
        };
        if let Some(mut rx) = maybe_rx {
            let _ = rx.changed().await;
            return;
        }

        struct RefreshGuard<'a> {
            inner: &'a Inner,
            completed: bool,
        }
        impl Drop for RefreshGuard<'_> {
            fn drop(&mut self) {
                if !self.completed {
                    self.inner.full_refresh.store(true, Ordering::Release);
                    let mut flags = self
                        .inner
                        .loop_flags
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    flags.refreshing = false;
                    flags.refresh_again = false;
                    self.inner
                        .refresh_done
                        .send_modify(|v| *v = v.wrapping_add(1));
                }
            }
        }

        let mut guard = RefreshGuard {
            inner,
            completed: false,
        };

        loop {
            Self::refresh_core(inner).await;
            let mut flags = inner.loop_flags.lock().unwrap_or_else(|e| e.into_inner());
            if flags.refresh_again {
                flags.refresh_again = false;
                continue;
            }
            flags.refreshing = false;
            guard.completed = true;
            inner.refresh_done.send_modify(|v| *v = v.wrapping_add(1));
            break;
        }
    }

    fn schedule_cover_retry(inner: &Arc<Inner>, delay_ms: u64, retry_gen: u64) {
        let handle = inner
            .runtime
            .clone()
            .or_else(|| tokio::runtime::Handle::try_current().ok());
        if let Some(rt) = handle {
            let weak = Arc::downgrade(inner);
            rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                let Some(strong) = weak.upgrade() else {
                    return;
                };
                let should_refresh = {
                    let mut cache = strong.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if cache.cover_retry_gen == retry_gen
                        && cache.art.is_none()
                        && !cache.track_key.is_empty()
                    {
                        cache.cover_retry_scheduled = false;
                        true
                    } else {
                        false
                    }
                };
                if should_refresh {
                    strong.full_refresh.store(true, Ordering::Release);
                    Box::pin(Self::refresh_inner(&strong, false)).await;
                }
            });
        }
    }

    async fn refresh_core(inner: &Arc<Inner>) {
        let full = inner.full_refresh.swap(false, Ordering::AcqRel);
        if !full {
            let (has_art, shown_opt) = {
                let cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                (cache.art.is_some(), cache.shown.clone())
            };
            if has_art
                && let Some(shown) = shown_opt
                && let Some(moved) = inner.platform.read_timeline()
            {
                let probe = MediaInfo {
                    is_playing: shown.is_playing,
                    rate: shown.rate,
                    duration: moved.duration,
                    position: moved.position,
                    position_stamp: Some(moved.stamp),
                    ..Default::default()
                };
                if probe.same_timeline(&shown) {
                    return;
                }
            }
        }

        let Some(state) = inner.platform.read_async().await else {
            Self::publish(inner, None, false);
            return;
        };

        let (duration, position, position_stamp) = match state.timeline {
            Some(t) => (t.duration, t.position, Some(t.stamp)),
            None => (
                jiff::SignedDuration::ZERO,
                jiff::SignedDuration::ZERO,
                None,
            ),
        };

        let key = format!("{}|{}|{}", state.app, state.title, state.artist);
        let (track_changed, need_cover) = {
            let mut cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            let changed = key != cache.track_key;
            if changed {
                cache.track_key = key.clone();
                cache.art = None;
                cache.backdrop = None;
                cache.accent = Color32::WHITE;
                cache.cover_retries = 0;
                cache.cover_retry_scheduled = false;
                cache.cover_retry_gen = cache.cover_retry_gen.wrapping_add(1);
            }
            (changed, cache.art.is_none())
        };

        if need_cover && let Some(bytes) = inner.platform.read_cover_async().await {
            let decoded = tokio::task::spawn_blocking(move || decode_cover(&bytes))
                .await
                .ok()
                .flatten();
            if let Some(cover) = decoded {
                let mut accept = false;
                {
                    let mut cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if key == cache.track_key {
                        cache.art = Some(Arc::clone(&cover.art));
                        cache.backdrop = Some(Arc::clone(&cover.backdrop));
                        cache.accent = cover.accent;
                        cache.shade = cover.shade;
                        cache.cover_retry_scheduled = false;
                        cache.cover_retry_gen = cache.cover_retry_gen.wrapping_add(1);
                        accept = true;
                    }
                }
                if accept && let Some(ref store) = inner.texture_store {
                    let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
                    cover.art.upload_to(&mut s);
                    cover.backdrop.upload_to(&mut s);
                }
            }
        }

        // Players like Spotify often send the title first and the cover shortly after; schedule a bounded retry.
        let retry_schedule = {
            let mut cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.art.is_none()
                && cache.track_key == key
                && !key.is_empty()
                && cache.cover_retries < COVER_RETRY_DELAYS_MS.len()
                && !cache.cover_retry_scheduled
            {
                let delay_ms = COVER_RETRY_DELAYS_MS[cache.cover_retries];
                cache.cover_retries += 1;
                cache.cover_retry_scheduled = true;
                Some((delay_ms, cache.cover_retry_gen))
            } else {
                None
            }
        };
        if let Some((delay_ms, retry_gen)) = retry_schedule {
            Self::schedule_cover_retry(inner, delay_ms, retry_gen);
        }

        let (art, accent, backdrop, shade) = {
            let cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            (
                cache.art.clone(),
                cache.accent,
                cache.backdrop.clone(),
                cache.shade,
            )
        };

        let info = Arc::new(MediaInfo {
            title: state.title,
            artist: state.artist,
            album: state.album,
            app: state.app,
            app_id: state.app_id,
            is_playing: state.is_playing,
            shuffle: state.shuffle,
            repeat: state.repeat,
            can_shuffle: state.can_shuffle,
            can_repeat: state.can_repeat,
            can_seek: state.can_seek,
            can_previous: state.can_previous,
            can_next: state.can_next,
            can_play_pause: state.can_play_pause,
            rate: state.rate,
            position,
            duration,
            position_stamp,
            art,
            accent,
            backdrop,
            backdrop_shade: shade,
        });

        Self::publish(inner, Some(info), track_changed);
    }

    fn publish(inner: &Arc<Inner>, info: Option<Arc<MediaInfo>>, track_changed: bool) {
        let (listeners, old_shown): (Vec<ChangedCallback>, Option<Arc<MediaInfo>>) = {
            let mut cache = inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            if info.is_none() {
                cache.track_key.clear();
                cache.art = None;
                cache.backdrop = None;
                cache.accent = Color32::WHITE;
                cache.cover_retries = 0;
                cache.cover_retry_scheduled = false;
                cache.cover_retry_gen = cache.cover_retry_gen.wrapping_add(1);
            }
            let same = cache.published
                && !track_changed
                && match (&info, &cache.shown) {
                    (None, None) => true,
                    (Some(a), Some(b)) => b.same_as(a),
                    _ => false,
                };
            if same {
                return;
            }
            cache.published = true;
            let prev = std::mem::replace(&mut cache.shown, info.clone());
            (cache.listeners.clone(), prev)
        };

        if let Some(ref store) = inner.texture_store
            && let Some(prev) = old_shown
        {
            let new_art = info.as_ref().and_then(|m| m.art.as_ref()).map(|b| b.texture_id);
            let new_bg = info
                .as_ref()
                .and_then(|m| m.backdrop.as_ref())
                .map(|b| b.texture_id);
            let mut s = store.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref a) = prev.art
                && Some(a.texture_id) != new_art
            {
                s.remove(a.texture_id);
            }
            if let Some(ref b) = prev.backdrop
                && Some(b.texture_id) != new_bg
            {
                s.remove(b.texture_id);
            }
        }

        if listeners.is_empty() {
            return;
        }
        inner.dispatcher.post(Box::new(move || {
            for cb in listeners {
                cb(info.clone(), track_changed);
            }
        }));
    }

    pub fn play_pause(&self) {
        self.inner.platform.play_pause();
    }
    pub fn play(&self) {
        self.inner.platform.play();
    }
    pub fn pause(&self) {
        self.inner.platform.pause();
    }
    pub fn next(&self) {
        self.inner.platform.next();
    }
    pub fn previous(&self) {
        self.inner.platform.previous();
    }
    pub fn seek(&self, position: jiff::SignedDuration) {
        self.inner.platform.seek(position);
    }
    pub fn set_shuffle(&self, on: bool) {
        self.inner.platform.set_shuffle(on);
    }
    pub fn set_repeat(&self, mode: i32) {
        self.inner.platform.set_repeat(mode);
    }
}

/// Decodes and downscales album cover art off the UI thread, producing:
/// - `24x24` `CoverMath::backdrop` (BGRA -> RGBA swizzled) + `CoverMath::shade_for`
/// - `16xN` `CoverMath::accent`
/// - `<= 160x320` premultiplied RGBA `art`
pub fn decode_cover(bytes: &[u8]) -> Option<DecodedCover> {
    if bytes.is_empty() || bytes.len() > MAX_ART_BYTES {
        return None;
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > MAX_ART_SIDE || h > MAX_ART_SIDE {
        return None;
    }
    if (w as u64) * (h as u64) > MAX_ART_PIXELS {
        return None;
    }

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_ART_SIDE);
    limits.max_image_height = Some(MAX_ART_SIDE);
    limits.max_alloc = Some(MAX_ART_PIXELS.saturating_mul(16));
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let dyn_img = reader.decode().ok()?;
    let rgba_img = dyn_img.into_rgba8();
    let (src_w, src_h) = rgba_img.dimensions();
    if src_w == 0
        || src_h == 0
        || src_w > MAX_ART_SIDE
        || src_h > MAX_ART_SIDE
        || (src_w as u64) * (src_h as u64) > MAX_ART_PIXELS
    {
        return None;
    }

    // 1. 24x24 BGRA -> CoverMath::backdrop -> BGRA->RGBA swizzle
    let backdrop_rgba = image::imageops::resize(
        &rgba_img,
        CoverMath::BACKDROP_SIZE as u32,
        CoverMath::BACKDROP_SIZE as u32,
        FilterType::Triangle,
    );
    let mut backdrop_bgra = rgba_to_bgra(backdrop_rgba.as_raw());
    let luminance = CoverMath::backdrop(&mut backdrop_bgra);
    let shade = CoverMath::shade_for(luminance);
    // CoverMath::backdrop writes opaque alpha=255 into BGRA; swizzle B<->R back to RGBA.
    let backdrop_premul_rgba = bgra_to_rgba(&backdrop_bgra);
    let backdrop_id = TextureId(NEXT_MEDIA_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
    let backdrop = Arc::new(MediaBitmap {
        texture_id: backdrop_id,
        width: CoverMath::BACKDROP_SIZE as u32,
        height: CoverMath::BACKDROP_SIZE as u32,
        rgba_premul: backdrop_premul_rgba,
    });

    // 2. 16 x clamp(round(16*H/W), 1, 64) BGRA -> CoverMath::accent
    let small_h = ((16.0 * (src_h as f64) / (src_w as f64)).round() as u32).clamp(1, 64);
    let accent_rgba = image::imageops::resize(&rgba_img, 16, small_h, FilterType::Triangle);
    let accent_bgra = rgba_to_bgra(accent_rgba.as_raw());
    let (ar, ag, ab) = CoverMath::accent(&accent_bgra);
    let accent = Color32::from_argb(255, ar, ag, ab);

    // 3. Target art (<= 160 width, <= 320 max side) premultiplied RGBA
    let art_scale = 1.0_f64.min(
        (TARGET_ART_WIDTH as f64 / src_w as f64).min(TARGET_ART_MAX_SIDE as f64 / src_h as f64),
    );
    let art_w = ((src_w as f64 * art_scale).round() as u32).max(1);
    let art_h = ((src_h as f64 * art_scale).round() as u32).max(1);
    let art_rgba = if art_w == src_w && art_h == src_h {
        rgba_img
    } else {
        image::imageops::resize(&rgba_img, art_w, art_h, FilterType::Triangle)
    };
    let art_premul = premultiply_rgba(art_rgba.as_raw());
    let art_id = TextureId(NEXT_MEDIA_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
    let art = Arc::new(MediaBitmap {
        texture_id: art_id,
        width: art_w,
        height: art_h,
        rgba_premul: art_premul,
    });

    Some(DecodedCover {
        art,
        accent,
        backdrop,
        shade,
    })
}

fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

fn premultiply_rgba(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u16;
        if a == 255 {
            out.extend_from_slice(px);
        } else if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.push(((px[0] as u16 * a + 127) / 255) as u8);
            out.push(((px[1] as u16 * a + 127) / 255) as u8);
            out.push(((px[2] as u16 * a + 127) / 255) as u8);
            out.push(px[3]);
        }
    }
    out
}

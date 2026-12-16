//! OS-agnostic native windowing, event loop, monitor enumeration, clipboard bridge,
//! context menu, and file picker abstractions (`linux_wayland`, `linux_x11`, `win32`, `headless`).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_platform::{ClipPrivacy, HitRect, NativeWindow, ScreenImage};
use holm_ui::{ClipboardBridge, CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};

pub mod headless;
#[cfg(target_os = "linux")]
pub mod linux_wayland;
#[cfg(target_os = "linux")]
pub mod linux_x11;
#[cfg(target_os = "windows")]
pub mod win32;

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("unsupported display backend: {0}")]
    Unsupported(&'static str),
    #[error("backend connection failed: {0}")]
    Connection(String),
    #[error("window creation failed: {0}")]
    Window(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenMonitorInfo {
    pub id: String,
    pub name: String,
    pub bounds_px: HitRect,
    pub work_area_px: HitRect,
    pub scale: f64,
    pub is_primary: bool,
}

#[derive(Debug, Clone)]
pub struct HostWindowSpec {
    pub role: SurfaceRole,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub min_size: Option<(u32, u32)>,
    pub position: Option<(i32, i32)>,
    pub decorations: bool,
    pub resizable: bool,
    pub transparent: bool,
    pub topmost: bool,
    pub show_in_taskbar: bool,
    pub focusable: bool,
    pub fullscreen: bool,
    pub hide_from_capture: bool,
    pub allow_drop: bool,
    pub output_id: Option<String>,
}

impl HostWindowSpec {
    pub fn for_role(role: SurfaceRole, width: u32, height: u32) -> Self {
        match role {
            SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge => Self {
                role,
                title: "Holm".to_string(),
                width,
                height,
                min_size: None,
                position: None,
                decorations: false,
                resizable: false,
                transparent: true,
                topmost: true,
                show_in_taskbar: false,
                focusable: false,
                fullscreen: false,
                hide_from_capture: role == SurfaceRole::StreamBadge,
                allow_drop: role == SurfaceRole::OverlayNotch,
                output_id: None,
            },
            SurfaceRole::ColorPickerOverlay => Self {
                role,
                title: "Holm Color Picker".to_string(),
                width,
                height,
                min_size: None,
                position: Some((0, 0)),
                decorations: false,
                resizable: false,
                transparent: true,
                topmost: true,
                show_in_taskbar: false,
                focusable: true,
                fullscreen: true,
                hide_from_capture: false,
                allow_drop: false,
                output_id: None,
            },
            SurfaceRole::HubWindow => Self {
                role,
                title: "Holm".to_string(),
                width,
                height,
                min_size: Some((720, 520)),
                position: None,
                decorations: false,
                resizable: true,
                transparent: true,
                topmost: false,
                show_in_taskbar: true,
                focusable: true,
                fullscreen: false,
                hide_from_capture: false,
                allow_drop: true,
                output_id: None,
            },
            SurfaceRole::StreamViewer => Self {
                role,
                title: "Holm Stream".to_string(),
                width,
                height,
                min_size: Some((420, 280)),
                position: None,
                decorations: false,
                resizable: true,
                transparent: false,
                topmost: false,
                show_in_taskbar: true,
                focusable: true,
                fullscreen: false,
                hide_from_capture: false,
                allow_drop: false,
                output_id: None,
            },
            SurfaceRole::CallWindow => Self {
                role,
                title: "Video call".to_string(),
                width,
                height,
                min_size: Some((480, 360)),
                position: None,
                decorations: true,
                resizable: true,
                transparent: false,
                topmost: false,
                show_in_taskbar: true,
                focusable: true,
                fullscreen: false,
                hide_from_capture: false,
                allow_drop: false,
                output_id: None,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragOutcome {
    #[default]
    None,
    Copy,
    Move,
    Link,
}

/// The edge or corner of a window a resize drag pulls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ResizeEdge {
    /// Grip size of the hub's borderless frame (`SettingsWindow.AddResizeGrips`): 6 px edges,
    /// 12 px corner squares.
    pub const EDGE: f64 = 6.0;
    pub const CORNER: f64 = 12.0;

    /// The grip under `(x, y)` in a `w`×`h` window, `None` inside the grips or outside the window.
    pub fn at(x: f64, y: f64, w: f64, h: f64, edge: f64, corner: f64) -> Option<Self> {
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            return None;
        }
        let (cl, cr, ct, cb) = (x < corner, x >= w - corner, y < corner, y >= h - corner);
        Some(match () {
            _ if ct && cl => Self::TopLeft,
            _ if ct && cr => Self::TopRight,
            _ if cb && cl => Self::BottomLeft,
            _ if cb && cr => Self::BottomRight,
            _ if x < edge => Self::Left,
            _ if x >= w - edge => Self::Right,
            _ if y < edge => Self::Top,
            _ if y >= h - edge => Self::Bottom,
            _ => return None,
        })
    }

    pub fn cursor(self) -> CursorKind {
        match self {
            Self::Left | Self::Right => CursorKind::EwResize,
            Self::Top | Self::Bottom => CursorKind::NsResize,
            Self::TopLeft | Self::BottomRight => CursorKind::NwseResize,
            Self::TopRight | Self::BottomLeft => CursorKind::NeswResize,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItemSpec {
    Action {
        id: String,
        label: String,
        enabled: bool,
        checked: Option<bool>,
    },
    Separator,
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<MenuItemSpec>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilterSpec {
    pub name: String,
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilePickerOptions {
    pub title: String,
    pub allow_multiple: bool,
    pub filters: Vec<FileFilterSpec>,
}

/// What a file picker was opened for; its files come back as [`HostEvent::FilesPicked`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilePickPurpose {
    TotpBackup,
    Design,
    ProfilePicture,
    /// A social page asked (chat attachment, Beam page); the tag goes back to it.
    Social(String),
    AiApp,
    BeamFiles,
}

/// The pickers that are open, by request number.
#[derive(Debug, Default)]
pub struct FilePicks {
    next: u64,
    open: std::collections::HashMap<u64, FilePickPurpose>,
}

impl FilePicks {
    /// Opens the system picker; the answer arrives later as `HostEvent::FilesPicked`.
    pub fn open(
        &mut self,
        session: &mut dyn HostSession,
        parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
        purpose: FilePickPurpose,
    ) {
        self.next += 1;
        self.open.insert(self.next, purpose);
        session.open_files(parent, options, self.next);
    }

    /// The request number of the picker opened last.
    pub fn last_request(&self) -> u64 {
        self.next
    }

    /// The purpose of an answered picker; `None` for an unknown or repeated answer.
    pub fn take(&mut self, request: u64) -> Option<FilePickPurpose> {
        self.open.remove(&request)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopControl {
    Continue,
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    WindowReady(SurfaceRole),
    Resized {
        role: SurfaceRole,
        width: u32,
        height: u32,
        scale: f64,
    },
    Moved {
        role: SurfaceRole,
        x: i32,
        y: i32,
    },
    Focused {
        role: SurfaceRole,
        focused: bool,
    },
    CloseRequested(SurfaceRole),
    Closed(SurfaceRole),
    RedrawRequested(SurfaceRole),
    PointerEnter {
        role: SurfaceRole,
        x: f64,
        y: f64,
    },
    PointerLeave(SurfaceRole),
    PointerMove {
        role: SurfaceRole,
        x: f64,
        y: f64,
    },
    PointerDown {
        role: SurfaceRole,
        x: f64,
        y: f64,
        button: PointerButton,
        click_count: u8,
    },
    PointerUp {
        role: SurfaceRole,
        x: f64,
        y: f64,
        button: PointerButton,
    },
    Wheel {
        role: SurfaceRole,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    KeyDown {
        role: SurfaceRole,
        key: KeyCode,
        modifiers: Modifiers,
    },
    TextInput {
        role: SurfaceRole,
        text: String,
    },
    DragEnter {
        role: SurfaceRole,
        x: f64,
        y: f64,
        paths: Vec<PathBuf>,
    },
    DragOver {
        role: SurfaceRole,
        x: f64,
        y: f64,
        paths: Vec<PathBuf>,
    },
    DragLeave(SurfaceRole),
    Drop {
        role: SurfaceRole,
        x: f64,
        y: f64,
        paths: Vec<PathBuf>,
    },
    MonitorsChanged(Vec<ScreenMonitorInfo>),
    MenuSelected {
        role: SurfaceRole,
        id: String,
    },
    MenuClosed(SurfaceRole),
    /// A file picker's answer (empty when cancelled), for `HostSession::open_files`' request.
    FilesPicked {
        request: u64,
        paths: Vec<PathBuf>,
    },
    ClipboardReady,
    Wakeup,
    TimerDue,
    Quit,
}

pub trait WakerImpl: Send + Sync {
    fn wake(&self);
    fn clear_wake(&self);
}

#[derive(Clone)]
pub struct HostWaker {
    inner: Arc<dyn WakerImpl>,
    alive: Arc<AtomicBool>,
}

impl HostWaker {
    pub fn new(inner: Arc<dyn WakerImpl>) -> Self {
        Self {
            inner,
            alive: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn with_alive(mut self, alive: Arc<AtomicBool>) -> Self {
        self.alive = alive;
        self
    }

    pub fn alive(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.alive)
    }

    pub fn wake(&self) {
        self.inner.wake();
    }

    pub fn clear_wake(&self) {
        self.inner.clear_wake();
    }
}

pub trait HostClipboard: Send + Sync {
    fn read_privacy(&self) -> ClipPrivacy;
    fn read_text(&self) -> Option<String>;
    fn set_text(&self, text: &str) -> bool;
    fn clear(&self) -> bool;
    fn read_image_bgra(&self) -> Option<ScreenImage>;
    fn set_image_bgra(&self, img: &ScreenImage) -> bool;
}

/// A PNG clipboard picture (X11 and Wayland `image/png`) as BGRA.
#[cfg(target_os = "linux")]
pub(crate) fn png_to_bgra(png: &[u8]) -> Option<ScreenImage> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some(ScreenImage {
        width: w as i32,
        height: h as i32,
        bgra,
    })
}

/// A BGRA picture as PNG, for the clipboard.
#[cfg(target_os = "linux")]
pub(crate) fn bgra_to_png(img: &ScreenImage) -> Option<Vec<u8>> {
    let (w, h) = (u32::try_from(img.width).ok()?, u32::try_from(img.height).ok()?);
    let mut rgba = img.bgra.get(..(w as usize) * (h as usize) * 4)?.to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(w, h, rgba)?
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// Adapts [`HostClipboard`] to `holm_ui::ClipboardBridge` for `Scene::dispatch_key_down`.
pub struct HostClipboardBridge<'a>(pub &'a dyn HostClipboard);

impl ClipboardBridge for HostClipboardBridge<'_> {
    fn get_text(&mut self) -> Option<String> {
        self.0.read_text()
    }

    fn set_text(&mut self, text: &str) {
        let _ = self.0.set_text(text);
    }
}

pub trait HostWindow {
    fn role(&self) -> SurfaceRole;
    fn native_window(&self) -> NativeWindow;
    fn logical_size(&self) -> (u32, u32);
    fn scale(&self) -> f64;
    fn set_title(&mut self, title: &str);
    fn set_position(&mut self, x: i32, y: i32);
    fn set_size(&mut self, width: u32, height: u32);
    fn set_visible(&mut self, visible: bool);
    fn set_fullscreen(&mut self, fullscreen: bool);
    fn activate(&mut self);
    fn begin_move_drag(&mut self);
    /// Lets the window manager resize a borderless window from `edge` while the button is held.
    /// Win32 resizes through `WM_NCHITTEST` and needs nothing here.
    fn begin_resize_drag(&mut self, _edge: ResizeEdge) {}
    /// Where the focused text field's caret is (logical px), so an IME shows its composition
    /// and candidates there. `None` when no text field has focus.
    fn set_ime_caret(&mut self, _caret: Option<holm_ui::Rect>) {}
    fn set_cursor(&mut self, cursor: CursorKind);
    fn set_allow_drop(&mut self, allow: bool);
    fn request_redraw(&mut self);
    /// Drags `paths` out of the window while the left button is held; returns once they are
    /// dropped (what the drop did with them) or the drag is given up (`None`).
    fn start_file_drag(&mut self, paths: &[PathBuf]) -> DragOutcome;
    fn close(&mut self);
    /// Frosted glass behind the window's see-through pixels (C# `TransparencyLevelHint` blur).
    /// Returns whether the system blurs; a system that can't keeps the plain see-through window.
    fn set_blur_behind(&mut self, _blur: bool) -> bool {
        false
    }
}

pub trait HostSession {
    fn waker(&self) -> HostWaker;
    fn monitors(&self) -> Vec<ScreenMonitorInfo>;
    fn primary_monitor(&self) -> Option<ScreenMonitorInfo> {
        let all = self.monitors();
        all.iter()
            .find(|m| m.is_primary)
            .cloned()
            .or_else(|| all.into_iter().next())
    }
    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError>;
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow>;
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow>;
    fn close_window(&mut self, role: SurfaceRole);
    fn clipboard(&self) -> &dyn HostClipboard;
    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        x: f64,
        y: f64,
        items: &[MenuItemSpec],
    ) -> bool;
    /// Opens the system file picker. The answer comes as `HostEvent::FilesPicked { request, .. }`:
    /// at once after Windows' modal dialog, later on Linux, whose picker runs off the UI thread.
    fn open_files(
        &mut self,
        parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
        request: u64,
    );
    fn quit(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostBackendKind {
    Wayland,
    X11,
    Win32,
    Headless,
}

/// Low-level OS loop driver implemented by Wayland, X11, Win32, and Headless hosts.
pub trait HostEventLoopDriver {
    fn backend_kind(&self) -> HostBackendKind;
    fn session(&self) -> &dyn HostSession;
    fn session_mut(&mut self) -> &mut dyn HostSession;
    fn waker(&self) -> HostWaker;
    /// Drains already-queued events without blocking, or waits up to `timeout` (`None` = indefinite)
    /// until an OS event, `HostWaker::wake()`, or timer deadline arrives.
    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>);
    fn should_quit(&self) -> bool;
}

/// Computes the exact OS wait timeout for zero-idle-CPU execution:
/// - `Some(8ms)` while animation frames are active
/// - `Some(deadline - now)` when an enabled timer is pending
/// - `None` (indefinite blocking sleep) when completely idle
pub fn compute_wait_timeout(
    needs_animation_frames: bool,
    next_timer_deadline_s: Option<f64>,
    now_s: f64,
) -> Option<Duration> {
    if needs_animation_frames {
        return Some(Duration::from_millis(8));
    }
    next_timer_deadline_s.map(|dl| {
        let rem = (dl - now_s).max(0.0);
        Duration::from_secs_f64(rem)
    })
}

pub type WakeQueue = Arc<Mutex<VecDeque<Box<dyn FnOnce() + Send>>>>;

/// High-level event loop orchestrating OS blocking wait, `UiDispatcher` wake queue,
/// and caller event/frame dispatch.
pub struct HostEventLoop {
    driver: Box<dyn HostEventLoopDriver>,
    wake_queue: WakeQueue,
    alive: Arc<AtomicBool>,
    waker: HostWaker,
    start: Instant,
}

impl HostEventLoop {
    pub fn new(driver: Box<dyn HostEventLoopDriver>) -> Self {
        let alive = Arc::new(AtomicBool::new(true));
        let waker = driver.waker().with_alive(Arc::clone(&alive));
        Self {
            driver,
            wake_queue: Arc::new(Mutex::new(VecDeque::new())),
            alive,
            waker,
            start: Instant::now(),
        }
    }

    pub fn backend_kind(&self) -> HostBackendKind {
        self.driver.backend_kind()
    }

    pub fn alive(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.alive)
    }

    pub fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    pub fn wake_queue(&self) -> WakeQueue {
        Arc::clone(&self.wake_queue)
    }

    pub fn now_s(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    pub fn session(&self) -> &dyn HostSession {
        self.driver.session()
    }

    pub fn session_mut(&mut self) -> &mut dyn HostSession {
        self.driver.session_mut()
    }

    pub fn drain_wake_queue(&self) -> usize {
        let mut drained = 0usize;
        loop {
            self.waker.clear_wake();
            let batch: Vec<_> = {
                let mut q = self.wake_queue.lock().unwrap_or_else(|e| e.into_inner());
                q.drain(..).collect()
            };
            if batch.is_empty() {
                break;
            }
            for task in batch {
                task();
                drained += 1;
            }
        }
        drained
    }

    /// Runs a single iteration (drain wake queue + wait/drain OS events + invoke `handler`).
    /// Used both by event loops and deterministically by unit/selftest loops.
    pub fn step_with<F>(&mut self, timeout: Option<Duration>, mut handler: F) -> LoopControl
    where
        F: FnMut(&mut dyn HostSession, HostEvent, f64) -> LoopControl,
    {
        let pre_drained = self.drain_wake_queue();
        let wait_timeout = if pre_drained > 0 {
            Some(Duration::ZERO)
        } else {
            timeout
        };
        let mut events = Vec::new();
        self.driver.wait_and_drain(wait_timeout, &mut events);
        self.drain_wake_queue();
        let now_s = self.now_s();

        for ev in events {
            let ctrl = handler(self.driver.session_mut(), ev, now_s);
            if ctrl == LoopControl::Exit || self.driver.should_quit() {
                return LoopControl::Exit;
            }
        }
        if self.driver.should_quit() {
            LoopControl::Exit
        } else {
            LoopControl::Continue
        }
    }

    pub fn step_once<N, F>(&mut self, mut next_wait: N, mut handler: F) -> LoopControl
    where
        N: FnMut(&dyn HostSession, f64) -> Option<Duration>,
        F: FnMut(&mut dyn HostSession, HostEvent) -> LoopControl,
    {
        let timeout = next_wait(self.driver.session(), self.now_s());
        self.step_with(timeout, |sess, ev, _| handler(sess, ev))
    }

    pub fn run<N, F>(&mut self, mut next_wait: N, mut handler: F)
    where
        N: FnMut(&dyn HostSession, f64) -> Option<Duration>,
        F: FnMut(&mut dyn HostSession, HostEvent) -> LoopControl,
    {
        while self.step_once(&mut next_wait, &mut handler) == LoopControl::Continue {}
    }
}

impl Drop for HostEventLoop {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        let pending = {
            let mut q = self.wake_queue.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *q)
        };
        drop(pending);
        self.waker.wake();
    }
}

/// Selects and initializes the appropriate host driver for the current environment.
#[cfg(target_os = "linux")]
pub fn create_host_driver(
    force_headless: bool,
    linux_platform: Option<&holm_platform_linux::LinuxPlatformServices>,
) -> Result<Box<dyn HostEventLoopDriver>, HostError> {
    if force_headless {
        return Ok(Box::new(headless::HeadlessHostDriver::new()));
    }
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
    if has_wayland {
        match linux_wayland::WaylandHostDriver::connect(
            linux_platform.map(|l| Arc::clone(&l.notch_window)),
        ) {
            Ok(driver) => return Ok(Box::new(driver)),
            Err(err) => {
                tracing::warn!("Wayland host unavailable ({err}), falling back to X11");
            }
        }
    }
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
        return Ok(Box::new(linux_x11::X11HostDriver::connect()?));
    }
    Err(HostError::Unsupported(
        "neither WAYLAND_DISPLAY (with zwlr_layer_shell_v1) nor DISPLAY is available",
    ))
}

#[cfg(target_os = "windows")]
pub fn create_host_driver(
    force_headless: bool,
    _platform_hint: Option<()>,
) -> Result<Box<dyn HostEventLoopDriver>, HostError> {
    if force_headless {
        return Ok(Box::new(headless::HeadlessHostDriver::new()));
    }
    Ok(Box::new(win32::Win32HostDriver::new()?))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn create_host_driver(
    _force_headless: bool,
    _platform_hint: Option<()>,
) -> Result<Box<dyn HostEventLoopDriver>, HostError> {
    Ok(Box::new(headless::HeadlessHostDriver::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_wait_timeout_yields_none_when_completely_idle() {
        assert_eq!(compute_wait_timeout(false, None, 10.0), None);
        assert_eq!(
            compute_wait_timeout(true, None, 10.0),
            Some(Duration::from_millis(8))
        );
        assert_eq!(
            compute_wait_timeout(false, Some(12.5), 10.0),
            Some(Duration::from_secs_f64(2.5))
        );
        assert_eq!(
            compute_wait_timeout(false, Some(9.0), 10.0),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn resize_edge_matches_the_hub_grips() {
        let hit = |x, y| ResizeEdge::at(x, y, 800.0, 600.0, ResizeEdge::EDGE, ResizeEdge::CORNER);
        assert_eq!(hit(0.0, 0.0), Some(ResizeEdge::TopLeft));
        assert_eq!(hit(11.0, 11.0), Some(ResizeEdge::TopLeft));
        assert_eq!(hit(799.0, 0.0), Some(ResizeEdge::TopRight));
        assert_eq!(hit(0.0, 599.0), Some(ResizeEdge::BottomLeft));
        assert_eq!(hit(799.0, 599.0), Some(ResizeEdge::BottomRight));
        assert_eq!(hit(3.0, 300.0), Some(ResizeEdge::Left));
        assert_eq!(hit(796.0, 300.0), Some(ResizeEdge::Right));
        assert_eq!(hit(400.0, 5.0), Some(ResizeEdge::Top));
        assert_eq!(hit(400.0, 594.0), Some(ResizeEdge::Bottom));
        assert_eq!(hit(400.0, 300.0), None);
        assert_eq!(hit(6.0, 300.0), None);
        assert_eq!(hit(400.0, 612.0), None, "outside the window");
        assert_eq!(hit(-1.0, 300.0), None);
        assert_eq!(ResizeEdge::BottomRight.cursor(), CursorKind::NwseResize);
        assert_eq!(ResizeEdge::TopRight.cursor(), CursorKind::NeswResize);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn clipboard_png_round_trips_bgra() {
        let img = ScreenImage {
            width: 2,
            height: 1,
            bgra: vec![1, 2, 3, 255, 40, 50, 60, 128],
        };
        let back = png_to_bgra(&bgra_to_png(&img).unwrap()).unwrap();
        assert_eq!((back.width, back.height, back.bgra), (2, 1, img.bgra));
    }

    #[test]
    fn host_window_spec_defaults_match_surface_roles() {
        let notch = HostWindowSpec::for_role(SurfaceRole::OverlayNotch, 560, 40);
        assert!(notch.topmost);
        assert!(notch.transparent);
        assert!(!notch.focusable);
        assert!(notch.allow_drop);
        assert!(!notch.hide_from_capture);

        let badge = HostWindowSpec::for_role(SurfaceRole::StreamBadge, 180, 32);
        assert!(badge.hide_from_capture);
        assert!(badge.topmost);

        let hub = HostWindowSpec::for_role(SurfaceRole::HubWindow, 980, 740);
        assert!(hub.focusable);
        assert!(hub.show_in_taskbar);
        assert_eq!(hub.min_size, Some((720, 520)));

        let picker = HostWindowSpec::for_role(SurfaceRole::ColorPickerOverlay, 1920, 1080);
        assert!(picker.fullscreen);
        assert!(picker.topmost);

        let call = HostWindowSpec::for_role(SurfaceRole::CallWindow, 960, 620);
        assert!(call.decorations);
        assert!(call.resizable);
        assert!(call.focusable);
        assert!(call.show_in_taskbar);
        assert!(!call.topmost);
        assert!(!call.transparent);
        assert_eq!(call.min_size, Some((480, 360)));
    }
}

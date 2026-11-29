//! Direct re-exports of `holm-platform` types/traits, `raw-window-handle 0.6` bridge
//! (`RwhPlatformWindow` / `native_window_from_rwh`), `QueueUiDispatcher`, and temporary
//! `holm-gif` cache adapters until M2a gate integration.

use std::ffi::c_void;
use std::num::{NonZeroIsize, NonZeroU32, NonZeroUsize};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

pub use holm_platform::{
    AnimationTimingLease, BoxFuture, HitRect, MediaPlatform, MediaState, MediaTimeline,
    NativeWindow, NoMediaPlatform, NoNotchWindowPlatform, NoScreenPlatform, NotchWindowPlatform,
    PlatformWindow, ScreenGrabber, ScreenImage, ScreenPlatform, Subscription, UiDispatcher,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, Win32WindowHandle,
    WindowsDisplayHandle, WindowHandle, XcbDisplayHandle, XcbWindowHandle, XlibDisplayHandle,
    XlibWindowHandle,
};

/// Extracts a `holm_platform::NativeWindow` from `raw-window-handle` 0.6 window/display handles.
pub fn native_window_from_rwh(
    window: &impl HasWindowHandle,
    display: Option<&impl HasDisplayHandle>,
) -> Option<NativeWindow> {
    let win = window.window_handle().ok()?.as_raw();
    let disp = display.and_then(|d| d.display_handle().ok().map(|h| h.as_raw()));
    match win {
        RawWindowHandle::Win32(h) => Some(NativeWindow::Win32 {
            hwnd: h.hwnd,
            hinstance: h.hinstance,
        }),
        RawWindowHandle::Xlib(h) => NonZeroU32::new(h.window as u32).map(|window| NativeWindow::X11 {
            window,
            visual_id: (h.visual_id != 0).then_some(h.visual_id as u32),
        }),
        RawWindowHandle::Xcb(h) => Some(NativeWindow::X11 {
            window: h.window,
            visual_id: h.visual_id.map(|v| v.get()),
        }),
        RawWindowHandle::Wayland(h) => {
            let d_ptr = match disp {
                Some(RawDisplayHandle::Wayland(d)) => d.display.addr(),
                _ => return None,
            };
            Some(NativeWindow::Wayland {
                display: d_ptr,
                surface: h.surface.addr(),
                layer_surface: None,
            })
        }
        _ => None,
    }
}

/// Wrapper around `holm_platform::NativeWindow` implementing `PlatformWindow` and
/// `raw_window_handle::{HasWindowHandle, HasDisplayHandle}` 0.6 for `wgpu` / `softbuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RwhPlatformWindow {
    pub window: NativeWindow,
    pub xcb_connection: Option<NonZeroUsize>,
    pub screen: i32,
}

impl RwhPlatformWindow {
    pub const fn new(window: NativeWindow) -> Self {
        Self {
            window,
            xcb_connection: None,
            screen: 0,
        }
    }

    pub fn from_rwh(
        window: &impl HasWindowHandle,
        display: Option<&impl HasDisplayHandle>,
    ) -> Option<Self> {
        let native = native_window_from_rwh(window, display)?;
        let disp = display.and_then(|d| d.display_handle().ok().map(|h| h.as_raw()));
        let (xcb_connection, screen) = match disp {
            Some(RawDisplayHandle::Xcb(d)) => (d.connection.map(|p| p.addr()), d.screen),
            Some(RawDisplayHandle::Xlib(d)) => (None, d.screen),
            _ => (None, 0),
        };
        Some(Self {
            window: native,
            xcb_connection,
            screen,
        })
    }

    pub fn with_x11_display(mut self, xcb_connection: Option<NonZeroUsize>, screen: i32) -> Self {
        self.xcb_connection = xcb_connection;
        self.screen = screen;
        self
    }

    pub fn to_raw_window_handle(&self) -> Option<RawWindowHandle> {
        match self.window {
            NativeWindow::Wayland { surface, .. } => {
                let ptr = NonNull::new(surface.get() as *mut c_void)?;
                Some(RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr)))
            }
            NativeWindow::X11 { window, visual_id } => {
                if self.xcb_connection.is_some() {
                    let mut h = XcbWindowHandle::new(window);
                    h.visual_id = visual_id.and_then(NonZeroU32::new);
                    Some(RawWindowHandle::Xcb(h))
                } else {
                    let mut h = XlibWindowHandle::new(window.get() as _);
                    h.visual_id = visual_id.unwrap_or(0) as _;
                    Some(RawWindowHandle::Xlib(h))
                }
            }
            NativeWindow::Win32 { hwnd, hinstance } => {
                let mut h = Win32WindowHandle::new(hwnd);
                h.hinstance = hinstance;
                Some(RawWindowHandle::Win32(h))
            }
            NativeWindow::Headless => None,
        }
    }

    pub fn to_raw_display_handle(&self) -> Option<RawDisplayHandle> {
        match self.window {
            NativeWindow::Wayland { display, .. } => {
                let ptr = NonNull::new(display.get() as *mut c_void)?;
                Some(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(ptr)))
            }
            NativeWindow::X11 { .. } => {
                if let Some(conn) = self.xcb_connection {
                    let ptr = NonNull::new(conn.get() as *mut c_void);
                    Some(RawDisplayHandle::Xcb(XcbDisplayHandle::new(ptr, self.screen)))
                } else {
                    Some(RawDisplayHandle::Xlib(XlibDisplayHandle::new(
                        None,
                        self.screen,
                    )))
                }
            }
            NativeWindow::Win32 { .. } => Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
            NativeWindow::Headless => None,
        }
    }
}

impl From<NativeWindow> for RwhPlatformWindow {
    fn from(window: NativeWindow) -> Self {
        Self::new(window)
    }
}

impl PlatformWindow for RwhPlatformWindow {
    fn native_window(&self) -> NativeWindow {
        self.window
    }
}

impl HasWindowHandle for RwhPlatformWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = self
            .to_raw_window_handle()
            .ok_or(HandleError::Unavailable)?;
        // SAFETY: Caller guarantees the OS window handle embedded in `NativeWindow` outlives
        // the borrowed `WindowHandle<'_>` returned here.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl HasDisplayHandle for RwhPlatformWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let raw = self
            .to_raw_display_handle()
            .ok_or(HandleError::Unavailable)?;
        // SAFETY: Caller guarantees the OS display handle embedded in `NativeWindow` outlives
        // the borrowed `DisplayHandle<'_>` returned here.
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

/// Simple thread-safe queue dispatcher suitable for tests and headless surfaces.
#[derive(Default)]
pub struct QueueUiDispatcher {
    queue: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

impl QueueUiDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn drain(&self) -> usize {
        let actions = {
            let mut guard = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        let count = actions.len();
        for action in actions {
            action();
        }
        count
    }

    pub fn pending_len(&self) -> usize {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl UiDispatcher for QueueUiDispatcher {
    fn check_access(&self) -> bool {
        true
    }

    fn post(&self, action: Box<dyn FnOnce() + Send>) {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(action);
    }

    fn invoke(&self, action: Box<dyn FnOnce() + Send>) {
        action();
    }
}

/// Constructs a `NativeWindow::Win32` helper from raw integers (`0` yields `None`).
pub fn native_win32_window(hwnd: isize, hinstance: Option<isize>) -> Option<NativeWindow> {
    Some(NativeWindow::Win32 {
        hwnd: NonZeroIsize::new(hwnd)?,
        hinstance: hinstance.and_then(NonZeroIsize::new),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifFrame {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8888 pixels.
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifAnimation {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<GifFrame>,
    pub delays_ms: Vec<u32>,
    pub total_duration_ms: u64,
    pub bytes: usize,
}

pub trait GifCacheBackend: Send + Sync {
    fn load(
        &self,
        url: &str,
        max_side: u32,
        max_frames: usize,
    ) -> BoxFuture<'_, Option<Arc<GifAnimation>>>;
    fn release_decoded(&self);
}

#[derive(Default)]
pub struct NoGifCacheBackend;

impl GifCacheBackend for NoGifCacheBackend {
    fn load(
        &self,
        _url: &str,
        _max_side: u32,
        _max_frames: usize,
    ) -> BoxFuture<'_, Option<Arc<GifAnimation>>> {
        Box::pin(std::future::ready(None))
    }
    fn release_decoded(&self) {}
}

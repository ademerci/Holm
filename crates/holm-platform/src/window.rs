use std::ffi::c_void;
use std::num::{NonZeroIsize, NonZeroU32, NonZeroUsize};
use std::ptr::NonNull;

/// A hit-testable rectangle in device pixels, relative to the notch window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HitRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl HitRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Owned, `Send + Sync`-safe native window reference across Wayland
/// (`wl_display` + `wl_surface` + optional `zwlr_layer_surface_v1`),
/// X11 (`Window` XID + optional `visual_id`), Win32 (`HWND` + optional `HINSTANCE`),
/// and `Headless`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NativeWindow {
    Wayland {
        display: NonZeroUsize,
        surface: NonZeroUsize,
        layer_surface: Option<NonZeroUsize>,
    },
    X11 {
        window: NonZeroU32,
        visual_id: Option<u32>,
    },
    Win32 {
        hwnd: NonZeroIsize,
        hinstance: Option<NonZeroIsize>,
    },
    Headless,
}

impl NativeWindow {
    /// Attaches or replaces the Wayland `zwlr_layer_surface_v1` handle on a `Wayland` window.
    pub fn with_wayland_layer_surface(self, layer_surface: NonZeroUsize) -> Self {
        match self {
            Self::Wayland {
                display, surface, ..
            } => Self::Wayland {
                display,
                surface,
                layer_surface: Some(layer_surface),
            },
            other => other,
        }
    }

    /// Converts a non-null raw pointer (such as a `zwlr_layer_surface_v1` proxy pointer) into `NonZeroUsize`.
    pub fn from_layer_surface_ptr(ptr: NonNull<c_void>) -> NonZeroUsize {
        // NonNull guarantees addr() != 0.
        ptr.addr()
    }

    /// Constructs a `Wayland` window from raw display/surface pointers and optional layer surface.
    pub fn wayland_from_ptrs(
        display: NonNull<c_void>,
        surface: NonNull<c_void>,
        layer_surface: Option<NonNull<c_void>>,
    ) -> Self {
        Self::Wayland {
            display: display.addr(),
            surface: surface.addr(),
            layer_surface: layer_surface.map(|p| p.addr()),
        }
    }

    /// Constructs an `X11` window from an XID (`0` yields `None`).
    pub fn x11(window: u32, visual_id: Option<u32>) -> Option<Self> {
        NonZeroU32::new(window).map(|window| Self::X11 {
            window,
            visual_id: visual_id.filter(|&v| v != 0),
        })
    }

    /// Constructs a `Win32` window from an `HWND` integer (`0` yields `None`).
    pub fn win32(hwnd: isize, hinstance: Option<isize>) -> Option<Self> {
        NonZeroIsize::new(hwnd).map(|hwnd| Self::Win32 {
            hwnd,
            hinstance: hinstance.and_then(NonZeroIsize::new),
        })
    }
}

/// Platform window handle provider implemented by UI surfaces (`holm-ui` / `holm-app`).
pub trait PlatformWindow: Send + Sync {
    fn native_window(&self) -> NativeWindow;
}

impl PlatformWindow for NativeWindow {
    fn native_window(&self) -> NativeWindow {
        *self
    }
}

/// Runs work on the UI thread (mirroring `IUiDispatcher` + synchronous `Invoke` needed by `HandyBridge`).
pub trait UiDispatcher: Send + Sync {
    fn check_access(&self) -> bool;
    fn post(&self, action: Box<dyn FnOnce() + Send>);
    fn invoke(&self, action: Box<dyn FnOnce() + Send>);
}

/// RAII guard for `NotchWindowPlatform::begin_animation_timing`; dropping restores normal OS timer resolution.
pub trait AnimationTimingLease: Send + Sync {}

/// What the notch window needs from the OS beyond the UI toolkit: overlay placement, click-through hit regions,
/// keyboard focus handoff, and memory trimming.
pub trait NotchWindowPlatform: Send + Sync {
    fn make_overlay(&self, window: NativeWindow);
    fn set_hit_region(&self, window: NativeWindow, x: i32, y: i32, width: i32, height: i32);
    fn set_hit_regions(&self, window: NativeWindow, rects: &[HitRect]) {
        if let Some(first) = rects.first() {
            self.set_hit_region(window, first.x, first.y, first.width, first.height);
        }
    }
    fn set_rounded_window_region(&self, _window: NativeWindow, _radius: i32) {}
    fn set_keyboard(&self, window: NativeWindow, take: bool);
    fn keep_on_top(&self, _window: NativeWindow) {}
    fn begin_animation_timing(&self) -> Option<Box<dyn AnimationTimingLease>> {
        None
    }
    fn trim_memory(&self) {}
}

/// Fallback when no windowing backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoNotchWindowPlatform;

impl NotchWindowPlatform for NoNotchWindowPlatform {
    fn make_overlay(&self, _window: NativeWindow) {}
    fn set_hit_region(&self, _window: NativeWindow, _x: i32, _y: i32, _width: i32, _height: i32) {}
    fn set_keyboard(&self, _window: NativeWindow, _take: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHost(NativeWindow);
    impl PlatformWindow for TestHost {
        fn native_window(&self) -> NativeWindow {
            self.0
        }
    }

    #[test]
    fn native_window_constructors_and_layer_surface() {
        assert_eq!(NativeWindow::x11(0, None), None);
        assert_eq!(NativeWindow::win32(0, None), None);

        let x11 = NativeWindow::x11(0x1234, Some(0)).unwrap();
        assert_eq!(
            x11,
            NativeWindow::X11 {
                window: NonZeroU32::new(0x1234).unwrap(),
                visual_id: None
            }
        );

        let win32 = NativeWindow::win32(42, Some(7)).unwrap();
        assert_eq!(
            win32,
            NativeWindow::Win32 {
                hwnd: NonZeroIsize::new(42).unwrap(),
                hinstance: NonZeroIsize::new(7)
            }
        );

        let mut d = 1u8;
        let mut s = 2u8;
        let mut l = 3u8;
        let d_ptr = NonNull::from(&mut d).cast::<c_void>();
        let s_ptr = NonNull::from(&mut s).cast::<c_void>();
        let l_ptr = NonNull::from(&mut l).cast::<c_void>();
        let wl = NativeWindow::wayland_from_ptrs(d_ptr, s_ptr, None)
            .with_wayland_layer_surface(NativeWindow::from_layer_surface_ptr(l_ptr));
        assert_eq!(
            wl,
            NativeWindow::Wayland {
                display: d_ptr.addr(),
                surface: s_ptr.addr(),
                layer_surface: Some(l_ptr.addr()),
            }
        );

        let host = TestHost(wl);
        assert_eq!(host.native_window(), wl);
        assert_eq!(NativeWindow::Headless.native_window(), NativeWindow::Headless);
    }

    #[test]
    fn default_set_hit_regions_forwards_first_rect() {
        use std::sync::Mutex;

        struct Spy(Mutex<Vec<HitRect>>);
        impl NotchWindowPlatform for Spy {
            fn make_overlay(&self, _: NativeWindow) {}
            fn set_hit_region(&self, _: NativeWindow, x: i32, y: i32, width: i32, height: i32) {
                self.0.lock().unwrap().push(HitRect::new(x, y, width, height));
            }
            fn set_keyboard(&self, _: NativeWindow, _: bool) {}
        }

        let spy = Spy(Mutex::new(Vec::new()));
        spy.set_hit_regions(NativeWindow::Headless, &[]);
        assert!(spy.0.lock().unwrap().is_empty());

        let rects = [HitRect::new(1, 2, 30, 40), HitRect::new(50, 60, 70, 80)];
        spy.set_hit_regions(NativeWindow::Headless, &rects);
        assert_eq!(*spy.0.lock().unwrap(), vec![HitRect::new(1, 2, 30, 40)]);
    }

    #[test]
    fn ui_dispatcher_check_post_invoke_contract() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct InlineDispatcher(AtomicUsize);
        impl UiDispatcher for InlineDispatcher {
            fn check_access(&self) -> bool {
                true
            }
            fn post(&self, action: Box<dyn FnOnce() + Send>) {
                self.0.fetch_add(1, Ordering::SeqCst);
                action();
            }
            fn invoke(&self, action: Box<dyn FnOnce() + Send>) {
                self.0.fetch_add(10, Ordering::SeqCst);
                action();
            }
        }

        let d = Arc::new(InlineDispatcher(AtomicUsize::new(0)));
        assert!(d.check_access());
        let ran = Arc::new(AtomicUsize::new(0));
        let r1 = Arc::clone(&ran);
        d.post(Box::new(move || {
            r1.fetch_add(1, Ordering::SeqCst);
        }));
        let r2 = Arc::clone(&ran);
        d.invoke(Box::new(move || {
            r2.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(d.0.load(Ordering::SeqCst), 11);
        assert_eq!(ran.load(Ordering::SeqCst), 2);
    }
}

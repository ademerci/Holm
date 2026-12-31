//! Linux overlay window backend (`NotchWindowPlatform`) supporting both native Wayland
//! (`zwlr_layer_shell_v1` + `wl_region` via pure-Rust `wayland-client`) and X11/XWayland
//! (`_NET_WM_STATE_*` + `shape::rectangles` + `_NET_ACTIVE_WINDOW` via pure-Rust `x11rb`).

use std::collections::HashMap;
use std::sync::Mutex;

use holm_platform::{HitRect, NativeWindow, NotchWindowPlatform};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection as WlConnection, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};
use x11rb::connection::Connection as _;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    ClipOrdering, ConnectionExt as _, InputFocus, Rectangle, Window as XWindow,
};
use x11rb::rust_connection::RustConnection;

use crate::x11;

struct WaylandRegionState;
delegate_noop!(WaylandRegionState: ignore WlRegion);

/// Registered pure-Rust `wayland-client` handles for a [`NativeWindow::Wayland`] window.
#[derive(Clone)]
pub struct WaylandSurfaceEntry {
    pub connection: WlConnection,
    pub compositor: WlCompositor,
    pub surface: WlSurface,
    pub layer_surface: Option<ZwlrLayerSurfaceV1>,
}

struct X11WindowState {
    conn: RustConnection,
    root: XWindow,
    focus_before: Option<XWindow>,
    atom_wm_state: u32,
    atom_above: u32,
    atom_sticky: u32,
    atom_skip_taskbar: u32,
    atom_skip_pager: u32,
    atom_active_window: u32,
    atom_window_type: u32,
    atom_window_type_dock: u32,
}

impl X11WindowState {
    fn connect() -> Option<Self> {
        let (conn, screen_idx) = x11::try_connect()?;
        let screen = conn.setup().roots.get(screen_idx)?;
        let root = screen.root;
        let atom_wm_state = x11::intern_atom(&conn, "_NET_WM_STATE")?;
        let atom_above = x11::intern_atom(&conn, "_NET_WM_STATE_ABOVE")?;
        let atom_sticky = x11::intern_atom(&conn, "_NET_WM_STATE_STICKY")?;
        let atom_skip_taskbar = x11::intern_atom(&conn, "_NET_WM_STATE_SKIP_TASKBAR")?;
        let atom_skip_pager = x11::intern_atom(&conn, "_NET_WM_STATE_SKIP_PAGER")?;
        let atom_active_window = x11::intern_atom(&conn, "_NET_ACTIVE_WINDOW")?;
        let atom_window_type = x11::intern_atom(&conn, "_NET_WM_WINDOW_TYPE")?;
        let atom_window_type_dock = x11::intern_atom(&conn, "_NET_WM_WINDOW_TYPE_DOCK")?;
        Some(Self {
            conn,
            root,
            focus_before: None,
            atom_wm_state,
            atom_above,
            atom_sticky,
            atom_skip_taskbar,
            atom_skip_pager,
            atom_active_window,
            atom_window_type,
            atom_window_type_dock,
        })
    }

    fn is_child_of(&self, window: XWindow, parent: XWindow) -> bool {
        if window == 0 || window == 1 /* PointerRoot */ {
            return false;
        }
        let Ok(cookie) = self.conn.query_tree(window) else {
            return false;
        };
        let Ok(reply) = cookie.reply() else {
            return false;
        };
        reply.parent == parent
    }
}

/// Overlay placement, click-through hit regions, keyboard handoff, and glibc heap trimming.
pub struct LinuxNotchWindowPlatform {
    wayland_registry: Mutex<HashMap<NativeWindow, WaylandSurfaceEntry>>,
    x11: Mutex<Option<X11WindowState>>,
    x11_unavailable: Mutex<bool>,
}

impl Default for LinuxNotchWindowPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxNotchWindowPlatform {
    pub fn new() -> Self {
        Self {
            wayland_registry: Mutex::new(HashMap::new()),
            x11: Mutex::new(None),
            x11_unavailable: Mutex::new(false),
        }
    }

    /// Associates a [`NativeWindow::Wayland`] token with live pure-Rust `wayland-client` objects.
    /// Unregistered `NativeWindow::Wayland` tokens (such as synthetic unit-test pointers) are
    /// safely treated as no-ops and never dereferenced.
    pub fn register_wayland_surface(&self, window: NativeWindow, entry: WaylandSurfaceEntry) {
        if matches!(window, NativeWindow::Wayland { .. }) {
            let mut reg = self
                .wayland_registry
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            reg.insert(window, entry);
        }
    }

    pub fn unregister_wayland_surface(&self, window: NativeWindow) {
        let mut reg = self
            .wayland_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reg.remove(&window);
    }

    fn get_wayland(&self, window: NativeWindow) -> Option<WaylandSurfaceEntry> {
        let reg = self
            .wayland_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reg.get(&window).cloned()
    }

    fn with_x11<F>(&self, f: F)
    where
        F: FnOnce(&mut X11WindowState),
    {
        if *self.x11_unavailable.lock().unwrap_or_else(|e| e.into_inner()) {
            return;
        }
        let mut guard = self.x11.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            match X11WindowState::connect() {
                Some(st) => *guard = Some(st),
                None => {
                    *self.x11_unavailable.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    return;
                }
            }
        }
        if let Some(st) = guard.as_mut() {
            f(st);
        }
    }
}

/// Converts [`HitRect`] slices into X11 `Rectangle` structs with negative dimensions clamped to 0.
pub fn to_x11_rectangles(rects: &[HitRect]) -> Vec<Rectangle> {
    rects
        .iter()
        .map(|r| Rectangle {
            x: r.x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            y: r.y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            width: r.width.max(0).min(u16::MAX as i32) as u16,
            height: r.height.max(0).min(u16::MAX as i32) as u16,
        })
        .collect()
}

impl NotchWindowPlatform for LinuxNotchWindowPlatform {
    fn make_overlay(&self, window: NativeWindow) {
        match window {
            NativeWindow::Wayland { .. } => {
                if let Some(entry) = self.get_wayland(window) {
                    if let Some(ref layer) = entry.layer_surface {
                        layer.set_layer(Layer::Overlay);
                        layer.set_anchor(Anchor::Top);
                        layer.set_exclusive_zone(0);
                    }
                    entry.surface.commit();
                    let _ = entry.connection.flush();
                }
            }
            NativeWindow::X11 { window: xid, .. } => {
                let win = xid.get();
                self.with_x11(|st| {
                    let existing = x11::get_property_u32(&st.conn, win, st.atom_window_type);
                    if existing.is_empty() {
                        x11::change_property_atoms(
                            &st.conn,
                            win,
                            st.atom_window_type,
                            &[st.atom_window_type_dock],
                        );
                    }
                    const NET_WM_STATE_ADD: u32 = 1;
                    x11::send_client_message_to_root(
                        &st.conn,
                        st.root,
                        win,
                        st.atom_wm_state,
                        [NET_WM_STATE_ADD, st.atom_above, st.atom_sticky, 1, 0],
                    );
                    x11::send_client_message_to_root(
                        &st.conn,
                        st.root,
                        win,
                        st.atom_wm_state,
                        [
                            NET_WM_STATE_ADD,
                            st.atom_skip_taskbar,
                            st.atom_skip_pager,
                            1,
                            0,
                        ],
                    );
                    let _ = st.conn.flush();
                });
            }
            NativeWindow::Win32 { .. } | NativeWindow::Headless => {}
        }
    }

    fn set_hit_region(&self, window: NativeWindow, x: i32, y: i32, width: i32, height: i32) {
        self.set_hit_regions(window, &[HitRect::new(x, y, width, height)]);
    }

    fn set_hit_regions(&self, window: NativeWindow, rects: &[HitRect]) {
        match window {
            NativeWindow::Wayland { .. } => {
                if let Some(entry) = self.get_wayland(window) {
                    let queue = entry.connection.new_event_queue::<WaylandRegionState>();
                    let qh = queue.handle();
                    let region = entry.compositor.create_region(&qh, ());
                    for rect in rects {
                        if rect.width > 0 && rect.height > 0 {
                            region.add(rect.x, rect.y, rect.width, rect.height);
                        }
                    }
                    // Empty wl_region makes the surface fully click-through in Wayland.
                    entry.surface.set_input_region(Some(&region));
                    region.destroy();
                    entry.surface.commit();
                    let _ = entry.connection.flush();
                }
            }
            NativeWindow::X11 { window: xid, .. } => {
                let win = xid.get();
                let xrects = to_x11_rectangles(rects);
                self.with_x11(|st| {
                    let _ = shape::rectangles(
                        &st.conn,
                        SO::SET,
                        SK::INPUT,
                        ClipOrdering::UNSORTED,
                        win,
                        0,
                        0,
                        &xrects,
                    );
                    let _ = st.conn.flush();
                });
            }
            NativeWindow::Win32 { .. } | NativeWindow::Headless => {}
        }
    }

    fn set_keyboard(&self, window: NativeWindow, take: bool) {
        match window {
            NativeWindow::Wayland { .. } => {
                if let Some(entry) = self.get_wayland(window) {
                    if let Some(ref layer) = entry.layer_surface {
                        layer.set_keyboard_interactivity(if take {
                            KeyboardInteractivity::OnDemand
                        } else {
                            KeyboardInteractivity::None
                        });
                    }
                    entry.surface.commit();
                    let _ = entry.connection.flush();
                }
            }
            NativeWindow::X11 { window: xid, .. } => {
                let win = xid.get();
                self.with_x11(|st| {
                    if take {
                        if let Ok(cookie) = st.conn.get_input_focus()
                            && let Ok(reply) = cookie.reply()
                        {
                            st.focus_before = Some(reply.focus);
                        }
                        x11::send_client_message_to_root(
                            &st.conn,
                            st.root,
                            win,
                            st.atom_active_window,
                            [2, 0, 0, 0, 0],
                        );
                        let _ = st.conn.set_input_focus(
                            InputFocus::PARENT,
                            win,
                            x11rb::CURRENT_TIME,
                        );
                    } else if let Some(prev) = st.focus_before.take()
                        && prev != 0
                        && prev != win
                        && let Ok(cookie) = st.conn.get_input_focus()
                        && let Ok(reply) = cookie.reply()
                        && (reply.focus == win || st.is_child_of(reply.focus, win))
                    {
                        let _ = st.conn.set_input_focus(
                            InputFocus::PARENT,
                            prev,
                            x11rb::CURRENT_TIME,
                        );
                    }
                    let _ = st.conn.flush();
                });
            }
            NativeWindow::Win32 { .. } | NativeWindow::Headless => {}
        }
    }

    fn trim_memory(&self) {
        #[cfg(target_env = "gnu")]
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    #[test]
    fn hit_rect_conversion_clamps_negative_sizes() {
        let rects = [
            HitRect::new(10, -5, 120, 40),
            HitRect::new(0, 0, -20, -1),
        ];
        let xrects = to_x11_rectangles(&rects);
        assert_eq!(xrects.len(), 2);
        assert_eq!(xrects[0].x, 10);
        assert_eq!(xrects[0].y, -5);
        assert_eq!(xrects[0].width, 120);
        assert_eq!(xrects[0].height, 40);
        assert_eq!(xrects[1].width, 0);
        assert_eq!(xrects[1].height, 0);
    }

    #[test]
    fn unregistered_wayland_and_headless_windows_are_safe_noops() {
        let _lock = holm_core::diag::Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let prev_disp = std::env::var_os("DISPLAY");
        unsafe {
            std::env::remove_var("DISPLAY");
        }

        let platform = LinuxNotchWindowPlatform::new();
        let mut d = 1u8;
        let mut s = 2u8;
        let mut l = 3u8;
        let wl = NativeWindow::wayland_from_ptrs(
            NonNull::from(&mut d).cast::<c_void>(),
            NonNull::from(&mut s).cast::<c_void>(),
            Some(NonNull::from(&mut l).cast::<c_void>()),
        );

        for win in [NativeWindow::Headless, wl] {
            platform.make_overlay(win);
            platform.set_hit_region(win, 0, 0, 100, 30);
            platform.set_hit_regions(win, &[HitRect::new(1, 2, 3, 4), HitRect::new(5, 6, 7, 8)]);
            platform.set_hit_regions(win, &[]);
            platform.set_keyboard(win, true);
            platform.set_keyboard(win, false);
        }
        platform.trim_memory();

        unsafe {
            match prev_disp {
                Some(v) => std::env::set_var("DISPLAY", v),
                None => std::env::remove_var("DISPLAY"),
            }
        }
    }
}

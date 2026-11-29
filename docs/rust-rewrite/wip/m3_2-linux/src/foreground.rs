//! Active window inspection (`_NET_ACTIVE_WINDOW`, `_NET_WM_STATE`, geometry/bounds
//! heuristic, `_NET_WM_PID` -> `/proc/{pid}/comm`, and optional Wayland
//! `zwlr_foreign_toplevel_manager_v1`).

use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};

use holm_platform::{ForegroundPlatform, ForegroundWindow};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection as WlConnection, Dispatch, QueueHandle};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt as _, EventMask, Window as XWindow};
use x11rb::rust_connection::RustConnection;

use crate::x11;

#[derive(Default, Clone)]
struct ToplevelInfo {
    app_id: String,
    activated: bool,
    fullscreen: bool,
    maximized: bool,
}

struct WlForegroundState {
    manager: Option<ZwlrForeignToplevelManagerV1>,
    toplevels: HashMap<u32, ToplevelInfo>,
    active_title: Mutex<Option<ToplevelInfo>>,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Dispatch<WlRegistry, ()> for WlForegroundState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wayland_client::protocol::wl_registry::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "zwlr_foreign_toplevel_manager_v1"
            && state.manager.is_none()
        {
            state.manager = Some(registry.bind::<ZwlrForeignToplevelManagerV1, _, _>(
                name,
                version.min(3),
                qh,
                (),
            ));
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for WlForegroundState {
    fn event(
        _: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        _: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(WlForegroundState, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for WlForegroundState {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_client::Proxy;
        let id = handle.id().protocol_id();
        let entry = state.toplevels.entry(id).or_default();
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                entry.app_id = app_id;
            }
            zwlr_foreign_toplevel_handle_v1::Event::State { state: raw } => {
                // wlr-foreign-toplevel state enum: 0=maximized, 1=minimized, 2=activated, 3=fullscreen
                let mut act = false;
                let mut full = false;
                let mut max = false;
                for chunk in raw.chunks_exact(4) {
                    let v = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    match v {
                        0 => max = true,
                        2 => act = true,
                        3 => full = true,
                        _ => {}
                    }
                }
                entry.activated = act;
                entry.fullscreen = full;
                entry.maximized = max;
            }
            zwlr_foreign_toplevel_handle_v1::Event::Done => {
                if entry.activated {
                    *state.active_title.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(entry.clone());
                }
                if let Some(ref cb) = state.on_change {
                    cb();
                }
            }
            zwlr_foreign_toplevel_handle_v1::Event::Closed => {
                state.toplevels.remove(&id);
                if let Some(ref cb) = state.on_change {
                    cb();
                }
            }
            _ => {}
        }
    }
}

struct X11FgState {
    conn: RustConnection,
    root: XWindow,
    atom_active_window: u32,
    atom_wm_state: u32,
    atom_full: u32,
    atom_vert: u32,
    atom_horz: u32,
    atom_pid: u32,
}

impl X11FgState {
    fn connect() -> Option<Self> {
        let (conn, screen_idx) = x11::try_connect()?;
        let root = conn.setup().roots.get(screen_idx)?.root;
        Some(Self {
            atom_active_window: x11::intern_atom(&conn, "_NET_ACTIVE_WINDOW")?,
            atom_wm_state: x11::intern_atom(&conn, "_NET_WM_STATE")?,
            atom_full: x11::intern_atom(&conn, "_NET_WM_STATE_FULLSCREEN")?,
            atom_vert: x11::intern_atom(&conn, "_NET_WM_STATE_MAXIMIZED_VERT")?,
            atom_horz: x11::intern_atom(&conn, "_NET_WM_STATE_MAXIMIZED_HORZ")?,
            atom_pid: x11::intern_atom(&conn, "_NET_WM_PID")?,
            conn,
            root,
        })
    }
}

pub struct LinuxForegroundPlatform {
    x11: Mutex<Option<X11FgState>>,
    unavailable: Mutex<bool>,
    wl_active: Arc<Mutex<Option<ToplevelInfo>>>,
    wl_started: Mutex<bool>,
}

impl Default for LinuxForegroundPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxForegroundPlatform {
    pub fn new() -> Self {
        Self {
            x11: Mutex::new(None),
            unavailable: Mutex::new(false),
            wl_active: Arc::new(Mutex::new(None)),
            wl_started: Mutex::new(false),
        }
    }

    fn try_start_wayland_watcher(&self, changed: Option<Arc<dyn Fn() + Send + Sync>>) -> bool {
        if !x11::is_wayland_session() {
            return false;
        }
        let mut started = self.wl_started.lock().unwrap_or_else(|e| e.into_inner());
        if *started {
            return true;
        }
        let Ok(conn) = WlConnection::connect_to_env() else {
            return false;
        };
        let mut queue = conn.new_event_queue::<WlForegroundState>();
        let qh = queue.handle();
        let active_arc = Arc::clone(&self.wl_active);
        let mut state = WlForegroundState {
            manager: None,
            toplevels: HashMap::new(),
            active_title: Mutex::new(None),
            on_change: changed,
        };
        let _reg = conn.display().get_registry(&qh, ());
        if queue.roundtrip(&mut state).is_err() || state.manager.is_none() {
            return false;
        }
        let _ = queue.roundtrip(&mut state);
        if let Some(info) = state
            .active_title
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            *active_arc.lock().unwrap_or_else(|e| e.into_inner()) = Some(info);
        }
        *started = true;
        let _ = std::thread::Builder::new()
            .name("Holm foreground wl".to_string())
            .spawn(move || {
                while queue.blocking_dispatch(&mut state).is_ok() {
                    if let Some(info) = state
                        .active_title
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                    {
                        *active_arc.lock().unwrap_or_else(|e| e.into_inner()) = Some(info);
                    }
                }
            });
        true
    }
}

impl ForegroundPlatform for LinuxForegroundPlatform {
    fn read(&self, x: i32, y: i32, width: i32, height: i32) -> ForegroundWindow {
        if let Some(info) = self
            .wl_active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return ForegroundWindow {
                fullscreen: info.fullscreen,
                process_name: info.app_id,
                maximized: info.maximized,
            };
        }

        if *self.unavailable.lock().unwrap_or_else(|e| e.into_inner()) {
            return ForegroundWindow::default();
        }
        let mut guard = self.x11.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            match X11FgState::connect() {
                Some(st) => *guard = Some(st),
                None => {
                    *self.unavailable.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    return ForegroundWindow::default();
                }
            }
        }
        let Some(ref st) = *guard else {
            return ForegroundWindow::default();
        };

        let active = x11::get_property_u32(&st.conn, st.root, st.atom_active_window);
        let Some(&win) = active.first() else {
            return ForegroundWindow::default();
        };
        if win == 0 {
            return ForegroundWindow::default();
        }

        let states = x11::get_property_u32(&st.conn, win, st.atom_wm_state);
        let mut fullscreen = states.contains(&st.atom_full);
        let mut max_v = states.contains(&st.atom_vert);
        let mut max_h = states.contains(&st.atom_horz);

        if let Ok(geom_c) = st.conn.get_geometry(win)
            && let Ok(geom) = geom_c.reply()
            && let Ok(trans_c) = st.conn.translate_coordinates(win, st.root, 0, 0)
            && let Ok(trans) = trans_c.reply()
        {
            let wx = trans.dst_x as i32;
            let wy = trans.dst_y as i32;
            let w = geom.width as i32;
            let h = geom.height as i32;
            let cx = wx + w / 2;
            let cy = wy + h / 2;
            if cx < x || cx >= x + width || cy < y || cy >= y + height {
                return ForegroundWindow::default();
            }
            if wx <= x && wy <= y && w >= width && h >= height {
                fullscreen = true;
            }
            if !fullscreen && (w as f64) >= (width as f64) * 0.98 && (h as f64) >= (height as f64) * 0.85 {
                max_v = true;
                max_h = true;
            }
        }

        let pids = x11::get_property_u32(&st.conn, win, st.atom_pid);
        let process_name = pids
            .first()
            .and_then(|pid| fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        ForegroundWindow {
            fullscreen,
            process_name,
            maximized: max_v && max_h,
        }
    }

    fn watch_changes(&self, changed: Arc<dyn Fn() + Send + Sync>) {
        if self.try_start_wayland_watcher(Some(Arc::clone(&changed))) {
            return;
        }
        let Some((conn, screen_idx)) = x11::try_connect() else {
            return;
        };
        let Some(root) = conn.setup().roots.get(screen_idx).map(|s| s.root) else {
            return;
        };
        let Some(atom_active) = x11::intern_atom(&conn, "_NET_ACTIVE_WINDOW") else {
            return;
        };
        let _ = conn.change_window_attributes(
            root,
            &x11rb::protocol::xproto::ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE),
        );
        let _ = conn.flush();
        let _ = std::thread::Builder::new()
            .name("Holm foreground x11".to_string())
            .spawn(move || {
                while let Ok(ev) = conn.wait_for_event() {
                    if let Event::PropertyNotify(p) = ev
                        && p.atom == atom_active
                    {
                        changed();
                    }
                }
            });
    }
}

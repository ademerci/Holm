//! Pure-Rust X11 / XWayland host backend (`x11rb` 32-bit ARGB TrueColor windows,
//! `_NET_WM_WINDOW_TYPE_DOCK`, `XShape`, RandR monitors + `Xft.dpi`, ICCCM clipboard,
//! XDND v5, and `rustix::event::poll` + `eventfd` zero-idle-CPU event loop).

use std::collections::{HashMap, VecDeque};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_ui::{CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, NotifyMask};
use x11rb::protocol::xfixes::{self, SelectionEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ColormapAlloc, ConfigureWindowAux,
    ConnectionExt as _, CreateWindowAux, EventMask, KeyButMask, PropMode, VisualClass,
    Window as XWindow, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec,
    ScreenMonitorInfo, WakerImpl,
};

struct EventFdWaker(Arc<OwnedFd>);

impl WakerImpl for EventFdWaker {
    fn wake(&self) {
        let val = 1u64.to_ne_bytes();
        let _ = rustix::io::write(&self.0, &val);
    }

    fn clear_wake(&self) {
        drain_eventfd(&self.0);
    }
}

fn drain_eventfd(fd: &OwnedFd) {
    let mut buf = [0u8; 8];
    let _ = rustix::io::read(fd, &mut buf);
}

fn intern_atom(conn: &RustConnection, name: &str) -> Option<u32> {
    conn.intern_atom(false, name.as_bytes())
        .ok()?
        .reply()
        .ok()
        .map(|r| r.atom)
}

#[derive(Clone, Copy)]
struct X11Atoms {
    wm_protocols: u32,
    wm_delete_window: u32,
    net_wm_window_type: u32,
    net_wm_window_type_dock: u32,
    net_wm_state: u32,
    net_wm_state_above: u32,
    net_wm_state_sticky: u32,
    net_wm_state_skip_taskbar: u32,
    net_wm_state_skip_pager: u32,
    net_wm_state_fullscreen: u32,
    net_wm_moveresize: u32,
    net_wm_name: u32,
    utf8_string: u32,
    motif_wm_hints: u32,
    clipboard: u32,
    targets: u32,
    image_png: u32,
    text_uri_list: u32,
    xdnd_aware: u32,
    xdnd_enter: u32,
    xdnd_position: u32,
    xdnd_status: u32,
    xdnd_drop: u32,
    xdnd_finished: u32,
    xdnd_action_copy: u32,
    xdnd_selection: u32,
    holm_clip_prop: u32,
}

impl X11Atoms {
    fn resolve(conn: &RustConnection) -> Option<Self> {
        Some(Self {
            wm_protocols: intern_atom(conn, "WM_PROTOCOLS")?,
            wm_delete_window: intern_atom(conn, "WM_DELETE_WINDOW")?,
            net_wm_window_type: intern_atom(conn, "_NET_WM_WINDOW_TYPE")?,
            net_wm_window_type_dock: intern_atom(conn, "_NET_WM_WINDOW_TYPE_DOCK")?,
            net_wm_state: intern_atom(conn, "_NET_WM_STATE")?,
            net_wm_state_above: intern_atom(conn, "_NET_WM_STATE_ABOVE")?,
            net_wm_state_sticky: intern_atom(conn, "_NET_WM_STATE_STICKY")?,
            net_wm_state_skip_taskbar: intern_atom(conn, "_NET_WM_STATE_SKIP_TASKBAR")?,
            net_wm_state_skip_pager: intern_atom(conn, "_NET_WM_STATE_SKIP_PAGER")?,
            net_wm_state_fullscreen: intern_atom(conn, "_NET_WM_STATE_FULLSCREEN")?,
            net_wm_moveresize: intern_atom(conn, "_NET_WM_MOVERESIZE")?,
            net_wm_name: intern_atom(conn, "_NET_WM_NAME")?,
            utf8_string: intern_atom(conn, "UTF8_STRING")?,
            motif_wm_hints: intern_atom(conn, "_MOTIF_WM_HINTS")?,
            clipboard: intern_atom(conn, "CLIPBOARD")?,
            targets: intern_atom(conn, "TARGETS")?,
            image_png: intern_atom(conn, "image/png")?,
            text_uri_list: intern_atom(conn, "text/uri-list")?,
            xdnd_aware: intern_atom(conn, "XdndAware")?,
            xdnd_enter: intern_atom(conn, "XdndEnter")?,
            xdnd_position: intern_atom(conn, "XdndPosition")?,
            xdnd_status: intern_atom(conn, "XdndStatus")?,
            xdnd_drop: intern_atom(conn, "XdndDrop")?,
            xdnd_finished: intern_atom(conn, "XdndFinished")?,
            xdnd_action_copy: intern_atom(conn, "XdndActionCopy")?,
            xdnd_selection: intern_atom(conn, "XdndSelection")?,
            holm_clip_prop: intern_atom(conn, "HOLM_CLIP_DATA")?,
        })
    }
}

struct X11Clipboard {
    conn: Arc<RustConnection>,
    owner_win: XWindow,
    atoms: X11Atoms,
    owned_text: Arc<Mutex<Option<String>>>,
}

impl X11Clipboard {
    fn request_selection(&self, target: u32) -> Option<Vec<u8>> {
        let _ = self.conn.delete_property(self.owner_win, self.atoms.holm_clip_prop);
        self.conn
            .convert_selection(
                self.owner_win,
                self.atoms.clipboard,
                target,
                self.atoms.holm_clip_prop,
                x11rb::CURRENT_TIME,
            )
            .ok()?;
        let _ = self.conn.flush();

        let deadline = std::time::Instant::now() + Duration::from_millis(250);
        while std::time::Instant::now() < deadline {
            while let Ok(Some(ev)) = self.conn.poll_for_event() {
                if let Event::SelectionNotify(sn) = ev
                    && sn.requestor == self.owner_win
                {
                    if sn.property == x11rb::NONE {
                        return None;
                    }
                    let reply = self
                        .conn
                        .get_property(true, self.owner_win, sn.property, AtomEnum::ANY, 0, 1 << 20)
                        .ok()?
                        .reply()
                        .ok()?;
                    return Some(reply.value);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    fn atom_name(&self, atom: u32) -> Option<String> {
        let rep = self.conn.get_atom_name(atom).ok()?.reply().ok()?;
        Some(String::from_utf8_lossy(&rep.name).into_owned())
    }
}

impl HostClipboard for X11Clipboard {
    fn read_privacy(&self) -> ClipPrivacy {
        let Some(raw) = self.request_selection(self.atoms.targets) else {
            return ClipPrivacy::Keep;
        };
        let mut names = Vec::new();
        for &chunk in raw.as_chunks::<4>().0 {
            let atom = u32::from_ne_bytes(chunk);
            if atom != 0
                && let Some(name) = self.atom_name(atom)
            {
                names.push(name);
            }
        }
        ClipboardFormats::judge(names.iter().map(String::as_str), None)
    }

    fn read_text(&self) -> Option<String> {
        if let Some(owned) = self.owned_text.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Some(owned);
        }
        let bytes = self
            .request_selection(self.atoms.utf8_string)
            .or_else(|| self.request_selection(u32::from(AtomEnum::STRING)))?;
        String::from_utf8(bytes).ok()
    }

    fn set_text(&self, text: &str) -> bool {
        *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());
        let ok = self
            .conn
            .set_selection_owner(self.owner_win, self.atoms.clipboard, x11rb::CURRENT_TIME)
            .is_ok();
        let _ = self.conn.flush();
        ok
    }

    fn clear(&self) -> bool {
        *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let ok = self
            .conn
            .set_selection_owner(x11rb::NONE, self.atoms.clipboard, x11rb::CURRENT_TIME)
            .is_ok();
        let _ = self.conn.flush();
        ok
    }

    fn read_image_bgra(&self) -> Option<ScreenImage> {
        let png_bytes = self.request_selection(self.atoms.image_png)?;
        let img = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png).ok()?;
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

    fn set_image_bgra(&self, _img: &ScreenImage) -> bool {
        false
    }
}

pub struct X11Window {
    conn: Arc<RustConnection>,
    root: XWindow,
    window: XWindow,
    visual_id: u32,
    atoms: X11Atoms,
    spec: HostWindowSpec,
    size: (u32, u32),
    position: (i32, i32),
    scale: f64,
    pending_redraw: Arc<Mutex<VecDeque<HostEvent>>>,
    cursor_font: Option<u32>,
    current_cursor: Option<u32>,
    last_cursor_kind: Option<CursorKind>,
}

impl X11Window {
    fn send_wm_state(&self, add: bool, prop1: u32, prop2: u32) {
        let ev = ClientMessageEvent::new(
            32,
            self.window,
            self.atoms.net_wm_state,
            [u32::from(add), prop1, prop2, 1, 0],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            ev,
        );
    }
}

impl HostWindow for X11Window {
    fn role(&self) -> SurfaceRole {
        self.spec.role
    }

    fn native_window(&self) -> NativeWindow {
        NativeWindow::x11(self.window, Some(self.visual_id)).unwrap_or(NativeWindow::Headless)
    }

    fn logical_size(&self) -> (u32, u32) {
        self.size
    }

    fn scale(&self) -> f64 {
        self.scale
    }

    fn set_title(&mut self, title: &str) {
        self.spec.title = title.to_string();
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        );
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            self.window,
            self.atoms.net_wm_name,
            self.atoms.utf8_string,
            title.as_bytes(),
        );
        let _ = self.conn.flush();
    }

    fn set_position(&mut self, x: i32, y: i32) {
        self.position = (x, y);
        let _ = self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new().x(x).y(y),
        );
        let _ = self.conn.flush();
    }

    fn set_size(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        self.size = (w, h);
        let pw = ((w as f64) * self.scale).ceil().max(1.0) as u32;
        let ph = ((h as f64) * self.scale).ceil().max(1.0) as u32;
        let _ = self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new().width(pw).height(ph),
        );
        let _ = self.conn.flush();
    }

    fn set_visible(&mut self, visible: bool) {
        if visible {
            let _ = self.conn.map_window(self.window);
        } else {
            let _ = self.conn.unmap_window(self.window);
        }
        let _ = self.conn.flush();
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.spec.fullscreen = fullscreen;
        self.send_wm_state(fullscreen, self.atoms.net_wm_state_fullscreen, 0);
        let _ = self.conn.flush();
    }

    fn activate(&mut self) {
        let _ = self.conn.map_window(self.window);
        let _ = self.conn.set_input_focus(
            x11rb::protocol::xproto::InputFocus::PARENT,
            self.window,
            x11rb::CURRENT_TIME,
        );
        let _ = self.conn.flush();
    }

    fn begin_move_drag(&mut self) {
        if let Ok(cookie) = self.conn.query_pointer(self.root)
            && let Ok(ptr) = cookie.reply()
        {
            const NET_WM_MOVERESIZE_MOVE: u32 = 8;
            let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let ev = ClientMessageEvent::new(
                32,
                self.window,
                self.atoms.net_wm_moveresize,
                [
                    ptr.root_x as u32,
                    ptr.root_y as u32,
                    NET_WM_MOVERESIZE_MOVE,
                    1,
                    1,
                ],
            );
            let _ = self.conn.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                ev,
            );
            let _ = self.conn.flush();
        }
    }

    fn set_cursor(&mut self, cursor: CursorKind) {
        if self.last_cursor_kind == Some(cursor) {
            return;
        }
        let shape: u16 = match cursor {
            CursorKind::Default => 68,   // XC_left_ptr
            CursorKind::Pointer => 60,   // XC_hand2
            CursorKind::Text => 152,     // XC_xterm
            CursorKind::Move => 52,      // XC_fleur
            CursorKind::EwResize => 108, // XC_sb_h_double_arrow
            CursorKind::NsResize => 116, // XC_sb_v_double_arrow
            CursorKind::Grab => 58,      // XC_hand1
            CursorKind::Grabbing => 52,  // XC_fleur
            CursorKind::Crosshair => 34, // XC_crosshair
        };
        let font = match self.cursor_font {
            Some(f) => f,
            None => {
                let Ok(fid) = self.conn.generate_id() else {
                    return;
                };
                if self.conn.open_font(fid, b"cursor").is_err() {
                    return;
                }
                self.cursor_font = Some(fid);
                fid
            }
        };
        let Ok(cid) = self.conn.generate_id() else {
            return;
        };
        if self
            .conn
            .create_glyph_cursor(
                cid,
                font,
                font,
                shape,
                shape + 1,
                0,
                0,
                0,
                u16::MAX,
                u16::MAX,
                u16::MAX,
            )
            .is_err()
        {
            return;
        }
        let _ = self
            .conn
            .change_window_attributes(self.window, &ChangeWindowAttributesAux::new().cursor(cid));
        if let Some(old) = self.current_cursor.replace(cid) {
            let _ = self.conn.free_cursor(old);
        }
        self.last_cursor_kind = Some(cursor);
        let _ = self.conn.flush();
    }

    fn set_allow_drop(&mut self, allow: bool) {
        self.spec.allow_drop = allow;
        if allow {
            let version = 5u32;
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                self.window,
                self.atoms.xdnd_aware,
                AtomEnum::ATOM,
                &[version],
            );
        } else {
            let _ = self.conn.delete_property(self.window, self.atoms.xdnd_aware);
        }
        let _ = self.conn.flush();
    }

    fn request_redraw(&mut self) {
        self.pending_redraw
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::RedrawRequested(self.spec.role));
    }

    fn start_file_drag(&mut self, _paths: &[PathBuf]) -> DragOutcome {
        DragOutcome::None
    }

    fn close(&mut self) {
        if let Some(cid) = self.current_cursor.take() {
            let _ = self.conn.free_cursor(cid);
        }
        if let Some(fid) = self.cursor_font.take() {
            let _ = self.conn.close_font(fid);
        }
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }
}

pub struct X11Session {
    conn: Arc<RustConnection>,
    root: XWindow,
    visual_id: u32,
    colormap: u32,
    atoms: X11Atoms,
    waker: HostWaker,
    clipboard: X11Clipboard,
    owned_text: Arc<Mutex<Option<String>>>,
    windows: HashMap<SurfaceRole, X11Window>,
    by_xid: HashMap<XWindow, SurfaceRole>,
    monitors: Vec<ScreenMonitorInfo>,
    scale: f64,
    pending_events: Arc<Mutex<VecDeque<HostEvent>>>,
    xdnd_source: Option<XWindow>,
    quit: bool,
}

impl X11Session {
    fn query_scale(conn: &RustConnection, root: XWindow) -> f64 {
        if let Ok(v) = std::env::var("GDK_SCALE")
            && let Ok(n) = v.trim().parse::<f64>()
            && n.is_finite()
            && n >= 0.5
        {
            return n;
        }
        if let Ok(cookie) = conn.get_property(
            false,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            0,
            65536,
        ) && let Ok(reply) = cookie.reply()
        {
            let text = String::from_utf8_lossy(&reply.value);
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("Xft.dpi:")
                    && let Ok(dpi) = rest.trim().parse::<f64>()
                    && dpi.is_finite()
                    && dpi >= 48.0
                {
                    return (dpi / 96.0).clamp(0.5, 4.0);
                }
            }
        }
        1.0
    }

    fn query_monitors(conn: &RustConnection, root: XWindow, scale: f64) -> Vec<ScreenMonitorInfo> {
        if let Ok(cookie) = randr::get_monitors(conn, root, true)
            && let Ok(reply) = cookie.reply()
            && !reply.monitors.is_empty()
        {
            let mut out = Vec::with_capacity(reply.monitors.len());
            for (idx, m) in reply.monitors.iter().enumerate() {
                let name = conn
                    .get_atom_name(m.name)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| String::from_utf8_lossy(&r.name).into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("monitor-{idx}"));
                let bounds = HitRect::new(i32::from(m.x), i32::from(m.y), i32::from(m.width), i32::from(m.height));
                out.push(ScreenMonitorInfo {
                    id: name.clone(),
                    name,
                    bounds_px: bounds,
                    work_area_px: bounds,
                    scale,
                    is_primary: m.primary,
                });
            }
            return out;
        }

        let screen = &conn.setup().roots[0];
        let bounds = HitRect::new(
            0,
            0,
            i32::from(screen.width_in_pixels),
            i32::from(screen.height_in_pixels),
        );
        vec![ScreenMonitorInfo {
            id: "x11-default".to_string(),
            name: "X11 Screen 0".to_string(),
            bounds_px: bounds,
            work_area_px: bounds,
            scale,
            is_primary: true,
        }]
    }

    fn keycode_to_key(&self, detail: u8, state: KeyButMask) -> (KeyCode, Option<String>) {
        let shift = state.contains(KeyButMask::SHIFT);
        if let Ok(cookie) = self.conn.get_keyboard_mapping(detail, 1)
            && let Ok(reply) = cookie.reply()
            && !reply.keysyms.is_empty()
        {
            let sym = if shift && reply.keysyms.len() > 1 && reply.keysyms[1] != 0 {
                reply.keysyms[1]
            } else {
                reply.keysyms[0]
            };
            return x11_keysym_to_key(sym);
        }
        (KeyCode::Other(u32::from(detail)), None)
    }

    fn handle_x11_event(&mut self, ev: Event) {
        match ev {
            Event::Expose(e) => {
                if e.count == 0
                    && let Some(&role) = self.by_xid.get(&e.window)
                {
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::RedrawRequested(role));
                }
            }
            Event::ConfigureNotify(e) => {
                if let Some(&role) = self.by_xid.get(&e.window)
                    && let Some(win) = self.windows.get_mut(&role)
                {
                    let lw = ((f64::from(e.width) / win.scale).round() as u32).max(1);
                    let lh = ((f64::from(e.height) / win.scale).round() as u32).max(1);
                    let mut q = self.pending_events.lock().unwrap_or_else(|e| e.into_inner());
                    if win.size != (lw, lh) {
                        win.size = (lw, lh);
                        q.push_back(HostEvent::Resized {
                            role,
                            width: lw,
                            height: lh,
                            scale: win.scale,
                        });
                    }
                    let pos = (i32::from(e.x), i32::from(e.y));
                    if win.position != pos {
                        win.position = pos;
                        q.push_back(HostEvent::Moved {
                            role,
                            x: pos.0,
                            y: pos.1,
                        });
                    }
                }
            }
            Event::FocusIn(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::Focused {
                            role,
                            focused: true,
                        });
                }
            }
            Event::FocusOut(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::Focused {
                            role,
                            focused: false,
                        });
                }
            }
            Event::EnterNotify(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let s = self.windows.get(&role).map(|w| w.scale).unwrap_or(1.0);
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::PointerEnter {
                            role,
                            x: f64::from(e.event_x) / s,
                            y: f64::from(e.event_y) / s,
                        });
                }
            }
            Event::LeaveNotify(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::PointerLeave(role));
                }
            }
            Event::MotionNotify(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let s = self.windows.get(&role).map(|w| w.scale).unwrap_or(1.0);
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::PointerMove {
                            role,
                            x: f64::from(e.event_x) / s,
                            y: f64::from(e.event_y) / s,
                        });
                }
            }
            Event::ButtonPress(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let s = self.windows.get(&role).map(|w| w.scale).unwrap_or(1.0);
                    let x = f64::from(e.event_x) / s;
                    let y = f64::from(e.event_y) / s;
                    let mut q = self.pending_events.lock().unwrap_or_else(|e| e.into_inner());
                    match e.detail {
                        1 => q.push_back(HostEvent::PointerDown {
                            role,
                            x,
                            y,
                            button: PointerButton::Left,
                            click_count: 1,
                        }),
                        2 => q.push_back(HostEvent::PointerDown {
                            role,
                            x,
                            y,
                            button: PointerButton::Middle,
                            click_count: 1,
                        }),
                        3 => q.push_back(HostEvent::PointerDown {
                            role,
                            x,
                            y,
                            button: PointerButton::Right,
                            click_count: 1,
                        }),
                        4 => q.push_back(HostEvent::Wheel {
                            role,
                            x,
                            y,
                            dx: 0.0,
                            dy: -32.0,
                        }),
                        5 => q.push_back(HostEvent::Wheel {
                            role,
                            x,
                            y,
                            dx: 0.0,
                            dy: 32.0,
                        }),
                        6 => q.push_back(HostEvent::Wheel {
                            role,
                            x,
                            y,
                            dx: -32.0,
                            dy: 0.0,
                        }),
                        7 => q.push_back(HostEvent::Wheel {
                            role,
                            x,
                            y,
                            dx: 32.0,
                            dy: 0.0,
                        }),
                        _ => {}
                    }
                }
            }
            Event::ButtonRelease(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let s = self.windows.get(&role).map(|w| w.scale).unwrap_or(1.0);
                    let x = f64::from(e.event_x) / s;
                    let y = f64::from(e.event_y) / s;
                    let btn = match e.detail {
                        1 => Some(PointerButton::Left),
                        2 => Some(PointerButton::Middle),
                        3 => Some(PointerButton::Right),
                        _ => None,
                    };
                    if let Some(button) = btn {
                        self.pending_events
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(HostEvent::PointerUp { role, x, y, button });
                    }
                }
            }
            Event::KeyPress(e) => {
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let modifiers = x11_modifiers(e.state);
                    let (key, text) = self.keycode_to_key(e.detail, e.state);
                    let mut q = self.pending_events.lock().unwrap_or_else(|e| e.into_inner());
                    q.push_back(HostEvent::KeyDown {
                        role,
                        key,
                        modifiers,
                    });
                    if let Some(t) = text
                        && !modifiers.contains(Modifiers::CTRL)
                        && !modifiers.contains(Modifiers::ALT)
                        && !modifiers.contains(Modifiers::SUPER)
                    {
                        q.push_back(HostEvent::TextInput { role, text: t });
                    }
                }
            }
            Event::ClientMessage(cm) => {
                if cm.type_ == self.atoms.wm_protocols
                    && cm.data.as_data32()[0] == self.atoms.wm_delete_window
                {
                    if let Some(&role) = self.by_xid.get(&cm.window) {
                        self.pending_events
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(HostEvent::CloseRequested(role));
                    }
                } else if cm.type_ == self.atoms.xdnd_enter {
                    self.xdnd_source = Some(cm.data.as_data32()[0]);
                    if let Some(&role) = self.by_xid.get(&cm.window) {
                        self.pending_events
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(HostEvent::DragEnter {
                                role,
                                x: 0.0,
                                y: 0.0,
                                paths: Vec::new(),
                            });
                    }
                } else if cm.type_ == self.atoms.xdnd_position {
                    let src = cm.data.as_data32()[0];
                    let status = ClientMessageEvent::new(
                        32,
                        src,
                        self.atoms.xdnd_status,
                        [cm.window, 1, 0, 0, self.atoms.xdnd_action_copy],
                    );
                    let _ = self.conn.send_event(false, src, EventMask::NO_EVENT, status);
                    let _ = self.conn.flush();
                } else if cm.type_ == self.atoms.xdnd_drop {
                    let src = cm.data.as_data32()[0];
                    let _ = self.conn.convert_selection(
                        cm.window,
                        self.atoms.xdnd_selection,
                        self.atoms.text_uri_list,
                        self.atoms.holm_clip_prop,
                        cm.data.as_data32()[2],
                    );
                    let _ = self.conn.flush();
                    self.xdnd_source = Some(src);
                }
            }
            Event::SelectionNotify(sn) => {
                if sn.selection == self.atoms.xdnd_selection
                    && sn.property != x11rb::NONE
                    && let Some(&role) = self.by_xid.get(&sn.requestor)
                {
                    if let Ok(cookie) = self.conn.get_property(
                        true,
                        sn.requestor,
                        sn.property,
                        AtomEnum::ANY,
                        0,
                        1 << 18,
                    ) && let Ok(reply) = cookie.reply()
                    {
                        let paths = decode_uri_list(&reply.value);
                        if !paths.is_empty() {
                            self.pending_events
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push_back(HostEvent::Drop {
                                    role,
                                    x: 0.0,
                                    y: 0.0,
                                    paths,
                                });
                        }
                    }
                    if let Some(src) = self.xdnd_source.take() {
                        let fin = ClientMessageEvent::new(
                            32,
                            src,
                            self.atoms.xdnd_finished,
                            [sn.requestor, 1, self.atoms.xdnd_action_copy, 0, 0],
                        );
                        let _ = self.conn.send_event(false, src, EventMask::NO_EVENT, fin);
                        let _ = self.conn.flush();
                    }
                }
            }
            Event::SelectionRequest(req) => {
                let mut prop = req.property;
                if prop == x11rb::NONE {
                    prop = req.target;
                }
                let mut notify_prop = x11rb::NONE;
                if req.target == self.atoms.targets {
                    let targets = [self.atoms.targets, self.atoms.utf8_string, u32::from(AtomEnum::STRING)];
                    let _ = self.conn.change_property32(
                        PropMode::REPLACE,
                        req.requestor,
                        prop,
                        AtomEnum::ATOM,
                        &targets,
                    );
                    notify_prop = prop;
                } else if (req.target == self.atoms.utf8_string
                    || req.target == u32::from(AtomEnum::STRING))
                    && let Some(text) = self
                        .owned_text
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                {
                    let _ = self.conn.change_property8(
                        PropMode::REPLACE,
                        req.requestor,
                        prop,
                        req.target,
                        text.as_bytes(),
                    );
                    notify_prop = prop;
                }
                let notify = x11rb::protocol::xproto::SelectionNotifyEvent {
                    response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: req.time,
                    requestor: req.requestor,
                    selection: req.selection,
                    target: req.target,
                    property: notify_prop,
                };
                let _ = self
                    .conn
                    .send_event(false, req.requestor, EventMask::NO_EVENT, notify);
                let _ = self.conn.flush();
            }
            Event::XfixesSelectionNotify(_) => {
                self.pending_events
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::ClipboardReady);
            }
            Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => {
                self.monitors = Self::query_monitors(&self.conn, self.root, self.scale);
                self.pending_events
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::MonitorsChanged(self.monitors.clone()));
            }
            _ => {}
        }
    }
}

impl HostSession for X11Session {
    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.monitors.clone()
    }

    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let pw = ((f64::from(spec.width.max(1))) * self.scale).ceil().max(1.0) as u32;
        let ph = ((f64::from(spec.height.max(1))) * self.scale).ceil().max(1.0) as u32;
        let (x, y) = spec.position.unwrap_or((0, 0));

        let xid = self
            .conn
            .generate_id()
            .map_err(|e| HostError::Window(e.to_string()))?;

        let event_mask = EventMask::EXPOSURE
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::FOCUS_CHANGE
            | EventMask::ENTER_WINDOW
            | EventMask::LEAVE_WINDOW
            | EventMask::POINTER_MOTION
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::KEY_PRESS;

        let aux = CreateWindowAux::new()
            .colormap(self.colormap)
            .border_pixel(0)
            .background_pixel(0)
            .override_redirect(u32::from(matches!(
                spec.role,
                SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge
            ) && false))
            .event_mask(event_mask);

        self.conn
            .create_window(
                32,
                xid,
                self.root,
                x as i16,
                y as i16,
                pw as u16,
                ph as u16,
                0,
                WindowClass::INPUT_OUTPUT,
                self.visual_id,
                &aux,
            )
            .map_err(|e| HostError::Window(e.to_string()))?;

        // WM_CLASS = "holm\0Holm\0"
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            xid,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"holm\0Holm\0",
        );
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            xid,
            self.atoms.wm_protocols,
            AtomEnum::ATOM,
            &[self.atoms.wm_delete_window],
        );

        if !spec.decorations {
            let hints: [u32; 5] = [2, 0, 0, 0, 0];
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                self.atoms.motif_wm_hints,
                self.atoms.motif_wm_hints,
                &hints,
            );
        }

        if matches!(spec.role, SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge) {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                self.atoms.net_wm_window_type,
                AtomEnum::ATOM,
                &[self.atoms.net_wm_window_type_dock],
            );
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                self.atoms.net_wm_state,
                AtomEnum::ATOM,
                &[
                    self.atoms.net_wm_state_above,
                    self.atoms.net_wm_state_sticky,
                    self.atoms.net_wm_state_skip_taskbar,
                    self.atoms.net_wm_state_skip_pager,
                ],
            );
        } else if spec.role == SurfaceRole::ColorPickerOverlay {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                self.atoms.net_wm_state,
                AtomEnum::ATOM,
                &[
                    self.atoms.net_wm_state_fullscreen,
                    self.atoms.net_wm_state_above,
                ],
            );
        }

        if spec.allow_drop {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                self.atoms.xdnd_aware,
                AtomEnum::ATOM,
                &[5],
            );
        }

        if let Some((mw, mh)) = spec.min_size {
            let min_pw = ((f64::from(mw.max(1))) * self.scale).ceil().max(1.0) as u32;
            let min_ph = ((f64::from(mh.max(1))) * self.scale).ceil().max(1.0) as u32;
            let mut size_hints = [0u32; 18];
            size_hints[0] = 1 << 4; // PMinSize
            size_hints[5] = min_pw;
            size_hints[6] = min_ph;
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                xid,
                AtomEnum::WM_NORMAL_HINTS,
                AtomEnum::WM_SIZE_HINTS,
                &size_hints,
            );
        }

        let title = spec.title.clone();
        let role = spec.role;
        let size = (spec.width.max(1), spec.height.max(1));
        let native = NativeWindow::x11(xid, Some(self.visual_id)).unwrap_or(NativeWindow::Headless);
        let mut win = X11Window {
            conn: Arc::clone(&self.conn),
            root: self.root,
            window: xid,
            visual_id: self.visual_id,
            atoms: self.atoms,
            spec,
            size,
            position: (x, y),
            scale: self.scale,
            pending_redraw: Arc::clone(&self.pending_events),
            cursor_font: None,
            current_cursor: None,
            last_cursor_kind: None,
        };
        win.set_title(&title);
        let _ = self.conn.map_window(xid);
        let _ = self.conn.flush();

        self.by_xid.insert(xid, role);
        self.windows.insert(role, win);
        self.pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::WindowReady(role));
        Ok(native)
    }

    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }

    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }

    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(mut win) = self.windows.remove(&role) {
            self.by_xid.remove(&win.window);
            win.close();
            self.pending_events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Closed(role));
        }
    }

    fn clipboard(&self) -> &dyn HostClipboard {
        &self.clipboard
    }

    fn show_context_menu(
        &mut self,
        _role: SurfaceRole,
        _x: f64,
        _y: f64,
        _items: &[MenuItemSpec],
    ) -> bool {
        // Rendered inside holm-ui popup overlay layer on Linux so menus work uniformly.
        false
    }

    fn open_files(
        &mut self,
        _parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
    ) -> Vec<PathBuf> {
        open_files_linux(options)
    }

    fn quit(&mut self) {
        self.quit = true;
        self.waker.wake();
    }
}

pub struct X11HostDriver {
    wake_fd: Arc<OwnedFd>,
    waker: HostWaker,
    session: X11Session,
}

impl X11HostDriver {
    pub fn connect() -> Result<Self, HostError> {
        let (conn, screen_idx) = RustConnection::connect(None)
            .map_err(|e| HostError::Connection(format!("X11 connect failed: {e}")))?;
        let conn = Arc::new(conn);
        let screen = conn
            .setup()
            .roots
            .get(screen_idx)
            .ok_or_else(|| HostError::Connection("missing X11 root screen".to_string()))?;
        let root = screen.root;

        let visual_id = screen
            .allowed_depths
            .iter()
            .find(|d| d.depth == 32)
            .and_then(|d| {
                d.visuals
                    .iter()
                    .find(|v| v.class == VisualClass::TRUE_COLOR)
                    .map(|v| v.visual_id)
            })
            .unwrap_or(screen.root_visual);

        let colormap = conn
            .generate_id()
            .map_err(|e| HostError::Connection(e.to_string()))?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual_id)
            .map_err(|e| HostError::Connection(e.to_string()))?;

        let atoms = X11Atoms::resolve(&conn)
            .ok_or_else(|| HostError::Connection("failed to intern X11 atoms".to_string()))?;

        // Hidden window for clipboard ownership/selection requests
        let clip_win = conn
            .generate_id()
            .map_err(|e| HostError::Connection(e.to_string()))?;
        conn.create_window(
            0,
            clip_win,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(|e| HostError::Connection(e.to_string()))?;

        if xfixes::query_version(&*conn, 5, 0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some()
        {
            let _ = xfixes::select_selection_input(
                &*conn,
                clip_win,
                atoms.clipboard,
                SelectionEventMask::SET_SELECTION_OWNER,
            );
        }
        let _ = randr::select_input(
            &*conn,
            root,
            NotifyMask::SCREEN_CHANGE | NotifyMask::OUTPUT_CHANGE,
        );
        let _ = conn.flush();

        let scale = X11Session::query_scale(&conn, root);
        let monitors = X11Session::query_monitors(&conn, root, scale);

        let wake_fd = Arc::new(
            eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)
                .map_err(|e| HostError::Io(std::io::Error::from_raw_os_error(e.raw_os_error())))?,
        );
        let waker = HostWaker::new(Arc::new(EventFdWaker(Arc::clone(&wake_fd))));
        let owned_text = Arc::new(Mutex::new(None));
        let clipboard = X11Clipboard {
            conn: Arc::clone(&conn),
            owner_win: clip_win,
            atoms,
            owned_text: Arc::clone(&owned_text),
        };

        Ok(Self {
            wake_fd,
            waker: waker.clone(),
            session: X11Session {
                conn,
                root,
                visual_id,
                colormap,
                atoms,
                waker,
                clipboard,
                owned_text,
                windows: HashMap::new(),
                by_xid: HashMap::new(),
                monitors,
                scale,
                pending_events: Arc::new(Mutex::new(VecDeque::new())),
                xdnd_source: None,
                quit: false,
            },
        })
    }
}

impl HostEventLoopDriver for X11HostDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::X11
    }

    fn session(&self) -> &dyn HostSession {
        &self.session
    }

    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }

    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        let _ = self.session.conn.flush();
        while let Ok(Some(ev)) = self.session.conn.poll_for_event() {
            self.session.handle_x11_event(ev);
        }

        let has_pending = !self
            .session
            .pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if !has_pending && !self.session.quit {
            let x_raw = self.session.conn.stream().as_raw_fd();
            let x_fd = unsafe { BorrowedFd::borrow_raw(x_raw) };
            let mut fds = [
                PollFd::new(&x_fd, PollFlags::IN),
                PollFd::new(&self.wake_fd, PollFlags::IN),
            ];
            let ts = timeout.map(|d| Timespec {
                tv_sec: d.as_secs() as i64,
                tv_nsec: d.subsec_nanos() as i64,
            });
            let _ = poll(&mut fds, ts.as_ref());

            if !fds[1].revents().is_empty() {
                drain_eventfd(&self.wake_fd);
                self.session
                    .pending_events
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::Wakeup);
            }
            while let Ok(Some(ev)) = self.session.conn.poll_for_event() {
                self.session.handle_x11_event(ev);
            }
        }

        let mut q = self
            .session
            .pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        while let Some(ev) = q.pop_front() {
            out.push(ev);
        }
    }

    fn should_quit(&self) -> bool {
        self.session.quit
    }
}

pub(crate) fn decode_uri_list(raw: &[u8]) -> Vec<PathBuf> {
    let text = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Ok(url) = url::Url::parse(line)
            && url.scheme() == "file"
            && let Ok(path) = url.to_file_path()
        {
            out.push(path);
        }
    }
    out
}

pub(crate) fn open_files_linux(options: &FilePickerOptions) -> Vec<PathBuf> {
    if let Some(zenity) = holm_platform_linux::x11::find_exe("zenity") {
        let mut cmd = Command::new(zenity);
        cmd.arg("--file-selection");
        if !options.title.is_empty() {
            cmd.arg(format!("--title={}", options.title));
        }
        if options.allow_multiple {
            cmd.arg("--multiple").arg("--separator=\n");
        }
        if let Ok(output) = cmd.output()
            && output.status.success()
        {
            return String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    if let Some(kdialog) = holm_platform_linux::x11::find_exe("kdialog") {
        let mut cmd = Command::new(kdialog);
        cmd.arg("--getopenfilename");
        if options.allow_multiple {
            cmd.arg("--multiple").arg("--separate-output");
        }
        if let Ok(output) = cmd.output()
            && output.status.success()
        {
            return String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect();
        }
    }
    Vec::new()
}

fn x11_modifiers(state: KeyButMask) -> Modifiers {
    let mut m = Modifiers::empty();
    if state.contains(KeyButMask::SHIFT) {
        m |= Modifiers::SHIFT;
    }
    if state.contains(KeyButMask::CONTROL) {
        m |= Modifiers::CTRL;
    }
    if state.contains(KeyButMask::MOD1) {
        m |= Modifiers::ALT;
    }
    if state.contains(KeyButMask::MOD4) {
        m |= Modifiers::SUPER;
    }
    m
}

pub(crate) fn x11_keysym_to_key(sym: u32) -> (KeyCode, Option<String>) {
    match sym {
        0xFF51 => (KeyCode::Left, None),
        0xFF53 => (KeyCode::Right, None),
        0xFF52 => (KeyCode::Up, None),
        0xFF54 => (KeyCode::Down, None),
        0xFF50 => (KeyCode::Home, None),
        0xFF57 => (KeyCode::End, None),
        0xFF08 => (KeyCode::Backspace, None),
        0xFFFF => (KeyCode::Delete, None),
        0xFF0D | 0xFF8D => (KeyCode::Enter, None),
        0xFF1B => (KeyCode::Escape, None),
        0xFF09 => (KeyCode::Tab, None),
        0x0020 => (KeyCode::Space, Some(" ".to_string())),
        0x0061 | 0x0041 => (
            KeyCode::A,
            Some(if sym == 0x0041 { "A" } else { "a" }.to_string()),
        ),
        0x0063 | 0x0043 => (
            KeyCode::C,
            Some(if sym == 0x0043 { "C" } else { "c" }.to_string()),
        ),
        0x0076 | 0x0056 => (
            KeyCode::V,
            Some(if sym == 0x0056 { "V" } else { "v" }.to_string()),
        ),
        0x0078 | 0x0058 => (
            KeyCode::X,
            Some(if sym == 0x0058 { "X" } else { "x" }.to_string()),
        ),
        0x0079 | 0x0059 => (
            KeyCode::Y,
            Some(if sym == 0x0059 { "Y" } else { "y" }.to_string()),
        ),
        0x007A | 0x005A => (
            KeyCode::Z,
            Some(if sym == 0x005A { "Z" } else { "z" }.to_string()),
        ),
        0xFFC8 => (KeyCode::F11, None),
        0x0021..=0x007E | 0x00A0..=0x00FF => {
            if let Some(ch) = char::from_u32(sym) {
                (KeyCode::Char(ch), Some(ch.to_string()))
            } else {
                (KeyCode::Other(sym), None)
            }
        }
        0x01000000..=0x0110FFFF => {
            if let Some(ch) = char::from_u32(sym - 0x01000000) {
                (KeyCode::Char(ch), Some(ch.to_string()))
            } else {
                (KeyCode::Other(sym), None)
            }
        }
        _ => (KeyCode::Other(sym), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_keysym_and_xdnd_uri_list_decode() {
        assert_eq!(x11_keysym_to_key(0xFF0D), (KeyCode::Enter, None));
        assert_eq!(x11_keysym_to_key(0xFF1B), (KeyCode::Escape, None));
        assert_eq!(
            x11_keysym_to_key(0x0063),
            (KeyCode::C, Some("c".to_string()))
        );
        assert_eq!(
            x11_keysym_to_key(0x0043),
            (KeyCode::C, Some("C".to_string()))
        );

        let raw = b"# comment\r\nfile:///tmp/hello%20world.txt\r\nhttps://example.com/skip\nfile:///var/log/a.log\n";
        let paths = decode_uri_list(raw);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/tmp/hello world.txt"),
                PathBuf::from("/var/log/a.log"),
            ]
        );
    }
}

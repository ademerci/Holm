//! Pure-Rust X11 / XWayland host backend (`x11rb` 32-bit ARGB TrueColor windows,
//! `_NET_WM_WINDOW_TYPE_DOCK`, `XShape`, RandR monitors + `Xft.dpi`, ICCCM clipboard,
//! XDND v5, and `rustix::event::poll` + `eventfd` zero-idle-CPU event loop).

use std::collections::{HashMap, VecDeque};
use std::ffi::{CString, c_char};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_ui::{CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, NotifyMask};
use x11rb::protocol::xkb;
use x11rb::protocol::xfixes::{self, SelectionEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ColormapAlloc, ConfigureWindowAux,
    ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, GrabStatus, KeyButMask, PropMode,
    SelectionRequestEvent, VisualClass, Window as XWindow, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec,
    ResizeEdge, ScreenMonitorInfo, WakerImpl, bgra_to_png, png_to_bgra,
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
    net_active_window: u32,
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
    xdnd_leave: u32,
    xdnd_status: u32,
    xdnd_drop: u32,
    xdnd_finished: u32,
    xdnd_action_copy: u32,
    xdnd_action_move: u32,
    xdnd_action_link: u32,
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
            net_active_window: intern_atom(conn, "_NET_ACTIVE_WINDOW")?,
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
            xdnd_leave: intern_atom(conn, "XdndLeave")?,
            xdnd_status: intern_atom(conn, "XdndStatus")?,
            xdnd_drop: intern_atom(conn, "XdndDrop")?,
            xdnd_finished: intern_atom(conn, "XdndFinished")?,
            xdnd_action_copy: intern_atom(conn, "XdndActionCopy")?,
            xdnd_action_move: intern_atom(conn, "XdndActionMove")?,
            xdnd_action_link: intern_atom(conn, "XdndActionLink")?,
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
    /// Holm's own clipboard picture (PNG), served like `owned_text`.
    owned_png: Arc<Mutex<Option<Vec<u8>>>>,
    /// Events read while waiting for a selection reply; the event loop handles them next.
    stash: Arc<Mutex<VecDeque<Event>>>,
}

impl X11Clipboard {
    fn owns_text(&self) -> bool {
        self.owned_text.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    fn owned_png(&self) -> Option<Vec<u8>> {
        self.owned_png.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Makes Holm the clipboard owner; the event loop answers the requests.
    fn take_selection(&self) -> bool {
        let ok = self
            .conn
            .set_selection_owner(self.owner_win, self.atoms.clipboard, x11rb::CURRENT_TIME)
            .is_ok();
        let _ = self.conn.flush();
        ok
    }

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
                let Event::SelectionNotify(sn) = ev else {
                    self.stash.lock().unwrap_or_else(|e| e.into_inner()).push_back(ev);
                    continue;
                };
                if sn.requestor != self.owner_win {
                    self.stash
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(Event::SelectionNotify(sn));
                    continue;
                }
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
        // Asking ourselves would wait for our own SelectionRequest, which only the loop answers.
        if self.owns_text() {
            return ClipboardFormats::judge(["UTF8_STRING", "STRING"], None);
        }
        if self.owned_png().is_some() {
            return ClipboardFormats::judge(["image/png"], None);
        }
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
        if self.owned_png().is_some() {
            return None;
        }
        let bytes = self
            .request_selection(self.atoms.utf8_string)
            .or_else(|| self.request_selection(u32::from(AtomEnum::STRING)))?;
        String::from_utf8(bytes).ok()
    }

    fn set_text(&self, text: &str) -> bool {
        *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());
        *self.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.take_selection()
    }

    fn clear(&self) -> bool {
        *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let ok = self
            .conn
            .set_selection_owner(x11rb::NONE, self.atoms.clipboard, x11rb::CURRENT_TIME)
            .is_ok();
        let _ = self.conn.flush();
        ok
    }

    fn read_image_bgra(&self) -> Option<ScreenImage> {
        if self.owns_text() {
            return None;
        }
        if let Some(png) = self.owned_png() {
            return png_to_bgra(&png);
        }
        png_to_bgra(&self.request_selection(self.atoms.image_png)?)
    }

    fn set_image_bgra(&self, img: &ScreenImage) -> bool {
        let Some(png) = bgra_to_png(img) else {
            return false;
        };
        // shortcut: no INCR transfer, so a picture must fit one request (BIG-REQUESTS: 16 MB+).
        *self.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = Some(png);
        *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.take_selection()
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
    /// Server time of the last click or key press; window managers check it before activating.
    user_time: Arc<AtomicU32>,
    cursor_font: Option<u32>,
    current_cursor: Option<u32>,
    last_cursor_kind: Option<CursorKind>,
    /// Events the drag-out loop read for the session's loop.
    stash: Arc<Mutex<VecDeque<Event>>>,
}

impl X11Window {
    /// `_NET_WM_MOVERESIZE` from the pointer's place: the window manager moves (8) or resizes
    /// (0-7, clockwise from the top-left corner) while the left button is held.
    fn wm_move_resize(&self, direction: u32) {
        if let Ok(cookie) = self.conn.query_pointer(self.root)
            && let Ok(ptr) = cookie.reply()
        {
            let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let ev = ClientMessageEvent::new(
                32,
                self.window,
                self.atoms.net_wm_moveresize,
                [ptr.root_x as u32, ptr.root_y as u32, direction, 1, 1],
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

    fn send_xdnd(&self, target: XWindow, kind: u32, data: [u32; 5]) {
        let ev = ClientMessageEvent::new(32, target, kind, data);
        let _ = self.conn.send_event(false, target, EventMask::NO_EVENT, ev);
        let _ = self.conn.flush();
    }

    /// The XDND-aware window under the root point (descending through frames) and its
    /// protocol version; none over Holm's own window.
    fn xdnd_target_at(&self, x: i16, y: i16) -> Option<(XWindow, u32)> {
        let mut parent = self.root;
        loop {
            let child = self
                .conn
                .translate_coordinates(self.root, parent, x, y)
                .ok()?
                .reply()
                .ok()?
                .child;
            if child == x11rb::NONE || child == self.window {
                return None;
            }
            let aware = self
                .conn
                .get_property(false, child, self.atoms.xdnd_aware, AtomEnum::ATOM, 0, 1)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().and_then(|mut v| v.next()));
            if let Some(version) = aware {
                return Some((child, version.min(5)));
            }
            parent = child;
        }
    }

    /// Answers a request for the dragged files (`text/uri-list`, or which types there are).
    fn answer_xdnd_request(&self, req: &SelectionRequestEvent, uris: &[u8]) {
        let prop = if req.property == x11rb::NONE { req.target } else { req.property };
        let mut notify_prop = x11rb::NONE;
        if req.target == self.atoms.targets {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                req.requestor,
                prop,
                AtomEnum::ATOM,
                &[self.atoms.targets, self.atoms.text_uri_list],
            );
            notify_prop = prop;
        } else if req.target == self.atoms.text_uri_list {
            let _ = self.conn.change_property8(
                PropMode::REPLACE,
                req.requestor,
                prop,
                self.atoms.text_uri_list,
                uris,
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
        let _ = self.conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify);
        let _ = self.conn.flush();
    }

    fn xdnd_outcome(&self, action: u32) -> DragOutcome {
        match action {
            a if a == self.atoms.xdnd_action_move => DragOutcome::Move,
            a if a == self.atoms.xdnd_action_link => DragOutcome::Link,
            _ => DragOutcome::Copy,
        }
    }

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
        let _ = self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE),
        );
        // EWMH: source 1 = application; the window manager raises and focuses the window.
        let ev = ClientMessageEvent::new(
            32,
            self.window,
            self.atoms.net_active_window,
            [1, self.user_time.load(Ordering::Relaxed), 0, 0, 0],
        );
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            ev,
        );
        let _ = self.conn.set_input_focus(
            x11rb::protocol::xproto::InputFocus::PARENT,
            self.window,
            x11rb::CURRENT_TIME,
        );
        let _ = self.conn.flush();
    }

    fn begin_move_drag(&mut self) {
        const NET_WM_MOVERESIZE_MOVE: u32 = 8;
        self.wm_move_resize(NET_WM_MOVERESIZE_MOVE);
    }

    fn begin_resize_drag(&mut self, edge: ResizeEdge) {
        self.wm_move_resize(match edge {
            ResizeEdge::TopLeft => 0,
            ResizeEdge::Top => 1,
            ResizeEdge::TopRight => 2,
            ResizeEdge::Right => 3,
            ResizeEdge::BottomRight => 4,
            ResizeEdge::Bottom => 5,
            ResizeEdge::BottomLeft => 6,
            ResizeEdge::Left => 7,
        });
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
            CursorKind::NwseResize => 14, // XC_bottom_right_corner
            CursorKind::NeswResize => 12, // XC_bottom_left_corner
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

    fn start_file_drag(&mut self, paths: &[PathBuf]) -> DragOutcome {
        let uris = encode_uri_list(paths);
        if uris.is_empty()
            || self
                .conn
                .set_selection_owner(self.window, self.atoms.xdnd_selection, x11rb::CURRENT_TIME)
                .is_err()
        {
            return DragOutcome::None;
        }
        // The press that started the drag holds an implicit grab; this one keeps the pointer
        // with Holm wherever it goes until the button is up.
        let grabbed = self
            .conn
            .grab_pointer(
                false,
                self.window,
                EventMask::POINTER_MOTION | EventMask::BUTTON_RELEASE,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
                x11rb::NONE,
                x11rb::NONE,
                x11rb::CURRENT_TIME,
            )
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.status == GrabStatus::SUCCESS);
        if !grabbed {
            return DragOutcome::None;
        }
        let types = [self.atoms.text_uri_list, 0, 0];
        let mut target: Option<(XWindow, u32)> = None;
        let mut accepted = false;
        let mut action = self.atoms.xdnd_action_copy;
        let mut dropped_at: Option<Instant> = None;
        let outcome = loop {
            let ev = match self.conn.poll_for_event() {
                Ok(Some(ev)) => ev,
                Ok(None) => {
                    // A target that never says it is done doesn't hold Holm for long.
                    if dropped_at.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
                        break self.xdnd_outcome(action);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(_) => break DragOutcome::None,
            };
            match ev {
                Event::MotionNotify(m) if dropped_at.is_none() => {
                    let under = self.xdnd_target_at(m.root_x, m.root_y);
                    if under.map(|t| t.0) != target.map(|t| t.0) {
                        if let Some((old, _)) = target {
                            self.send_xdnd(old, self.atoms.xdnd_leave, [self.window, 0, 0, 0, 0]);
                        }
                        if let Some((new, version)) = under {
                            self.send_xdnd(
                                new,
                                self.atoms.xdnd_enter,
                                [self.window, version << 24, types[0], types[1], types[2]],
                            );
                        }
                        target = under;
                        accepted = false;
                    }
                    if let Some((t, _)) = target {
                        // Shift asks for a move, as in file managers; the target decides.
                        let wanted = if m.state.contains(KeyButMask::SHIFT) {
                            self.atoms.xdnd_action_move
                        } else {
                            self.atoms.xdnd_action_copy
                        };
                        let at = (u32::from(m.root_x as u16) << 16) | u32::from(m.root_y as u16);
                        self.send_xdnd(t, self.atoms.xdnd_position, [self.window, 0, at, m.time, wanted]);
                    }
                }
                Event::ButtonRelease(b) if dropped_at.is_none() && b.detail == 1 => match target {
                    Some((t, _)) if accepted => {
                        self.send_xdnd(t, self.atoms.xdnd_drop, [self.window, 0, b.time, 0, 0]);
                        dropped_at = Some(Instant::now());
                    }
                    _ => {
                        if let Some((t, _)) = target {
                            self.send_xdnd(t, self.atoms.xdnd_leave, [self.window, 0, 0, 0, 0]);
                        }
                        break DragOutcome::None;
                    }
                },
                Event::ClientMessage(cm) if cm.type_ == self.atoms.xdnd_status => {
                    let d = cm.data.as_data32();
                    if target.is_some_and(|t| t.0 == d[0]) {
                        accepted = d[1] & 1 != 0;
                        if d[4] != 0 {
                            action = d[4];
                        }
                    }
                }
                Event::ClientMessage(cm) if cm.type_ == self.atoms.xdnd_finished => {
                    let d = cm.data.as_data32();
                    // Version 5 says whether the drop worked and what it did.
                    let v5 = target.is_some_and(|t| t.1 >= 5);
                    break if !v5 {
                        self.xdnd_outcome(action)
                    } else if d[1] & 1 != 0 {
                        self.xdnd_outcome(if d[2] != 0 { d[2] } else { action })
                    } else {
                        DragOutcome::None
                    };
                }
                Event::SelectionRequest(req) if req.selection == self.atoms.xdnd_selection => {
                    self.answer_xdnd_request(&req, uris.as_bytes());
                }
                other => self.stash.lock().unwrap_or_else(|e| e.into_inner()).push_back(other),
            }
        };
        let _ = self.conn.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = self.conn.flush();
        outcome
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
    owned_png: Arc<Mutex<Option<Vec<u8>>>>,
    windows: HashMap<SurfaceRole, X11Window>,
    by_xid: HashMap<XWindow, SurfaceRole>,
    monitors: Vec<ScreenMonitorInfo>,
    scale: f64,
    pending_events: Arc<Mutex<VecDeque<HostEvent>>>,
    stash: Arc<Mutex<VecDeque<Event>>>,
    user_time: Arc<AtomicU32>,
    keymap: CoreKeymap,
    compose: Option<Compose>,
    clicks: ClickCounter,
    xdnd_source: Option<XWindow>,
    xdnd_role: Option<SurfaceRole>,
    xdnd_pos: (f64, f64),
    xdnd_over: bool,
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

    fn keycode_to_key(&mut self, detail: u8, state: KeyButMask) -> (KeyCode, Option<String>) {
        let sym = self.keymap.keysym(detail, u16::from(state));
        if sym == 0 {
            return (KeyCode::Other(u32::from(detail)), None);
        }
        let (key, text) = x11_keysym_to_key(sym);
        match self.compose.as_mut().map(|c| c.feed(sym)) {
            Some(Composed::Swallow) => (key, None),
            Some(Composed::Text(t)) => (key, Some(t)),
            _ => (key, text),
        }
    }

    /// Root coordinates of an XdndPosition message, in the window's logical units.
    fn xdnd_local(&self, window: XWindow, packed: u32) -> (f64, f64) {
        let (rx, ry) = ((packed >> 16) as i16, (packed & 0xFFFF) as i16);
        let scale = self
            .by_xid
            .get(&window)
            .and_then(|r| self.windows.get(r))
            .map_or(1.0, |w| w.scale);
        self.conn
            .translate_coordinates(self.root, window, rx, ry)
            .ok()
            .and_then(|c| c.reply().ok())
            .map_or((0.0, 0.0), |r| {
                (f64::from(r.dst_x) / scale, f64::from(r.dst_y) / scale)
            })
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
                self.user_time.store(e.time, Ordering::Relaxed);
                if let Some(&role) = self.by_xid.get(&e.event) {
                    let s = self.windows.get(&role).map(|w| w.scale).unwrap_or(1.0);
                    let x = f64::from(e.event_x) / s;
                    let y = f64::from(e.event_y) / s;
                    let mut q = self.pending_events.lock().unwrap_or_else(|e| e.into_inner());
                    let button = match e.detail {
                        1 => Some(PointerButton::Left),
                        2 => Some(PointerButton::Middle),
                        3 => Some(PointerButton::Right),
                        8 => Some(PointerButton::Back),
                        _ => None,
                    };
                    if let Some(button) = button {
                        let click_count = self.clicks.press(Instant::now(), role, button, x, y);
                        q.push_back(HostEvent::PointerDown {
                            role,
                            x,
                            y,
                            button,
                            click_count,
                        });
                    }
                    match e.detail {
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
                        8 => Some(PointerButton::Back),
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
                self.user_time.store(e.time, Ordering::Relaxed);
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
                    // DragEnter waits for the first XdndPosition, which carries the pointer.
                    self.xdnd_source = Some(cm.data.as_data32()[0]);
                    self.xdnd_role = self.by_xid.get(&cm.window).copied();
                    self.xdnd_over = false;
                } else if cm.type_ == self.atoms.xdnd_position {
                    let data = cm.data.as_data32();
                    let src = data[0];
                    let status = ClientMessageEvent::new(
                        32,
                        src,
                        self.atoms.xdnd_status,
                        [cm.window, 1, 0, 0, self.atoms.xdnd_action_copy],
                    );
                    let _ = self.conn.send_event(false, src, EventMask::NO_EVENT, status);
                    let _ = self.conn.flush();
                    if self.xdnd_role.is_none() {
                        self.xdnd_role = self.by_xid.get(&cm.window).copied();
                    }
                    if let Some(role) = self.xdnd_role {
                        let (x, y) = self.xdnd_local(cm.window, data[2]);
                        self.xdnd_pos = (x, y);
                        let paths = Vec::new();
                        let ev = if std::mem::replace(&mut self.xdnd_over, true) {
                            HostEvent::DragOver { role, x, y, paths }
                        } else {
                            HostEvent::DragEnter { role, x, y, paths }
                        };
                        self.pending_events
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ev);
                    }
                } else if cm.type_ == self.atoms.xdnd_leave {
                    self.xdnd_source = None;
                    self.xdnd_over = false;
                    if let Some(role) = self.xdnd_role.take() {
                        self.pending_events
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(HostEvent::DragLeave(role));
                    }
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
                    && let Some(&role) = self.by_xid.get(&sn.requestor)
                {
                    let paths = if sn.property == x11rb::NONE {
                        Vec::new()
                    } else {
                        self.conn
                            .get_property(true, sn.requestor, sn.property, AtomEnum::ANY, 0, 1 << 18)
                            .ok()
                            .and_then(|c| c.reply().ok())
                            .map(|r| decode_uri_list(&r.value))
                            .unwrap_or_default()
                    };
                    let (x, y) = self.xdnd_pos;
                    self.xdnd_role = None;
                    self.xdnd_over = false;
                    // An empty drop still has to close the drop area.
                    let ev = if paths.is_empty() {
                        HostEvent::DragLeave(role)
                    } else {
                        HostEvent::Drop { role, x, y, paths }
                    };
                    self.pending_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ev);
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
                let png = self.owned_png.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if req.target == self.atoms.targets {
                    let targets = if png.is_some() {
                        vec![self.atoms.targets, self.atoms.image_png]
                    } else {
                        vec![self.atoms.targets, self.atoms.utf8_string, u32::from(AtomEnum::STRING)]
                    };
                    let _ = self.conn.change_property32(
                        PropMode::REPLACE,
                        req.requestor,
                        prop,
                        AtomEnum::ATOM,
                        &targets,
                    );
                    notify_prop = prop;
                } else if req.target == self.atoms.image_png
                    && let Some(png) = png
                {
                    let _ = self.conn.change_property8(
                        PropMode::REPLACE,
                        req.requestor,
                        prop,
                        req.target,
                        &png,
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
            Event::SelectionClear(e) if e.selection == self.atoms.clipboard => {
                // Another client took the clipboard: stop answering reads with our old text.
                *self.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *self.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            Event::MappingNotify(_) => {
                self.keymap = CoreKeymap::load(&self.conn);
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
            user_time: Arc::clone(&self.user_time),
            cursor_font: None,
            current_cursor: None,
            last_cursor_kind: None,
            stash: Arc::clone(&self.stash),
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
        request: u64,
    ) {
        open_files_linux(
            options,
            request,
            Arc::clone(&self.pending_events),
            self.waker.clone(),
        );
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
        // XKB-aware clients get the layout group in bits 13-14 of key event states.
        let _ = xkb::ConnectionExt::xkb_use_extension(&*conn, 1, 0).map(|c| c.reply());
        let keymap = CoreKeymap::load(&conn);
        let _ = conn.flush();

        let scale = X11Session::query_scale(&conn, root);
        let monitors = X11Session::query_monitors(&conn, root, scale);

        let wake_fd = Arc::new(
            eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)
                .map_err(|e| HostError::Io(std::io::Error::from_raw_os_error(e.raw_os_error())))?,
        );
        let waker = HostWaker::new(Arc::new(EventFdWaker(Arc::clone(&wake_fd))));
        let owned_text = Arc::new(Mutex::new(None));
        let owned_png = Arc::new(Mutex::new(None));
        let stash = Arc::new(Mutex::new(VecDeque::new()));
        let clipboard = X11Clipboard {
            conn: Arc::clone(&conn),
            owner_win: clip_win,
            atoms,
            owned_text: Arc::clone(&owned_text),
            owned_png: Arc::clone(&owned_png),
            stash: Arc::clone(&stash),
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
                owned_png,
                windows: HashMap::new(),
                by_xid: HashMap::new(),
                monitors,
                scale,
                pending_events: Arc::new(Mutex::new(VecDeque::new())),
                stash,
                user_time: Arc::new(AtomicU32::new(0)),
                keymap,
                compose: Compose::new(),
                clicks: ClickCounter::default(),
                xdnd_source: None,
                xdnd_role: None,
                xdnd_pos: (0.0, 0.0),
                xdnd_over: false,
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
        self.pump();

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
            let hung_up = fds[0].revents().intersects(PollFlags::HUP | PollFlags::ERR);

            if !fds[1].revents().is_empty() {
                drain_eventfd(&self.wake_fd);
                self.session
                    .pending_events
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::Wakeup);
            }
            self.pump();
            if hung_up && !self.session.quit {
                tracing::warn!("X11 connection hung up, quitting");
                self.session.quit = true;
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

impl X11HostDriver {
    /// Handles stashed and queued X events; a broken connection ends the loop instead of spinning.
    fn pump(&mut self) {
        loop {
            let stashed = self.session.stash.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            let Some(ev) = stashed else { break };
            self.session.handle_x11_event(ev);
        }
        loop {
            match self.session.conn.poll_for_event() {
                Ok(Some(ev)) => self.session.handle_x11_event(ev),
                Ok(None) => break,
                Err(err) => {
                    tracing::warn!("X11 connection lost ({err}), quitting");
                    self.session.quit = true;
                    break;
                }
            }
        }
    }
}

/// `text/uri-list` for files: one `file://` URL per line, CRLF-terminated.
pub(crate) fn encode_uri_list(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .filter_map(|p| url::Url::from_file_path(p).ok())
        .map(|u| format!("{u}\r\n"))
        .collect()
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

/// Runs the picker on its own thread, so the notch keeps drawing while it is open, and queues
/// its answer as `HostEvent::FilesPicked`. The desktop portal first, then zenity or kdialog.
pub(crate) fn open_files_linux(
    options: &FilePickerOptions,
    request: u64,
    queue: Arc<Mutex<VecDeque<HostEvent>>>,
    waker: HostWaker,
) {
    let options = options.clone();
    let answers = Arc::clone(&queue);
    let spawned = std::thread::Builder::new()
        .name("holm-file-picker".into())
        .spawn(move || {
            let paths = pick_files_blocking(&options);
            answers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::FilesPicked { request, paths });
            waker.wake();
        });
    if spawned.is_err() {
        queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::FilesPicked {
                request,
                paths: Vec::new(),
            });
    }
}

fn pick_files_blocking(options: &FilePickerOptions) -> Vec<PathBuf> {
    let portal_filters: Vec<(String, Vec<String>)> = picker_filters(options)
        .into_iter()
        .map(|(name, patterns)| (name, patterns.split(' ').map(str::to_string).collect()))
        .collect();
    if let Some(paths) = holm_platform_linux::file_chooser::open_files(
        &options.title,
        options.allow_multiple,
        &portal_filters,
    ) {
        return paths;
    }
    if let Some(zenity) = holm_platform_linux::x11::find_exe("zenity") {
        let mut cmd = Command::new(zenity);
        cmd.arg("--file-selection");
        if !options.title.is_empty() {
            cmd.arg(format!("--title={}", options.title));
        }
        if options.allow_multiple {
            cmd.arg("--multiple").arg("--separator=\n");
        }
        for (name, patterns) in picker_filters(options) {
            cmd.arg(format!("--file-filter={name} | {patterns}"));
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
        if !options.title.is_empty() {
            cmd.arg("--title").arg(&options.title);
        }
        cmd.arg("--getopenfilename");
        if options.allow_multiple {
            cmd.arg("--multiple").arg("--separate-output");
        }
        let filters: Vec<String> = picker_filters(options)
            .into_iter()
            .map(|(name, patterns)| format!("{name} ({patterns})"))
            .collect();
        if !filters.is_empty() {
            cmd.arg(".").arg(filters.join("\n"));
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

/// `(name, "*.png *.jpg")` pairs for zenity and kdialog; filters without extensions are skipped.
fn picker_filters(options: &FilePickerOptions) -> Vec<(String, String)> {
    options
        .filters
        .iter()
        .filter(|f| !f.extensions.is_empty())
        .map(|f| {
            let patterns: Vec<String> = f
                .extensions
                .iter()
                .map(|e| format!("*.{}", e.trim_start_matches("*.").trim_start_matches('.')))
                .collect();
            (f.name.clone(), patterns.join(" "))
        })
        // Like the Windows dialog: the named filters first, then every file.
        .chain((!options.filters.is_empty()).then(|| ("All files".to_string(), "*".to_string())))
        .collect()
}

/// Maps an X keysym (also used for Wayland/xkbcommon) to Holm's key and the text it types.
pub(crate) fn x11_keysym_to_key(sym: u32) -> (KeyCode, Option<String>) {
    let key = match sym {
        0xFF51 | 0xFF96 => KeyCode::Left,
        0xFF53 | 0xFF98 => KeyCode::Right,
        0xFF52 | 0xFF97 => KeyCode::Up,
        0xFF54 | 0xFF99 => KeyCode::Down,
        0xFF50 | 0xFF95 => KeyCode::Home,
        0xFF57 | 0xFF9C => KeyCode::End,
        0xFF08 => KeyCode::Backspace,
        0xFFFF | 0xFF9F => KeyCode::Delete,
        0xFF0D | 0xFF8D => KeyCode::Enter,
        0xFF1B => KeyCode::Escape,
        0xFF09 | 0xFF89 | 0xFE20 => KeyCode::Tab,
        0xFFC8 => KeyCode::F11,
        _ => {
            return match xkeysym::Keysym::new(sym).key_char().filter(|c| !c.is_control()) {
                Some(ch) => (char_key(ch), Some(ch.to_string())),
                None => (KeyCode::Other(sym), None),
            };
        }
    };
    (key, None)
}

fn char_key(ch: char) -> KeyCode {
    match ch {
        ' ' => KeyCode::Space,
        'a' | 'A' => KeyCode::A,
        'c' | 'C' => KeyCode::C,
        'v' | 'V' => KeyCode::V,
        'x' | 'X' => KeyCode::X,
        'y' | 'Y' => KeyCode::Y,
        'z' | 'Z' => KeyCode::Z,
        _ => KeyCode::Char(ch),
    }
}

/// The server's core keyboard mapping, fetched once and again on `MappingNotify`.
#[derive(Default)]
struct CoreKeymap {
    min_keycode: u8,
    per: usize,
    syms: Vec<u32>,
    mods: KeyMods,
}

/// Modifier bits that hold Num_Lock and ISO_Level3_Shift (AltGr). The layout group comes
/// from XKB state bits 13-14, not Mode_switch, which XKB servers often share with Mod5.
#[derive(Default, Clone, Copy)]
struct KeyMods {
    num_lock: u16,
    level3: u16,
}

impl CoreKeymap {
    fn load(conn: &RustConnection) -> Self {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let Some(map) = conn
            .get_keyboard_mapping(min, max.saturating_sub(min).saturating_add(1))
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return Self::default();
        };
        let mut km = Self {
            min_keycode: min,
            per: usize::from(map.keysyms_per_keycode),
            syms: map.keysyms,
            mods: KeyMods::default(),
        };
        if let Some(modmap) = conn.get_modifier_mapping().ok().and_then(|c| c.reply().ok()) {
            let per_mod = (modmap.keycodes.len() / 8).max(1);
            let mut mods = KeyMods::default();
            for (i, codes) in modmap.keycodes.chunks(per_mod).take(8).enumerate() {
                let bit = 1u16 << i;
                for &code in codes.iter().filter(|&&c| c != 0) {
                    for &sym in km.syms_for(code) {
                        match sym {
                            0xFF7F => mods.num_lock |= bit,
                            0xFE03 => mods.level3 |= bit,
                            _ => {}
                        }
                    }
                }
            }
            km.mods = mods;
        }
        km
    }

    fn syms_for(&self, keycode: u8) -> &[u32] {
        let Some(idx) = keycode.checked_sub(self.min_keycode) else {
            return &[];
        };
        let start = usize::from(idx) * self.per;
        self.syms.get(start..start + self.per).unwrap_or(&[])
    }

    fn keysym(&self, keycode: u8, state: u16) -> u32 {
        pick_keysym(self.syms_for(keycode), state, self.mods)
    }
}

/// Core-protocol keysym selection (X11 protocol §5 plus the XKB core-map column order:
/// G1L1 G1L2 G2L1 G2L2 G1L3 G1L4 G2L3 G2L4). Returns 0 (NoSymbol) when the key has none.
fn pick_keysym(syms: &[u32], state: u16, mods: KeyMods) -> u32 {
    const SHIFT: u16 = 1;
    const LOCK: u16 = 2;
    let col = |i: usize| syms.get(i).copied().filter(|&s| s != 0);
    let group2 = (state >> 13) & 3 != 0;
    let level3 = state & mods.level3 != 0;
    let base = usize::from(group2) * 2 + usize::from(level3) * 4;
    let (k1, k2) = match col(base) {
        Some(k1) => (k1, col(base + 1)),
        None => match col(0) {
            Some(k1) => (k1, col(1)),
            None => return 0,
        },
    };
    let (k1, k2) = match k2 {
        Some(k2) => (k1, k2),
        None => (keysym_case(k1, false), keysym_case(k1, true)),
    };
    let shift = state & SHIFT != 0;
    if state & mods.num_lock != 0 && xkeysym::Keysym::new(k2).is_keypad_key() {
        return if shift { k1 } else { k2 };
    }
    let sym = if shift { k2 } else { k1 };
    // Caps Lock inverts the case Shift chose, like XKB's ALPHABETIC type.
    if state & LOCK != 0 {
        keysym_case(sym, !shift)
    } else {
        sym
    }
}

/// The upper- or lowercase form of a keysym, or the keysym itself if it has no case.
fn keysym_case(sym: u32, upper: bool) -> u32 {
    let Some(ch) = xkeysym::Keysym::new(sym).key_char() else {
        return sym;
    };
    let mut mapped = if upper {
        ch.to_uppercase().collect::<Vec<_>>()
    } else {
        ch.to_lowercase().collect::<Vec<_>>()
    };
    match (mapped.pop(), mapped.is_empty()) {
        (Some(c), true) if c != ch => xkeysym::Keysym::from_char(c).raw(),
        _ => sym,
    }
}

/// Dead keys and the Compose key through libxkbcommon's compose tables (loaded at run time).
pub(crate) struct Compose {
    lib: &'static xkbcommon_dl::XkbCommonCompose,
    table: *mut xkbcommon_dl::xkb_compose_table,
    state: *mut xkbcommon_dl::xkb_compose_state,
}

pub(crate) enum Composed {
    /// Not part of a sequence: use the key's own text.
    Pass,
    /// Inside a sequence or a cancelled one: type nothing.
    Swallow,
    Text(String),
}

impl Compose {
    pub(crate) fn new() -> Option<Self> {
        use xkbcommon_dl::{xkb_compose_compile_flags, xkb_compose_state_flags, xkb_context_flags};
        let xkb = xkbcommon_dl::xkbcommon_option()?;
        let lib = xkbcommon_dl::xkbcommon_compose_option()?;
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| "C".to_string());
        let locale = CString::new(locale).ok()?;
        // SAFETY: plain libxkbcommon calls; every pointer is checked before use and owned by Self.
        unsafe {
            let ctx = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                return None;
            }
            let table = (lib.xkb_compose_table_new_from_locale)(
                ctx,
                locale.as_ptr(),
                xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS,
            );
            (xkb.xkb_context_unref)(ctx);
            if table.is_null() {
                return None;
            }
            let state = (lib.xkb_compose_state_new)(
                table,
                xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS,
            );
            if state.is_null() {
                (lib.xkb_compose_table_unref)(table);
                return None;
            }
            Some(Self { lib, table, state })
        }
    }

    pub(crate) fn feed(&mut self, sym: u32) -> Composed {
        use xkbcommon_dl::{xkb_compose_feed_result, xkb_compose_status};
        // SAFETY: `state` is valid for the life of Self.
        unsafe {
            if (self.lib.xkb_compose_state_feed)(self.state, sym)
                == xkb_compose_feed_result::XKB_COMPOSE_FEED_IGNORED
            {
                return Composed::Pass;
            }
            match (self.lib.xkb_compose_state_get_status)(self.state) {
                xkb_compose_status::XKB_COMPOSE_NOTHING => Composed::Pass,
                xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                    let mut buf = [0 as c_char; 64];
                    let n = (self.lib.xkb_compose_state_get_utf8)(self.state, buf.as_mut_ptr(), buf.len());
                    let bytes: Vec<u8> = buf[..usize::try_from(n).unwrap_or(0).min(63)]
                        .iter()
                        .map(|&b| b as u8)
                        .collect();
                    match String::from_utf8(bytes) {
                        Ok(t) if !t.is_empty() => Composed::Text(t),
                        _ => Composed::Swallow,
                    }
                }
                _ => Composed::Swallow,
            }
        }
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        // SAFETY: both pointers came from libxkbcommon and are released once.
        unsafe {
            (self.lib.xkb_compose_state_unref)(self.state);
            (self.lib.xkb_compose_table_unref)(self.table);
        }
    }
}

/// Counts double and triple clicks: same button and window, within 500 ms and 4 logical px.
#[derive(Default)]
pub(crate) struct ClickCounter {
    last: Option<(Instant, SurfaceRole, PointerButton, f64, f64)>,
    count: u8,
}

impl ClickCounter {
    const INTERVAL: Duration = Duration::from_millis(500);
    const SLOP: f64 = 4.0;

    pub(crate) fn press(
        &mut self,
        now: Instant,
        role: SurfaceRole,
        button: PointerButton,
        x: f64,
        y: f64,
    ) -> u8 {
        self.count = match self.last {
            Some((t, r, b, lx, ly))
                if r == role
                    && b == button
                    && now.saturating_duration_since(t) <= Self::INTERVAL
                    && (x - lx).abs() <= Self::SLOP
                    && (y - ly).abs() <= Self::SLOP =>
            {
                self.count.saturating_add(1)
            }
            _ => 1,
        };
        self.last = Some((now, role, button, x, y));
        self.count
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

        assert_eq!(x11_keysym_to_key(0xFFB7), (KeyCode::Char('7'), Some("7".to_string())));
        assert_eq!(x11_keysym_to_key(0xFF95), (KeyCode::Home, None));
        assert_eq!(x11_keysym_to_key(0xFE20), (KeyCode::Tab, None));
        assert_eq!(x11_keysym_to_key(0x20AC), (KeyCode::Char('€'), Some("€".to_string())));
        assert_eq!(x11_keysym_to_key(0x01B1), (KeyCode::Char('ą'), Some("ą".to_string())));
        assert_eq!(x11_keysym_to_key(0xFFE1), (KeyCode::Other(0xFFE1), None));

        let files = vec![PathBuf::from("/tmp/hello world.txt"), PathBuf::from("/var/log/a.log")];
        assert_eq!(
            encode_uri_list(&files),
            "file:///tmp/hello%20world.txt\r\nfile:///var/log/a.log\r\n"
        );
        assert_eq!(decode_uri_list(encode_uri_list(&files).as_bytes()), files);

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

    #[test]
    fn core_keymap_picks_level_group_caps_and_numlock() {
        let mods = KeyMods { num_lock: 0x10, level3: 0x80 };
        // German "q" key: q Q q Q @ Ω
        let q = [0x71, 0x51, 0x71, 0x51, 0x40, 0x7D9];
        assert_eq!(pick_keysym(&q, 0, mods), 0x71);
        assert_eq!(pick_keysym(&q, 1, mods), 0x51);
        assert_eq!(pick_keysym(&q, 2, mods), 0x51, "Caps Lock");
        assert_eq!(pick_keysym(&q, 3, mods), 0x71, "Shift cancels Caps Lock");
        assert_eq!(pick_keysym(&q, 0x80, mods), 0x40, "AltGr");
        // Single keysym: the core rules derive the uppercase form.
        assert_eq!(pick_keysym(&[0xE4], 1, mods), 0xC4);
        assert_eq!(pick_keysym(&[0x31, 0x21], 2, mods), 0x31, "Caps Lock leaves digits");
        // Second group (bits 13-14), with fallback to group 1 when it is empty.
        let ru = [0x61, 0x41, 0x6C6, 0x6E6];
        assert_eq!(pick_keysym(&ru, 1 << 13, mods), 0x6C6);
        assert_eq!(pick_keysym(&[0x61, 0x41], 1 << 13, mods), 0x61);
        // Keypad 7: Home without Num Lock, 7 with it, Home again with Shift.
        let kp7 = [0xFF95, 0xFFB7];
        assert_eq!(pick_keysym(&kp7, 0, mods), 0xFF95);
        assert_eq!(pick_keysym(&kp7, 0x10, mods), 0xFFB7);
        assert_eq!(pick_keysym(&kp7, 0x11, mods), 0xFF95);
        assert_eq!(pick_keysym(&[], 0, mods), 0);
    }

    #[test]
    fn click_counter_counts_double_and_triple_clicks() {
        let mut c = ClickCounter::default();
        let t = Instant::now();
        let role = SurfaceRole::HubWindow;
        let left = PointerButton::Left;
        assert_eq!(c.press(t, role, left, 10.0, 10.0), 1);
        assert_eq!(c.press(t + Duration::from_millis(200), role, left, 12.0, 11.0), 2);
        assert_eq!(c.press(t + Duration::from_millis(400), role, left, 12.0, 11.0), 3);
        assert_eq!(c.press(t + Duration::from_millis(1000), role, left, 12.0, 11.0), 1, "too slow");
        assert_eq!(c.press(t + Duration::from_millis(1100), role, left, 30.0, 11.0), 1, "moved");
        assert_eq!(c.press(t + Duration::from_millis(1200), role, PointerButton::Right, 30.0, 11.0), 1);
    }

    #[test]
    fn file_picker_filters_become_glob_lists() {
        let options = FilePickerOptions {
            title: String::new(),
            allow_multiple: false,
            filters: vec![
                super::super::FileFilterSpec {
                    name: "Images".to_string(),
                    extensions: vec!["png".to_string(), ".jpg".to_string(), "*.gif".to_string()],
                },
                super::super::FileFilterSpec {
                    name: "Empty".to_string(),
                    extensions: Vec::new(),
                },
            ],
        };
        assert_eq!(
            picker_filters(&options),
            vec![
                ("Images".to_string(), "*.png *.jpg *.gif".to_string()),
                ("All files".to_string(), "*".to_string()),
            ]
        );
    }
}

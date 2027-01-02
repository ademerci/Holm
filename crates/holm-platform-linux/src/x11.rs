//! The X half of `platform-linux.md`: S.1 and S.2 (display check, extensions), T (the system events thread with its queue
//! and wake-up socket), W.1 to W.5 and W.7 (kinds, input shape, keyboard, front window, screens) and K.1 to K.6 (shortcut
//! with re-grab, Escape, media keys, Caps Lock, click watch, clipboard notice), K.7 and K.8 (`clip`) and W.8 (`present`).
//! What is not built is listed in `docs/findings-pkg-1-3-g1.md`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;
use holm_platform::{Button, Screen};
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::*;
use x11rb::protocol::{Event, randr, shape, xfixes, xinput, xkb};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::pure::{keys, screen};

mod clip;
mod dnd;
mod grab;
mod present;
pub use clip::DecodePng;
pub use present::Presented;

/// S.1: the X server cannot be reached, or `libX11.so.6` (which `winit` needs) is missing.
#[derive(Debug, PartialEq, Eq)]
pub struct NoXServer;

/// S.1: opens and closes an X connection, then loads `libX11.so.6` once. `display` is `DISPLAY`'s value; `None` reads it.
pub fn check_display(display: Option<&str>) -> Result<(), NoXServer> {
    let name = match display {
        Some(d) => d.to_owned(),
        None => std::env::var("DISPLAY").map_err(|_| NoXServer)?,
    };
    if name.is_empty() {
        return Err(NoXServer);
    }
    drop(RustConnection::connect(Some(&name)).map_err(|_| NoXServer)?);
    // SAFETY: libX11 runs no code at load that depends on our state; it stays loaded for winit.
    let lib = unsafe { libloading::Library::new("libX11.so.6") }.map_err(|_| NoXServer)?;
    std::mem::forget(lib);
    Ok(())
}

/// What S.2 found on the server.
#[derive(Clone, Copy, Debug, Default)]
pub struct Found {
    pub shape: bool,
    pub xfixes: bool,
    pub xkb: bool,
    pub xinput2: bool,
    pub shm: bool,
    /// MIT-SHM 1.2: `ShmAttachFd` (W.8).
    pub shm_fd: bool,
    pub randr: bool,
    pub composite: bool,
    pub compositor: bool,
    pub active_window: bool,
    /// RandR 1.5: monitors (W.7).
    pub monitors: bool,
}

struct Atoms {
    state: Atom,
    above: Atom,
    sticky: Atom,
    skip_taskbar: Atom,
    skip_pager: Atom,
    fullscreen: Atom,
    window_type: Atom,
    dock: Atom,
    user_time: Atom,
    active: Atom,
    clipboard: Atom,
    workarea: Atom,
    desktop: Atom,
    pid: Atom,
    max_h: Atom,
    max_v: Atom,
    hidden: Atom,
    type_desktop: Atom,
    caps_lock: Atom,
}

#[derive(Default)]
struct Grab {
    code: u8,
    mods: u16,
    /// K.2: the keysym, so a layout change grabs it again at its new keycode.
    sym: u32,
}

#[derive(Default)]
struct State {
    /// X id -> Holm's id and kind (W.1).
    windows: HashMap<Window, (WindowId, WindowKind)>,
    /// `Create` effects waiting for their handle.
    pending: HashMap<WindowId, OpId>,
    /// An unmap or destroy Holm asked for, so its notify sends no `WindowLost`.
    expected: HashSet<Window>,
    hot_key: Option<Grab>,
    escape: Option<Grab>,
    media: Vec<(MediaKey, Grab)>,
    last_release: Option<u32>,
    /// W.4: the window that had the keyboard before, and the window that holds it now.
    earlier: Option<Window>,
    held: Option<Window>,
    clicks: bool,
    /// W.4: the window waiting for `FocusIn` and the end of its 500 ms.
    grant: Option<(Window, Instant)>,
    /// W.3: the notch's last input rectangle, window-relative (K.5 `in_holm`).
    hit: Option<(Window, Rect)>,
    /// K.3: the set last taken, grabbed again after a layout change.
    media_set: KeySet,
    /// K.2: the active XKB group last seen.
    group: u8,
    /// K.4: while the topic is wanted, the indicator's bit and last state.
    caps: Option<(u8, bool)>,
    /// K.6: `Want(Clipboard)`.
    clip_watch: bool,
    /// K.8: the content Holm owns, the `seq` its own notice carries, `INCR` answers on their way.
    own: Option<clip::Own>,
    own_notice: Option<u64>,
    out: Vec<clip::Out>,
    /// W.8: each Holm window's size from its last `ConfigureNotify`.
    sizes: HashMap<Window, (u16, u16)>,
    /// W.5: `Want(Front)`, the watched front window and the last value sent.
    front_on: bool,
    watched: Option<Window>,
    front_last: Option<PlatformEvent>,
    /// W.7: screens were asked for once (the first `Want(Front, true)`); the last list.
    screens_on: bool,
    screens: Vec<Screen>,
    /// K.9: the drag over the notch; K.10: the `text/uri-list` of Holm's drag out, and Escape pressed during it.
    drag_in: Option<dnd::In>,
    drag_out: Option<Arc<Vec<u8>>>,
    drag_cancel: bool,
}

type Job = Box<dyn FnOnce(&X) + Send>;

/// The backend's one X connection and what was asked for (*State*). It belongs to the backend value, not to a thread.
pub struct X {
    conn: RustConnection,
    root: Window,
    pub found: Found,
    atoms: Atoms,
    send: EventSender,
    state: Mutex<State>,
    queue: Mutex<VecDeque<Job>>,
    wake_w: UnixStream,
    wake_r: Mutex<Option<UnixStream>>,
    ended: AtomicBool,
    /// K.6: the clipboard counter; it belongs to the backend value, so a restarted thread goes on from it.
    pub seq: AtomicU64,
    /// K.7, K.8: Holm's own hidden window, requestor and owner of the clipboard.
    hidden: Window,
    clip: clip::Atoms,
    dnd: dnd::Atoms,
    decode_png: Mutex<Option<DecodePng>>,
    /// W.8: one presenter per window; used by the main thread.
    pres: Mutex<HashMap<WindowId, present::Pres>>,
    /// Tests: present with `PutImage` as without MIT-SHM.
    pub(crate) shm_off: AtomicBool,
}

fn atom(c: &RustConnection, name: &str) -> Option<Atom> {
    Some(
        c.intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

fn has(c: &RustConnection, name: &str) -> bool {
    c.query_extension(name.as_bytes())
        .ok()
        .and_then(|r| r.reply().ok())
        .is_some_and(|r| r.present)
}

impl X {
    /// Opens the backend's own connection and runs S.2. `None` when the server cannot be reached.
    pub fn open(display: Option<&str>, send: EventSender) -> Option<Arc<X>> {
        let (conn, screen) = RustConnection::connect(display).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let mut f = Found {
            shape: has(&conn, shape::X11_EXTENSION_NAME),
            xfixes: has(&conn, x11rb::protocol::xfixes::X11_EXTENSION_NAME),
            xkb: has(&conn, xkb::X11_EXTENSION_NAME),
            xinput2: has(&conn, xinput::X11_EXTENSION_NAME),
            shm: has(&conn, x11rb::protocol::shm::X11_EXTENSION_NAME),
            randr: has(&conn, x11rb::protocol::randr::X11_EXTENSION_NAME),
            composite: has(&conn, x11rb::protocol::composite::X11_EXTENSION_NAME),
            ..Found::default()
        };
        // XInput must say version 2 before raw events (S.2); XKB is asked for 1.0 once (K.2).
        if f.xinput2 {
            f.xinput2 = xinput::xi_query_version(&conn, 2, 0)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| r.major_version >= 2);
        }
        if f.xkb {
            f.xkb = xkb::use_extension(&conn, 1, 0)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| r.supported);
        }
        if f.shm {
            f.shm_fd = x11rb::protocol::shm::query_version(&conn)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| (r.major_version, r.minor_version) >= (1, 2));
        }
        if f.randr {
            f.monitors = randr::query_version(&conn, 1, 5)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|r| (r.major_version, r.minor_version) >= (1, 5));
        }
        // K.2 and K.4: the group part of StateNotify and IndicatorStateNotify. An XKB client gets no core MappingNotify
        // for a new keymap (Xvfb, `setxkbmap`), so K.2's MappingNotify is also read as XKB MapNotify (key symbols) and
        // NewKeyboardNotify (keycodes).
        if f.xkb {
            let aux = xkb::SelectEventsAux::new()
                .new_keyboard_notify(xkb::SelectEventsAuxNewKeyboardNotify {
                    affect_new_keyboard: xkb::NKNDetail::KEYCODES,
                    new_keyboard_details: xkb::NKNDetail::KEYCODES,
                })
                .state_notify(xkb::SelectEventsAuxStateNotify {
                    affect_state: xkb::StatePart::GROUP_STATE,
                    state_details: xkb::StatePart::GROUP_STATE,
                })
                .indicator_state_notify(xkb::SelectEventsAuxIndicatorStateNotify {
                    affect_indicator_state: u32::MAX,
                    indicator_state_details: u32::MAX,
                });
            let _ = xkb::select_events(
                &conn,
                xkb::ID::USE_CORE_KBD.into(),
                xkb::EventType::from(0u16),
                xkb::EventType::MAP_NOTIFY,
                xkb::MapPart::KEY_SYMS,
                xkb::MapPart::KEY_SYMS,
                &aux,
            );
        }
        let cm = atom(&conn, &format!("_NET_WM_CM_S{screen}"))?;
        f.compositor = conn
            .get_selection_owner(cm)
            .ok()
            .and_then(|r| r.reply().ok())
            .is_some_and(|r| r.owner != x11rb::NONE);
        let atoms = Atoms {
            state: atom(&conn, "_NET_WM_STATE")?,
            above: atom(&conn, "_NET_WM_STATE_ABOVE")?,
            sticky: atom(&conn, "_NET_WM_STATE_STICKY")?,
            skip_taskbar: atom(&conn, "_NET_WM_STATE_SKIP_TASKBAR")?,
            skip_pager: atom(&conn, "_NET_WM_STATE_SKIP_PAGER")?,
            fullscreen: atom(&conn, "_NET_WM_STATE_FULLSCREEN")?,
            window_type: atom(&conn, "_NET_WM_WINDOW_TYPE")?,
            dock: atom(&conn, "_NET_WM_WINDOW_TYPE_DOCK")?,
            user_time: atom(&conn, "_NET_WM_USER_TIME")?,
            active: atom(&conn, "_NET_ACTIVE_WINDOW")?,
            clipboard: atom(&conn, "CLIPBOARD")?,
            workarea: atom(&conn, "_NET_WORKAREA")?,
            desktop: atom(&conn, "_NET_CURRENT_DESKTOP")?,
            pid: atom(&conn, "_NET_WM_PID")?,
            max_h: atom(&conn, "_NET_WM_STATE_MAXIMIZED_HORZ")?,
            max_v: atom(&conn, "_NET_WM_STATE_MAXIMIZED_VERT")?,
            hidden: atom(&conn, "_NET_WM_STATE_HIDDEN")?,
            type_desktop: atom(&conn, "_NET_WM_WINDOW_TYPE_DESKTOP")?,
            caps_lock: atom(&conn, "Caps Lock")?,
        };
        let supported = atom(&conn, "_NET_SUPPORTED")?;
        f.active_window = conn
            .get_property(false, root, supported, AtomEnum::ATOM, 0, 4096)
            .ok()
            .and_then(|r| r.reply().ok())
            .and_then(|r| r.value32().map(|mut v| v.any(|a| a == atoms.active)))
            .unwrap_or(false);
        let clip = clip::Atoms::new(&conn)?;
        let dnd = dnd::Atoms::new(&conn)?;
        let hidden = conn.generate_id().ok()?;
        conn.create_window(
            0,
            hidden,
            root,
            -1,
            -1,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .ok()?;
        let (wake_w, wake_r) = UnixStream::pair().ok()?;
        wake_r.set_nonblocking(true).ok()?;
        let x = Arc::new(X {
            conn,
            root,
            found: f,
            atoms,
            send,
            state: Mutex::new(State::default()),
            queue: Mutex::new(VecDeque::new()),
            wake_w,
            wake_r: Mutex::new(Some(wake_r)),
            ended: AtomicBool::new(false),
            seq: AtomicU64::new(0),
            hidden,
            clip,
            dnd,
            decode_png: Mutex::new(None),
            pres: Mutex::new(HashMap::new()),
            shm_off: AtomicBool::new(false),
        });
        // K.9: the proxy window of the notch's drops.
        x.dnd_mark(x.hidden);
        Some(x)
    }

    /// Puts a request on the system events thread's queue, followed by a byte on the wake-up socket (T).
    pub fn push(&self, job: impl FnOnce(&X) + Send + 'static) -> Done {
        self.queue.lock().unwrap().push_back(Box::new(job));
        self.wake();
        Ok(Some(WorkerId::SystemEvents))
    }

    /// Another thread that waited for a reply wakes the events thread, so queued events are not left lying (T).
    pub fn wake(&self) {
        use std::io::Write;
        let _ = (&self.wake_w).write(&[1]);
    }

    /// Starts the system events thread with `Threads::spawn` (T); also the restart of a dead one.
    pub fn spawn(self: &Arc<Self>, threads: &dyn Threads) {
        let x = Arc::clone(self);
        threads.spawn(
            WorkerId::SystemEvents,
            256 * 1024,
            Box::new(move || x.run()),
        );
    }

    /// `Ending`: grabs released, the thread ends.
    pub fn end(&self) {
        self.release_all();
        let _ = self.conn.flush();
        self.ended.store(true, Ordering::SeqCst);
        self.wake();
    }

    fn log(&self, what: &'static str, number: i64) {
        (self.send)(PlatformEvent::Log {
            area: "x11",
            what,
            number,
        });
    }

    fn run(&self) {
        // The wake-up socket's reading end moves with the thread; a restarted thread takes it back from the dead one.
        let Some(wake) = self.wake_r.lock().unwrap().take() else {
            return;
        };
        struct Back<'a>(&'a X, Option<UnixStream>);
        impl Drop for Back<'_> {
            fn drop(&mut self) {
                *self.0.wake_r.lock().unwrap() = self.1.take();
            }
        }
        let back = Back(self, Some(wake));
        let wake = back.1.as_ref().unwrap();
        // A new thread takes the grabs and selections again (T, a dead thread).
        self.regrab();
        let xfd = self.conn.stream().as_raw_fd();
        loop {
            while let Some(job) = self.queue.lock().unwrap().pop_front() {
                job(self);
            }
            loop {
                match self.conn.poll_for_event() {
                    Ok(Some(e)) => self.event(e),
                    Ok(None) => break,
                    Err(_) => {
                        // W: the X connection is lost while running.
                        (self.send)(PlatformEvent::SessionEnding);
                        return;
                    }
                }
            }
            if self.ended.load(Ordering::SeqCst) {
                return;
            }
            if self.conn.flush().is_err() {
                (self.send)(PlatformEvent::SessionEnding);
                return;
            }
            let mut fds = [
                libc::pollfd {
                    fd: xfd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // No timer at rest: the thread sleeps until X or a request wakes it (0 wake-ups at rest); only a
            // `TakeKeyboard` waiting for its `FocusIn` bounds the sleep (W.4).
            let t = self
                .grant_timeout()
                .map_or(-1, |d| d.as_millis() as i32 + 1);
            unsafe { libc::poll(fds.as_mut_ptr(), 2, t) };
            self.grant_timeout();
            let mut buf = [0u8; 64];
            while matches!((&*wake).read(&mut buf), Ok(n) if n > 0) {}
        }
    }

    fn event(&self, e: Event) {
        let send = &self.send;
        let mut s = self.state.lock().unwrap();
        match e {
            Event::KeyRelease(k) => s.last_release = Some(k.time),
            Event::KeyPress(k) => {
                let hit = |g: &Option<Grab>| g.as_ref().is_some_and(|g| g.code == k.detail);
                let repeat = keys::is_repeat(s.last_release, k.time);
                if hit(&s.hot_key) {
                    if !repeat {
                        send(PlatformEvent::HotKeyPressed);
                    }
                } else if hit(&s.escape) {
                    // K.10: Escape during Holm's drag out cancels it and sends no `EscapePressed`.
                    if s.drag_out.is_some() {
                        s.drag_cancel = true;
                    } else {
                        send(PlatformEvent::EscapePressed);
                    }
                } else if let Some((key, _)) = s.media.iter().find(|(_, g)| g.code == k.detail) {
                    send(PlatformEvent::MediaKey(*key, repeat));
                }
            }
            Event::FocusIn(f) => {
                if s.held == Some(f.event)
                    && s.grant.is_some_and(|(w, _)| w == f.event)
                    && let Some((id, _)) = s.windows.get(&f.event)
                {
                    let id = *id;
                    s.grant = None;
                    send(PlatformEvent::KeyboardGranted(id, true));
                }
            }
            Event::FocusOut(f) => {
                let counts = matches!(f.mode, NotifyMode::NORMAL | NotifyMode::WHILE_GRABBED)
                    && !matches!(f.detail, NotifyDetail::INFERIOR | NotifyDetail::POINTER);
                if counts && s.held == Some(f.event) {
                    s.held = None;
                    if let Some((id, _)) = s.windows.get(&f.event) {
                        send(PlatformEvent::KeyboardGone(*id));
                    }
                }
            }
            Event::UnmapNotify(u) => {
                let expected = s.expected.remove(&u.window);
                if let Some((id, kind)) = s.windows.get(&u.window) {
                    if !expected && *kind == WindowKind::Overlay {
                        send(PlatformEvent::WindowLost(*id));
                    } else if *id != WindowId::Notch {
                        send(PlatformEvent::WindowBounds(*id, None));
                    }
                }
            }
            Event::DestroyNotify(d) => {
                let expected = s.expected.remove(&d.window);
                if s.watched == Some(d.window) {
                    s.watched = None;
                }
                if let Some((id, _)) = s.windows.remove(&d.window)
                    && !expected
                {
                    send(PlatformEvent::WindowLost(id));
                }
            }
            Event::ConfigureNotify(c) => {
                let holm = s.windows.get(&c.window).map(|v| v.0);
                if holm.is_some() {
                    s.sizes.insert(c.window, (c.width, c.height));
                }
                if let Some(id) = holm
                    && id != WindowId::Notch
                {
                    let r = Rect {
                        x: c.x.into(),
                        y: c.y.into(),
                        width: c.width.into(),
                        height: c.height.into(),
                    };
                    send(PlatformEvent::WindowBounds(id, Some(r)));
                }
                // W.5: the front window changed size or place, or the notch moved.
                if s.front_on && (s.watched == Some(c.window) || holm == Some(WindowId::Notch)) {
                    drop(s);
                    self.front();
                }
            }
            Event::PropertyNotify(pn)
                if pn.state == Property::DELETE && clip::sending(&s.out, pn.window, pn.atom) =>
            {
                // K.8: a requestor took an `INCR` piece.
                drop(s);
                self.next_piece(pn.window, pn.atom);
            }
            Event::SelectionRequest(r)
                if r.owner == self.hidden && r.selection == self.atoms.clipboard =>
            {
                drop(s);
                self.serve(&r);
            }
            Event::SelectionRequest(r)
                if r.owner == self.hidden && r.selection == self.dnd.selection =>
            {
                drop(s);
                self.serve_drag(&r);
            }
            Event::ClientMessage(m) if self.dnd.is_drop_in(m.type_) => {
                drop(s);
                self.drop_in(&m);
            }
            Event::SelectionClear(c)
                if c.owner == self.hidden && c.selection == self.atoms.clipboard =>
            {
                drop(s);
                self.lost();
            }
            Event::PropertyNotify(pn) => {
                let a = &self.atoms;
                if pn.window == self.root {
                    if pn.atom == a.active && s.front_on {
                        drop(s);
                        self.follow_active();
                    } else if s.screens_on
                        && (pn.atom == u32::from(AtomEnum::RESOURCE_MANAGER)
                            || pn.atom == a.workarea)
                    {
                        drop(s);
                        self.screens_changed();
                    }
                } else if pn.atom == a.state
                    && let Some(&(id, WindowKind::Normal)) = s.windows.get(&pn.window)
                {
                    // W.1: minimized and maximized of a `Normal` window.
                    drop(s);
                    let st = self.prop32(pn.window, a.state, AtomEnum::ATOM, 32);
                    send(PlatformEvent::WindowState {
                        window: id,
                        minimized: st.contains(&a.hidden),
                        maximized: st.contains(&a.max_h) && st.contains(&a.max_v),
                    });
                } else if s.front_on && s.watched == Some(pn.window) && pn.atom == a.state {
                    drop(s);
                    self.front();
                }
            }
            Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) if s.screens_on => {
                drop(s);
                self.screens_changed();
            }
            Event::XkbMapNotify(_) | Event::XkbNewKeyboardNotify(_) => {
                drop(s);
                self.layout_changed();
            }
            Event::MappingNotify(m) if m.request == Mapping::KEYBOARD => {
                drop(s);
                self.layout_changed();
            }
            Event::XkbStateNotify(n) => {
                let g = u8::from(n.group);
                if g != s.group {
                    s.group = g;
                    drop(s);
                    self.layout_changed();
                }
            }
            Event::XkbIndicatorStateNotify(n) => {
                // K.4: only a change of the Caps Lock bit; Num Lock and others send nothing.
                if let Some((bit, last)) = s.caps {
                    let on = n.state >> bit & 1 == 1;
                    if on != last {
                        s.caps = Some((bit, on));
                        send(PlatformEvent::CapsLock(on));
                    }
                }
            }
            Event::XfixesSelectionNotify(n)
                if n.selection == self.atoms.clipboard && s.clip_watch =>
            {
                // K.6: Holm's own write raised `seq` itself; its notice carries that `seq`.
                let own = (n.owner == self.hidden)
                    .then(|| s.own_notice.take())
                    .flatten();
                let seq = own.unwrap_or_else(|| self.seq.fetch_add(1, Ordering::SeqCst) + 1);
                send(PlatformEvent::ClipboardChanged { seq, owner: None });
            }
            Event::XinputRawButtonPress(b) if s.clicks => {
                // K.5: only buttons 1 and 3; the wheel and the middle button do not count.
                let button = match b.detail {
                    1 => Button::Left,
                    3 => Button::Right,
                    _ => return,
                };
                drop(s);
                if let Some(e) = self.press(button) {
                    send(e);
                }
            }
            _ => {}
        }
    }

    /// K.5: the pointer place and whether a Holm window is under it, followed from the root down.
    fn press(&self, button: Button) -> Option<PlatformEvent> {
        let c = &self.conn;
        let top = c.query_pointer(self.root).ok()?.reply().ok()?;
        let (x, y) = (i32::from(top.root_x), i32::from(top.root_y));
        let (windows, hit) = {
            let s = self.state.lock().unwrap();
            (s.windows.keys().copied().collect::<HashSet<_>>(), s.hit)
        };
        let mut in_holm = false;
        let mut w = top.child;
        while w != x11rb::NONE && !in_holm {
            in_holm = windows.contains(&w);
            w = c.query_pointer(w).ok()?.reply().ok()?.child;
        }
        if !in_holm && let Some((notch, r)) = hit {
            let p = c.query_pointer(notch).ok()?.reply().ok()?;
            let (px, py) = (i32::from(p.win_x), i32::from(p.win_y));
            in_holm = px >= r.x && px < r.x + r.width && py >= r.y && py < r.y + r.height;
        }
        Some(PlatformEvent::PointerPressed {
            button,
            x,
            y,
            in_holm,
        })
    }

    /// W.4: no `FocusIn` within 500 ms answers `KeyboardGranted(false)`. Returns the time left to wait, if any.
    fn grant_timeout(&self) -> Option<Duration> {
        let mut s = self.state.lock().unwrap();
        let (w, end) = s.grant?;
        let left = end.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        s.grant = None;
        s.held = None;
        if let Some((id, _)) = s.windows.get(&w) {
            (self.send)(PlatformEvent::KeyboardGranted(*id, false));
        }
        None
    }

    // --- W.1 to W.4 ---

    /// W.1: the program hands the X id of a window it made; sets the kind's properties before the first map, selects
    /// the events and makes one round trip. Answers a waiting `Create` with `WindowCreated`.
    pub fn adopt(&self, xid: Window, id: WindowId, kind: WindowKind) {
        let start = Instant::now();
        // winit made the window on its own connection: wait until this one sees it (every 10 ms, at most 100 ms).
        let seen = loop {
            match self.conn.get_window_attributes(xid).map(|c| c.reply()) {
                Ok(Ok(_)) => break true,
                Ok(Err(ReplyError::X11Error(_)))
                    if start.elapsed() < Duration::from_millis(100) =>
                {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => break false,
            }
        };
        let op = self.state.lock().unwrap().pending.remove(&id);
        if !seen {
            if let Some(op) = op {
                (self.send)(PlatformEvent::WindowCreated(
                    op,
                    id,
                    Err("window not found"),
                ));
            }
            return;
        }
        let a = &self.atoms;
        let c = &self.conn;
        let r: Result<(), x11rb::errors::ConnectionError> = (|| {
            match kind {
                WindowKind::Overlay | WindowKind::Badge => {
                    c.change_property32(
                        PropMode::REPLACE,
                        xid,
                        a.window_type,
                        AtomEnum::ATOM,
                        &[a.dock],
                    )?;
                    // WM_HINTS: flags InputHint, input false.
                    c.change_property32(
                        PropMode::REPLACE,
                        xid,
                        AtomEnum::WM_HINTS,
                        AtomEnum::WM_HINTS,
                        &[1, 0, 0, 0, 0, 0, 0, 0, 0],
                    )?;
                    c.change_property32(
                        PropMode::REPLACE,
                        xid,
                        a.user_time,
                        AtomEnum::CARDINAL,
                        &[0],
                    )?;
                }
                WindowKind::Picker => {
                    c.change_property32(
                        PropMode::REPLACE,
                        xid,
                        a.state,
                        AtomEnum::ATOM,
                        &[a.fullscreen, a.above, a.skip_taskbar],
                    )?;
                }
                _ => {}
            }
            let mask =
                EventMask::STRUCTURE_NOTIFY | EventMask::FOCUS_CHANGE | EventMask::PROPERTY_CHANGE;
            c.change_window_attributes(xid, &ChangeWindowAttributesAux::new().event_mask(mask))?;
            Ok(())
        })();
        // One round trip, so a map that follows sees the properties.
        let ok = r.is_ok()
            && c.get_input_focus()
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some();
        if ok {
            let size = c.get_geometry(xid).ok().and_then(|r| r.reply().ok());
            if id == WindowId::Notch {
                self.dnd_mark(xid);
            }
            let mut s = self.state.lock().unwrap();
            s.windows.insert(xid, (id, kind));
            if let Some(g) = size {
                s.sizes.insert(xid, (g.width, g.height));
            }
        }
        if let Some(op) = op {
            let r = if ok { Ok(()) } else { Err("x error") };
            (self.send)(PlatformEvent::WindowCreated(op, id, r));
        }
    }

    pub fn expect_create(&self, op: OpId, id: WindowId) {
        self.state.lock().unwrap().pending.insert(id, op);
    }

    /// The X id of a Holm window, for the portal's `parent_window` (K.11).
    pub fn window_xid(&self, id: WindowId) -> Option<u32> {
        self.xid(id).map(|(w, _)| w)
    }

    fn xid(&self, id: WindowId) -> Option<(Window, WindowKind)> {
        let s = self.state.lock().unwrap();
        s.windows
            .iter()
            .find(|(_, (w, _))| *w == id)
            .map(|(x, (_, k))| (*x, *k))
    }

    pub fn forget(&self, id: WindowId) {
        let mut s = self.state.lock().unwrap();
        if let Some((x, _)) = s
            .windows
            .iter()
            .find(|(_, (w, _))| *w == id)
            .map(|(x, v)| (*x, *v))
        {
            s.windows.remove(&x);
            s.sizes.remove(&x);
            s.expected.insert(x);
        }
        drop(s);
        self.drop_presenter(id);
    }

    /// W.2: four `_NET_WM_STATE` add messages to the root window.
    pub fn assert_kinds(&self, id: WindowId) {
        let Some((xid, WindowKind::Overlay | WindowKind::Badge)) = self.xid(id) else {
            return;
        };
        let a = &self.atoms;
        for s in [a.above, a.sticky, a.skip_taskbar, a.skip_pager] {
            let ev = ClientMessageEvent::new(32, xid, a.state, [1, s, 0, 1, 0]);
            let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            let _ = self.conn.send_event(false, self.root, mask, ev);
        }
    }

    pub fn reassert_all(&self) {
        let ids: Vec<WindowId> = self
            .state
            .lock()
            .unwrap()
            .windows
            .values()
            .map(|v| v.0)
            .collect();
        ids.into_iter().for_each(|id| self.assert_kinds(id));
    }

    /// `Show`: the kinds, then the map; a notch window without a successful present yet is mapped inside its first
    /// present (W.8).
    pub fn show(&self, id: WindowId) {
        self.assert_kinds(id);
        if let Some((x, kind)) = self.xid(id) {
            if matches!(kind, WindowKind::Overlay | WindowKind::Badge) {
                let mut all = self.pres.lock().unwrap();
                let p = all.entry(id).or_default();
                if !p.done_once {
                    p.show_pending = true;
                    return;
                }
            }
            let _ = self.conn.map_window(x);
        }
    }

    /// W.8: the box size of a `Place`, kept at once so the present that follows compares with it.
    pub fn note_place(&self, id: WindowId, r: Rect) {
        let size = (r.width.max(1) as u16, r.height.max(1) as u16);
        self.pres.lock().unwrap().entry(id).or_default().placed = Some(size);
    }

    pub fn hide(&self, id: WindowId) {
        if let Some(p) = self.pres.lock().unwrap().get_mut(&id) {
            p.show_pending = false;
        }
        if let Some((x, _)) = self.xid(id) {
            self.state.lock().unwrap().expected.insert(x);
            let _ = self.conn.unmap_window(x);
        }
    }

    pub fn place(&self, id: WindowId, r: Rect) {
        if let Some((x, _)) = self.xid(id) {
            let aux = ConfigureWindowAux::new()
                .x(r.x)
                .y(r.y)
                .width(r.width.max(1) as u32)
                .height(r.height.max(1) as u32);
            let _ = self.conn.configure_window(x, &aux);
        }
    }

    /// W.3: one input rectangle in device pixels. An empty one is refused and the old shape stays.
    pub fn set_hit_rect(&self, id: WindowId, r: Rect) {
        let Some((x, _)) = self.xid(id) else { return };
        let refuse = || (self.send)(PlatformEvent::HitAreaSet(id, false));
        if r.width <= 0 || r.height <= 0 || !self.found.shape {
            return refuse();
        }
        let (Ok(w), Ok(h), Ok(rx), Ok(ry)) = (
            u16::try_from(r.width),
            u16::try_from(r.height),
            i16::try_from(r.x),
            i16::try_from(r.y),
        ) else {
            return refuse();
        };
        let rect = Rectangle {
            x: rx,
            y: ry,
            width: w,
            height: h,
        };
        let done = shape::rectangles(
            &self.conn,
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            x,
            0,
            0,
            &[rect],
        )
        .ok()
        .and_then(|c| c.check().ok());
        if done.is_some() {
            if id == WindowId::Notch {
                self.state.lock().unwrap().hit = Some((x, r));
            }
            (self.send)(PlatformEvent::HitAreaSet(id, true));
        } else {
            refuse();
        }
    }

    /// W.4 `TakeKeyboard`: keeps the window that had the focus, asks the window manager, then sets the focus.
    pub fn take_keyboard(&self, id: WindowId) {
        let Some((x, _)) = self.xid(id) else { return };
        let earlier = self
            .conn
            .get_input_focus()
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| r.focus);
        {
            let mut s = self.state.lock().unwrap();
            s.earlier = earlier.filter(|&w| w != x && w > 1);
            s.held = Some(x);
            s.grant = Some((x, Instant::now() + Duration::from_millis(500)));
        }
        let ev = ClientMessageEvent::new(32, x, self.atoms.active, [2, 0, 0, 0, 0]);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let _ = self.conn.send_event(false, self.root, mask, ev);
        let _ = self
            .conn
            .set_input_focus(InputFocus::PARENT, x, x11rb::CURRENT_TIME);
    }

    /// W.4 `GiveKeyboard`: only if the notch still has the focus, back to the earlier window if it still exists.
    pub fn give_keyboard(&self, id: WindowId) {
        let Some((x, _)) = self.xid(id) else { return };
        let now = self
            .conn
            .get_input_focus()
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| r.focus);
        let earlier = {
            let mut s = self.state.lock().unwrap();
            s.held = None;
            s.earlier.take()
        };
        if now != Some(x) {
            return;
        }
        if let Some(e) = earlier {
            let alive = self
                .conn
                .get_window_attributes(e)
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some();
            if alive {
                let _ = self
                    .conn
                    .set_input_focus(InputFocus::PARENT, e, x11rb::CURRENT_TIME);
            }
        }
    }

    /// `pointer_x()`: `QueryPointer` on the root window.
    pub fn pointer_x(&self) -> Option<i32> {
        let r = self.conn.query_pointer(self.root).ok()?.reply().ok();
        self.wake();
        Some(r?.root_x.into())
    }

    // --- K.1 to K.3, K.5 ---

    fn num_lock(&self) -> u16 {
        let c = &self.conn;
        let (Some(m), Some(map)) = (
            c.get_modifier_mapping().ok().and_then(|r| r.reply().ok()),
            self.mapping(),
        ) else {
            return 0;
        };
        let per = m.keycodes_per_modifier() as usize;
        for (i, codes) in m.keycodes.chunks(per.max(1)).enumerate() {
            for &code in codes.iter().filter(|&&c| c != 0) {
                let at = (code as usize).wrapping_sub(map.2 as usize) * map.1;
                if map
                    .0
                    .get(at..at + map.1)
                    .is_some_and(|k| k.contains(&keys::NUM_LOCK))
                {
                    return 1 << i;
                }
            }
        }
        0
    }

    fn mapping(&self) -> Option<(Vec<u32>, usize, u8)> {
        let setup = self.conn.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let r = self
            .conn
            .get_keyboard_mapping(first, last - first + 1)
            .ok()?
            .reply()
            .ok()?;
        Some((r.keysyms, r.keysyms_per_keycode as usize, first))
    }

    fn keycode(&self, sym: u32) -> Option<u8> {
        let (syms, per, first) = self.mapping()?;
        let group = if self.found.xkb {
            xkb::get_state(&self.conn, xkb::ID::USE_CORE_KBD.into())
                .ok()
                .and_then(|r| r.reply().ok())
                .map_or(0, |s| u8::from(s.group) as usize)
        } else {
            0
        };
        keys::keycode(&syms, per, first, group, sym)
    }

    /// Grabs a key on the root window in every lock state, each checked on its own reply; one refused releases all.
    fn grab4(&self, code: u8, mods: u16) -> bool {
        let states = keys::lock_states(self.num_lock());
        let mut ok = true;
        for &l in &states {
            let r = self
                .conn
                .grab_key(
                    false,
                    self.root,
                    ModMask::from(mods | l),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .ok()
                .and_then(|c| c.check().ok());
            if r.is_none() {
                ok = false;
                break;
            }
        }
        if !ok {
            self.ungrab4(code, mods);
        }
        ok
    }

    fn ungrab4(&self, code: u8, mods: u16) {
        for l in keys::lock_states(self.num_lock()) {
            let _ = self
                .conn
                .ungrab_key(code, self.root, ModMask::from(mods | l));
        }
    }

    fn grab_sym(&self, mods: u16, sym: u32) -> Option<Grab> {
        let code = self.keycode(sym)?;
        self.grab4(code, mods).then_some(Grab { code, mods, sym })
    }

    /// K.1: releases a held shortcut, then grabs the new one; answers `HotKeyResult`.
    pub fn register_hot_key(&self, op: OpId, combo: &HotKeyCombo) {
        self.unregister_hot_key();
        let g = keys::combo(combo).and_then(|(m, s)| self.grab_sym(m, s));
        let ok = g.is_some();
        self.state.lock().unwrap().hot_key = g;
        (self.send)(PlatformEvent::HotKeyResult(op, ok));
    }

    pub fn unregister_hot_key(&self) {
        let old = self.state.lock().unwrap().hot_key.take();
        if let Some(g) = old {
            self.ungrab4(g.code, g.mods);
        }
    }

    /// K.3: Escape in the four lock states, without taking the focus. A refused grab is logged.
    pub fn grab_escape(&self, on: bool) {
        let old = self.state.lock().unwrap().escape.take();
        if let Some(g) = old {
            self.ungrab4(g.code, g.mods);
        }
        if on {
            let g = self.grab_sym(0, keys::ESCAPE);
            if g.is_none() {
                self.log("escape grab refused", 0);
            }
            self.state.lock().unwrap().escape = g;
        }
    }

    /// K.3 `TakeKeys(set)`: each key on its own, all four lock states or none; sends `MediaKeysHeld(n)`.
    pub fn take_keys(&self, set: KeySet) {
        let old = {
            let mut s = self.state.lock().unwrap();
            s.media_set = set;
            std::mem::take(&mut s.media)
        };
        for (_, g) in old {
            self.ungrab4(g.code, g.mods);
        }
        if set.0 == 0 {
            return;
        }
        let held: Vec<(MediaKey, Grab)> = keys::MEDIA
            .iter()
            .filter(|(k, _)| set.has(*k))
            .filter_map(|&(k, sym)| self.grab_sym(0, sym).map(|g| (k, g)))
            .collect();
        let n = held.len() as u8;
        self.state.lock().unwrap().media = held;
        (self.send)(PlatformEvent::MediaKeysHeld(n));
    }

    /// K.5: XInput 2 raw presses on the root window while on; off removes the selection.
    pub fn watch_clicks(&self, on: bool) {
        self.state.lock().unwrap().clicks = on;
        if !self.found.xinput2 {
            return;
        }
        let mask = if on {
            xinput::XIEventMask::RAW_BUTTON_PRESS
        } else {
            xinput::XIEventMask::from(0u32)
        };
        let m = xinput::EventMask {
            deviceid: 1, // all master devices
            mask: vec![mask],
        };
        let _ = xinput::xi_select_events(&self.conn, self.root, &[m]);
    }

    /// K.2: after `MappingNotify` or a change of the active group, the shortcut, Escape and the media keys are released
    /// and grabbed again at the new keycodes of their keysyms. A shortcut whose new place is taken sends `HotKeyLost`.
    fn layout_changed(&self) {
        let (hot, esc, set) = {
            let mut s = self.state.lock().unwrap();
            (s.hot_key.take(), s.escape.take(), s.media_set)
        };
        if let Some(g) = hot {
            self.ungrab4(g.code, g.mods);
            let new = self.grab_sym(g.mods, g.sym);
            if new.is_none() {
                (self.send)(PlatformEvent::HotKeyLost);
            }
            self.state.lock().unwrap().hot_key = new;
        }
        if let Some(g) = esc {
            self.ungrab4(g.code, g.mods);
            self.grab_escape(true);
        }
        if set.0 != 0 {
            self.take_keys(set);
        }
    }

    /// K.4 `Want(CapsLock)`: reads the indicator named `Caps Lock` without sending it; later changes of its bit send.
    pub fn want_caps(&self, on: bool) {
        let now = on
            .then(|| {
                let r = xkb::get_named_indicator(
                    &self.conn,
                    xkb::ID::USE_CORE_KBD.into(),
                    xkb::LedClass::DFLT_XI_CLASS,
                    xkb::ID::DFLT_XI_ID,
                    self.atoms.caps_lock,
                )
                .ok()?
                .reply()
                .ok()?;
                (r.found && r.ndx < 32).then_some((r.ndx, r.on))
            })
            .flatten();
        self.state.lock().unwrap().caps = now;
    }

    /// `decode_png` given to `start` by the program (`crates.md` rule 5).
    pub fn set_decode_png(&self, d: DecodePng) {
        *self.decode_png.lock().unwrap() = Some(d);
    }

    /// K.6 `Want(Clipboard)`: one XFixes selection for `CLIPBOARD` with set-owner; off removes it.
    pub fn watch_clipboard(&self, on: bool) {
        self.state.lock().unwrap().clip_watch = on;
        let mask = if on {
            xfixes::SelectionEventMask::SET_SELECTION_OWNER
        } else {
            xfixes::SelectionEventMask::from(0u8)
        };
        let _ = xfixes::query_version(&self.conn, 5, 0).map(|c| c.reply());
        let _ = xfixes::select_selection_input(&self.conn, self.root, self.atoms.clipboard, mask);
    }

    /// W.5 and W.7 `Want(Front)`: the first time also the screens and their events; the front window once.
    pub fn want_front(&self, on: bool) {
        let first = {
            let mut s = self.state.lock().unwrap();
            s.front_on = on;
            let first = on && !s.screens_on;
            s.screens_on |= on;
            first
        };
        if first {
            let mask = EventMask::PROPERTY_CHANGE;
            let _ = self.conn.change_window_attributes(
                self.root,
                &ChangeWindowAttributesAux::new().event_mask(mask),
            );
            if self.found.randr {
                let m = randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE;
                let _ = randr::select_input(&self.conn, self.root, m);
            }
            self.screens_changed();
        }
        if on {
            self.follow_active();
        } else {
            let old = {
                let mut s = self.state.lock().unwrap();
                s.front_last = None;
                s.watched.take()
            };
            if let Some(w) = old {
                let _ = self.conn.change_window_attributes(
                    w,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                );
            }
        }
    }

    fn prop32(&self, w: Window, prop: Atom, ty: impl Into<Atom>, len: u32) -> Vec<u32> {
        self.conn
            .get_property(false, w, prop, ty, 0, len)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    /// W.5: moves the watch from the old to the new front window, then computes once.
    fn follow_active(&self) {
        let active = self
            .prop32(self.root, self.atoms.active, AtomEnum::WINDOW, 1)
            .first()
            .copied()
            .filter(|&w| w != x11rb::NONE);
        let (old, holm) = {
            let s = self.state.lock().unwrap();
            (
                s.watched,
                active.is_some_and(|w| s.windows.contains_key(&w)),
            )
        };
        // A Holm window in front: the mask is not moved and the last value stays.
        if holm || old == active {
            if !holm {
                self.front();
            }
            return;
        }
        let aux = |m| ChangeWindowAttributesAux::new().event_mask(m);
        if let Some(w) = old {
            let _ = self
                .conn
                .change_window_attributes(w, &aux(EventMask::NO_EVENT));
        }
        if let Some(w) = active {
            let m = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
            let _ = self.conn.change_window_attributes(w, &aux(m));
        }
        self.state.lock().unwrap().watched = active;
        self.front();
    }

    fn root_rect(&self, w: Window) -> Option<Rect> {
        let g = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let t = self
            .conn
            .translate_coordinates(w, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some(Rect {
            x: t.dst_x.into(),
            y: t.dst_y.into(),
            width: g.width.into(),
            height: g.height.into(),
        })
    }

    /// W.5: computes the front window's value and sends it only when it changed.
    fn front(&self) {
        let a = &self.atoms;
        let (watched, notch, screens) = {
            let s = self.state.lock().unwrap();
            let notch = s
                .windows
                .iter()
                .find(|(_, v)| v.0 == WindowId::Notch)
                .map(|(x, _)| *x);
            let rects: Vec<Rect> = s
                .screens
                .iter()
                .map(|m| Rect {
                    x: m.x,
                    y: m.y,
                    width: m.width,
                    height: m.height,
                })
                .collect();
            (s.watched, notch, rects)
        };
        let nothing = PlatformEvent::FrontWindow {
            fullscreen: false,
            covers_notch: false,
            program: String::new(),
            maximized: false,
            on_notch_display: false,
        };
        let value = (|| {
            let w = watched?;
            let ty = self.prop32(w, a.window_type, AtomEnum::ATOM, 16);
            if ty.iter().any(|&t| t == a.dock || t == a.type_desktop) {
                return None;
            }
            let win = self.root_rect(w)?;
            let n = self.root_rect(notch?)?;
            let state = self.prop32(w, a.state, AtomEnum::ATOM, 32);
            let (fullscreen, maximized, on) =
                screen::front(&screens, n, win, state.contains(&a.fullscreen));
            if !on {
                return None;
            }
            let program = self
                .prop32(w, a.pid, AtomEnum::CARDINAL, 1)
                .first()
                .map_or_else(String::new, |pid| comm(*pid));
            Some(PlatformEvent::FrontWindow {
                fullscreen,
                covers_notch: false,
                program,
                maximized,
                on_notch_display: true,
            })
        })()
        .unwrap_or(nothing);
        let mut s = self.state.lock().unwrap();
        if s.front_last.as_ref() != Some(&value) {
            s.front_last = Some(value.clone());
            drop(s);
            (self.send)(value);
        }
    }

    /// W.7: the screens by RandR monitors, or one screen of the root window's size.
    pub(crate) fn screens(&self) -> Vec<Screen> {
        let c = &self.conn;
        let rm: Vec<u8> = c
            .get_property(
                false,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                1 << 16,
            )
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|r| r.value)
            .unwrap_or_default();
        let scaling = screen::scale(&String::from_utf8_lossy(&rm));
        let desk = self
            .prop32(self.root, self.atoms.desktop, AtomEnum::CARDINAL, 1)
            .first()
            .copied()
            .unwrap_or(0) as usize;
        let wa = self.prop32(self.root, self.atoms.workarea, AtomEnum::CARDINAL, 1024);
        let workarea = wa.get(desk * 4..desk * 4 + 4).map(|v| Rect {
            x: v[0] as i32,
            y: v[1] as i32,
            width: v[2] as i32,
            height: v[3] as i32,
        });
        let make = |id: String, name: Option<String>, r: Rect, primary, refresh_mhz| Screen {
            id: ScreenId(id),
            name,
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            work: screen::work(workarea, r),
            scaling,
            refresh_mhz,
            primary,
        };
        let monitors = self
            .found
            .monitors
            .then(|| randr::get_monitors(c, self.root, true).ok()?.reply().ok())
            .flatten()
            .map(|r| r.monitors)
            .unwrap_or_default();
        let modes = (!monitors.is_empty())
            .then(|| {
                randr::get_screen_resources_current(c, self.root)
                    .ok()?
                    .reply()
                    .ok()
            })
            .flatten()
            .map(|r| r.modes)
            .unwrap_or_default();
        let list: Vec<Screen> = monitors
            .iter()
            .map(|m| {
                let name = c
                    .get_atom_name(m.name)
                    .ok()
                    .and_then(|r| r.reply().ok())
                    .map(|r| String::from_utf8_lossy(&r.name).into_owned())
                    .unwrap_or_default();
                let refresh = (|| {
                    let out = randr::get_output_info(c, *m.outputs.first()?, 0)
                        .ok()?
                        .reply()
                        .ok()?;
                    let crtc = randr::get_crtc_info(c, out.crtc, 0).ok()?.reply().ok()?;
                    let mode = modes.iter().find(|md| md.id == crtc.mode)?;
                    screen::refresh_mhz(mode.dot_clock, mode.htotal, mode.vtotal)
                })();
                let r = Rect {
                    x: m.x.into(),
                    y: m.y.into(),
                    width: m.width.into(),
                    height: m.height.into(),
                };
                make(name.clone(), Some(name), r, m.primary, refresh)
            })
            .collect();
        if !list.is_empty() {
            return list;
        }
        let root = &c.setup().roots;
        let s = root.iter().find(|s| s.root == self.root);
        let r = Rect {
            x: 0,
            y: 0,
            width: s.map_or(0, |s| s.width_in_pixels.into()),
            height: s.map_or(0, |s| s.height_in_pixels.into()),
        };
        vec![make(
            "default".into(),
            Some("default".into()),
            r,
            true,
            None,
        )]
    }

    fn screens_changed(&self) {
        let list = self.screens();
        let front_on = {
            let mut s = self.state.lock().unwrap();
            s.screens = list.clone();
            s.front_on
        };
        (self.send)(PlatformEvent::ScreensChanged(list));
        if front_on {
            self.front();
        }
    }

    fn release_all(&self) {
        self.unregister_hot_key();
        self.grab_escape(false);
        self.take_keys(KeySet(0));
    }

    /// A restarted thread takes the grabs and the click watch again.
    fn regrab(&self) {
        let (hot, esc, media, clicks) = {
            let s = self.state.lock().unwrap();
            let codes = |g: &Option<Grab>| g.as_ref().map(|g| (g.code, g.mods));
            (
                codes(&s.hot_key),
                codes(&s.escape),
                s.media
                    .iter()
                    .map(|(_, g)| (g.code, g.mods))
                    .collect::<Vec<_>>(),
                s.clicks,
            )
        };
        for (c, m) in hot.into_iter().chain(esc).chain(media) {
            self.ungrab4(c, m);
            self.grab4(c, m);
        }
        if clicks {
            self.watch_clicks(true);
        }
        let (clip, caps) = {
            let s = self.state.lock().unwrap();
            (s.clip_watch, s.caps.is_some())
        };
        if clip {
            self.watch_clipboard(true);
        }
        if caps {
            self.want_caps(true);
        }
    }
}

/// W.5: `/proc/<pid>/comm`, read with a limit of 64 bytes.
fn comm(pid: u32) -> String {
    let mut buf = Vec::new();
    let _ = std::fs::File::open(format!("/proc/{pid}/comm"))
        .and_then(|f| f.take(64).read_to_end(&mut buf));
    String::from_utf8_lossy(&buf).trim_end().to_owned()
}

/// Kind-X tests: they run under `xvfb-run` in the Linux CI job (`gates.yml`), which sets `DISPLAY`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::LinuxPlatform;
    use std::sync::mpsc;

    struct Spawn;
    impl Threads for Spawn {
        fn spawn(&self, _: WorkerId, stack: usize, body: Box<dyn FnOnce() + Send>) {
            std::thread::Builder::new()
                .stack_size(stack)
                .spawn(body)
                .unwrap();
        }
        fn took(&self, _: OpId) {}
    }

    fn display() -> String {
        std::env::var("DISPLAY").expect("kind-X tests run under xvfb-run (gates.yml)")
    }

    fn start() -> (LinuxPlatform, mpsc::Receiver<PlatformEvent>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let send: EventSender = Arc::new(move |e| {
            let _ = tx.lock().unwrap().send(e);
        });
        (
            LinuxPlatform::start(send, Arc::new(Spawn), Some(&display())),
            rx,
        )
    }

    #[track_caller]
    fn wait(
        rx: &mpsc::Receiver<PlatformEvent>,
        f: impl Fn(&PlatformEvent) -> bool,
    ) -> PlatformEvent {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let e = rx.recv_timeout(left).expect("event within 5 s");
            if f(&e) {
                return e;
            }
        }
    }

    /// A second client with one window (the "other program").
    fn client() -> (RustConnection, Window, Window) {
        let (c, n) = RustConnection::connect(Some(&display())).unwrap();
        let s = &c.setup().roots[n];
        let (root, w) = (s.root, c.generate_id().unwrap());
        c.create_window(
            0,
            w,
            root,
            10,
            10,
            200,
            40,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &Default::default(),
        )
        .unwrap()
        .check()
        .unwrap();
        (c, root, w)
    }

    fn op(n: u64) -> OpId {
        OpId(n)
    }

    /// Tests that grab keys, press them or change the layout share the one Xvfb keyboard: one at a time.
    static KEYS: Mutex<()> = Mutex::new(());
    fn keys_lock() -> std::sync::MutexGuard<'static, ()> {
        KEYS.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `xdotool` or `setxkbmap` (installed by `gates.yml`, as the *Tests* table asks) on the test display.
    fn run(cmd: &str, args: &[&str]) {
        let ok = std::process::Command::new(cmd)
            .args(args)
            .env("DISPLAY", display())
            .status()
            .unwrap_or_else(|e| panic!("{cmd} runs (gates.yml installs it): {e}"))
            .success();
        assert!(ok, "{cmd} {args:?}");
        std::thread::sleep(Duration::from_millis(300));
    }

    /// No event matching `f` arrives within `d`.
    fn none_within(
        rx: &mpsc::Receiver<PlatformEvent>,
        d: Duration,
        f: impl Fn(&PlatformEvent) -> bool,
    ) {
        let end = Instant::now() + d;
        while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            assert!(!f(&e), "unexpected {e:?}");
        }
    }

    /// A second client's window at a place, with `_NET_WM_PID`.
    fn window_at(c: &RustConnection, root: Window, r: (i16, i16, u16, u16)) -> Window {
        let w = c.generate_id().unwrap();
        c.create_window(
            0,
            w,
            root,
            r.0,
            r.1,
            r.2,
            r.3,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &Default::default(),
        )
        .unwrap()
        .check()
        .unwrap();
        w
    }

    #[test]
    fn lnx_001_check_display() {
        assert_eq!(check_display(Some(&display())), Ok(()));
        assert_eq!(check_display(Some(":4711")), Err(NoXServer));
        assert_eq!(check_display(Some("")), Err(NoXServer));
    }

    #[test]
    fn lnx_003_kinds_set_before_map() {
        let (p, rx) = start();
        let (c, _, w) = client();
        assert_eq!(
            p.create(op(1), WindowId::Notch, WindowKind::Overlay),
            Ok(Some(WorkerId::SystemEvents))
        );
        p.adopt_window(w, WindowId::Notch, WindowKind::Overlay);
        let e = wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        assert_eq!(
            e,
            PlatformEvent::WindowCreated(op(1), WindowId::Notch, Ok(()))
        );
        let a = |n: &str| atom(&c, n).unwrap();
        let ty = c
            .get_property(false, w, a("_NET_WM_WINDOW_TYPE"), AtomEnum::ATOM, 0, 4)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            ty.value32().unwrap().collect::<Vec<_>>(),
            vec![a("_NET_WM_WINDOW_TYPE_DOCK")]
        );
        let hints = c
            .get_property(false, w, AtomEnum::WM_HINTS, AtomEnum::WM_HINTS, 0, 9)
            .unwrap()
            .reply()
            .unwrap();
        let h: Vec<u32> = hints.value32().unwrap().collect();
        assert_eq!((h[0] & 1, h[1]), (1, 0), "input hint false");
        let ut = c
            .get_property(false, w, a("_NET_WM_USER_TIME"), AtomEnum::CARDINAL, 0, 1)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(ut.value32().unwrap().next(), Some(0));
        // A window the program destroys without a Destroy effect is lost.
        c.destroy_window(w).unwrap().check().unwrap();
        wait(&rx, |e| *e == PlatformEvent::WindowLost(WindowId::Notch));
    }

    #[test]
    fn lnx_003_unknown_window_answers_error() {
        let (p, rx) = start();
        p.create(op(2), WindowId::Badge, WindowKind::Badge).unwrap();
        p.adopt_window(0x7fff_fff0, WindowId::Badge, WindowKind::Badge);
        let e = wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        assert!(
            matches!(e, PlatformEvent::WindowCreated(o, WindowId::Badge, Err(_)) if o == op(2))
        );
    }

    #[test]
    fn lnx_004_input_shape_read_back() {
        let (p, rx) = start();
        let (c, _, w) = client();
        p.create(op(3), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(w, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        let r = Rect {
            x: 20,
            y: 0,
            width: 120,
            height: 30,
        };
        p.set_hit_rect(WindowId::Notch, r).unwrap();
        wait(&rx, |e| {
            *e == PlatformEvent::HitAreaSet(WindowId::Notch, true)
        });
        let read = || {
            shape::get_rectangles(&c, w, shape::SK::INPUT)
                .unwrap()
                .reply()
                .unwrap()
                .rectangles
                .iter()
                .map(|r| (r.x, r.y, r.width, r.height))
                .collect::<Vec<_>>()
        };
        let want = vec![(20, 0, 120, 30)];
        assert_eq!(read(), want);
        // An empty rectangle is refused and the old shape stays.
        p.set_hit_rect(
            WindowId::Notch,
            Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 30,
            },
        )
        .unwrap();
        wait(&rx, |e| {
            *e == PlatformEvent::HitAreaSet(WindowId::Notch, false)
        });
        assert_eq!(read(), want);
    }

    #[test]
    fn lnx_005_focus_back_to_earlier_window() {
        let (p, rx) = start();
        let (c, _, other) = client();
        let notch = c.generate_id().unwrap();
        let root = c.setup().roots[0].root;
        c.create_window(
            0,
            notch,
            root,
            300,
            0,
            200,
            40,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &Default::default(),
        )
        .unwrap();
        c.map_window(other).unwrap();
        c.map_window(notch).unwrap();
        c.set_input_focus(InputFocus::PARENT, other, x11rb::CURRENT_TIME)
            .unwrap();
        c.sync().unwrap();
        p.create(op(4), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(notch, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        p.take_keyboard(WindowId::Notch).unwrap();
        wait(&rx, |e| {
            *e == PlatformEvent::KeyboardGranted(WindowId::Notch, true)
        });
        p.give_keyboard(WindowId::Notch).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while c.get_input_focus().unwrap().reply().unwrap().focus != other {
            assert!(
                Instant::now() < end,
                "focus went back to the earlier window"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // Given back by Holm: no KeyboardGone.
        assert!(
            rx.try_iter()
                .all(|e| e != PlatformEvent::KeyboardGone(WindowId::Notch))
        );
    }

    #[test]
    fn lnx_008_registered_then_taken_by_another_client() {
        let _k = keys_lock();
        let (p, rx) = start();
        let combo = |k: &str| HotKeyCombo {
            ctrl: true,
            alt: true,
            key: k.into(),
            ..Default::default()
        };
        p.register_hot_key(op(5), combo("J")).unwrap();
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::HotKeyResult(..))),
            PlatformEvent::HotKeyResult(op(5), true)
        );
        // A second client cannot take it now.
        let (c, root, _) = client();
        let x = X::open(Some(&display()), Arc::new(|_| {})).unwrap();
        let code = x.keycode(0x6a).unwrap();
        let mods = ModMask::from(keys::CTRL | keys::ALT);
        assert!(
            c.grab_key(false, root, mods, code, GrabMode::ASYNC, GrabMode::ASYNC)
                .unwrap()
                .check()
                .is_err()
        );
        // Released, it can; then Holm's own try is Taken and Holm holds none of the four.
        p.unregister_hot_key().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let held = combo("K");
        let code_k = x.keycode(0x6b).unwrap();
        c.grab_key(
            false,
            root,
            mods | ModMask::LOCK,
            code_k,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        )
        .unwrap()
        .check()
        .unwrap();
        p.register_hot_key(op(6), held).unwrap();
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::HotKeyResult(..))),
            PlatformEvent::HotKeyResult(op(6), false)
        );
        let (c2, root2, _) = client();
        assert!(
            c2.grab_key(false, root2, mods, code_k, GrabMode::ASYNC, GrabMode::ASYNC)
                .unwrap()
                .check()
                .is_ok()
        );
        // Unknown keys are refused at once.
        p.register_hot_key(op(7), combo("Tab")).unwrap();
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::HotKeyResult(..))),
            PlatformEvent::HotKeyResult(op(7), false)
        );
    }

    #[test]
    fn lnx_033_media_keys_one_held_elsewhere() {
        let _k = keys_lock();
        let (p, rx) = start();
        let x = X::open(Some(&display()), Arc::new(|_| {})).unwrap();
        let mut all = KeySet(0);
        for (k, _) in keys::MEDIA {
            all = all.with(k);
        }
        let have = keys::MEDIA
            .iter()
            .filter(|(_, s)| x.keycode(*s).is_some())
            .count() as u8;
        // A second client holds Mute when it has a key on this keyboard.
        let (c, root, _) = client();
        let mute = x.keycode(0x1008FF12);
        if let Some(code) = mute {
            c.grab_key(
                false,
                root,
                ModMask::from(0u16),
                code,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .unwrap()
            .check()
            .unwrap();
        }
        p.take_keys(all).unwrap();
        let want = have - u8::from(mute.is_some());
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::MediaKeysHeld(_))),
            PlatformEvent::MediaKeysHeld(want)
        );
        // Released: an empty set gives every grab back.
        p.take_keys(KeySet(0)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        if let Some(code) = x.keycode(0x1008FF13) {
            let r = c
                .grab_key(
                    false,
                    root,
                    ModMask::from(0u16),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .unwrap()
                .check();
            assert!(r.is_ok());
        }
    }

    #[test]
    fn lnx_010_click_watch_on_and_off() {
        let _k = keys_lock();
        let (p, rx) = start();
        assert!(p.watch_clicks(true).is_ok() || !p.x.as_ref().unwrap().found.xinput2);
        let _ = p.watch_clicks(false);
        // The selection is applied on the thread; a round trip through the queue shows it ran without an X error.
        p.register_hot_key(
            op(8),
            HotKeyCombo {
                ctrl: true,
                key: "Q".into(),
                ..Default::default()
            },
        )
        .unwrap();
        wait(&rx, |e| matches!(e, PlatformEvent::HotKeyResult(..)));
        assert!(p.pointer_x().is_some());
    }

    #[test]
    fn lnx_005_no_focus_within_500_ms_answers_false() {
        let (p, rx) = start();
        let (_c, _, w) = client();
        p.create(op(20), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(w, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        // An unmapped window cannot take the focus: no FocusIn comes.
        let t = Instant::now();
        p.take_keyboard(WindowId::Notch).unwrap();
        wait(&rx, |e| {
            *e == PlatformEvent::KeyboardGranted(WindowId::Notch, false)
        });
        assert!(t.elapsed() >= Duration::from_millis(500));
    }

    #[test]
    fn lnx_008_presses_repeat_layout_change_and_lost() {
        let _k = keys_lock();
        let (p, rx) = start();
        let combo = HotKeyCombo {
            ctrl: true,
            alt: true,
            key: "U".into(),
            ..Default::default()
        };
        p.register_hot_key(op(21), combo).unwrap();
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::HotKeyResult(..))),
            PlatformEvent::HotKeyResult(op(21), true)
        );
        run("xdotool", &["key", "ctrl+alt+u"]);
        wait(&rx, |e| *e == PlatformEvent::HotKeyPressed);
        // With Caps Lock on the grab still holds (the four lock states).
        run("xdotool", &["key", "Caps_Lock"]);
        run("xdotool", &["key", "ctrl+alt+u"]);
        wait(&rx, |e| *e == PlatformEvent::HotKeyPressed);
        run("xdotool", &["key", "Caps_Lock"]);
        // Escape while grabbed.
        p.grab_escape(true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        run("xdotool", &["key", "Escape"]);
        wait(&rx, |e| *e == PlatformEvent::EscapePressed);
        p.grab_escape(false).unwrap();
        // Layout change: the shortcut is grabbed again at the new keycode of its keysym.
        let x = X::open(Some(&display()), Arc::new(|_| {})).unwrap();
        let us_f = x.keycode(0x66).unwrap();
        run("setxkbmap", &["-layout", "us", "-variant", "dvorak"]);
        assert_eq!(x.keycode(0x75), Some(us_f), "dvorak u is on the us f key");
        run("xdotool", &["key", "ctrl+alt+u"]);
        wait(&rx, |e| *e == PlatformEvent::HotKeyPressed);
        // Back to us; another client takes the dvorak place of u, so the next change loses the shortcut.
        run("setxkbmap", &["-layout", "us"]);
        let (c, root, _) = client();
        let mods = ModMask::from(keys::CTRL | keys::ALT);
        c.grab_key(false, root, mods, us_f, GrabMode::ASYNC, GrabMode::ASYNC)
            .unwrap()
            .check()
            .unwrap();
        run("setxkbmap", &["-layout", "us", "-variant", "dvorak"]);
        wait(&rx, |e| *e == PlatformEvent::HotKeyLost);
        run("setxkbmap", &["-layout", "us"]);
    }

    #[test]
    fn lnx_009_one_notice_none_for_num_lock() {
        let _k = keys_lock();
        let (p, rx) = start();
        p.want(Topic::CapsLock, true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        run("xdotool", &["key", "Num_Lock"]);
        run("xdotool", &["key", "Num_Lock"]);
        run("xdotool", &["key", "Caps_Lock"]);
        run("xdotool", &["key", "Caps_Lock"]);
        let caps: Vec<bool> = rx
            .try_iter()
            .filter_map(|e| match e {
                PlatformEvent::CapsLock(on) => Some(on),
                _ => None,
            })
            .collect();
        assert_eq!(
            caps,
            vec![true, false],
            "one notice per change, none at switch-on or for Num Lock"
        );
        // Off: nothing more.
        p.want(Topic::CapsLock, false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        run("xdotool", &["key", "Caps_Lock"]);
        run("xdotool", &["key", "Caps_Lock"]);
        none_within(&rx, Duration::from_millis(300), |e| {
            matches!(e, PlatformEvent::CapsLock(_))
        });
    }

    #[test]
    fn lnx_010_left_and_right_count_middle_and_wheel_do_not() {
        let _k = keys_lock();
        let (p, rx) = start();
        let (c, root, _) = client();
        let notch = window_at(&c, root, (300, 0, 200, 40));
        c.map_window(notch).unwrap();
        c.sync().unwrap();
        p.create(op(22), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(notch, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        // Not armed: no event.
        run("xdotool", &["mousemove", "350", "20", "click", "1"]);
        none_within(&rx, Duration::from_millis(300), |e| {
            matches!(e, PlatformEvent::PointerPressed { .. })
        });
        p.watch_clicks(true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        run("xdotool", &["mousemove", "350", "20", "click", "1"]);
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::PointerPressed { .. })),
            PlatformEvent::PointerPressed {
                button: Button::Left,
                x: 350,
                y: 20,
                in_holm: true
            }
        );
        run(
            "xdotool",
            &[
                "mousemove",
                "1000",
                "700",
                "click",
                "2",
                "click",
                "4",
                "click",
                "5",
            ],
        );
        run("xdotool", &["click", "3"]);
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::PointerPressed { .. })),
            PlatformEvent::PointerPressed {
                button: Button::Right,
                x: 1000,
                y: 700,
                in_holm: false
            }
        );
        // Off: nothing reaches Holm.
        p.watch_clicks(false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        run("xdotool", &["click", "1"]);
        none_within(&rx, Duration::from_millis(300), |e| {
            matches!(e, PlatformEvent::PointerPressed { .. })
        });
    }

    #[test]
    fn lnx_011_one_notice_per_owner_change_and_off() {
        let _one = clip_lock();
        let (p, rx) = start();
        let (c, _, w) = client();
        let clip = atom(&c, "CLIPBOARD").unwrap();
        let take = || {
            c.set_selection_owner(w, clip, x11rb::CURRENT_TIME).unwrap();
            c.sync().unwrap();
        };
        let changed = |e: &PlatformEvent| matches!(e, PlatformEvent::ClipboardChanged { .. });
        // On twice still leaves one selection: one notice per change.
        p.want(Topic::Clipboard, true).unwrap();
        p.want(Topic::Clipboard, true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        take();
        assert_eq!(
            wait(&rx, changed),
            PlatformEvent::ClipboardChanged {
                seq: 1,
                owner: None
            }
        );
        none_within(&rx, Duration::from_millis(300), changed);
        take();
        assert_eq!(
            wait(&rx, changed),
            PlatformEvent::ClipboardChanged {
                seq: 2,
                owner: None
            }
        );
        p.want(Topic::Clipboard, false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        take();
        none_within(&rx, Duration::from_millis(300), changed);
    }

    #[test]
    fn lnx_007_front_window_and_screens() {
        let (p, rx) = start();
        let (c, root, _) = client();
        let notch = window_at(&c, root, (800, 0, 300, 40));
        let w = window_at(&c, root, (10, 100, 200, 40));
        let a = |n: &str| atom(&c, n).unwrap();
        c.change_property32(
            PropMode::REPLACE,
            w,
            a("_NET_WM_PID"),
            AtomEnum::CARDINAL,
            &[std::process::id()],
        )
        .unwrap();
        c.sync().unwrap();
        p.create(op(23), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(notch, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        p.want(Topic::Front, true).unwrap();
        let PlatformEvent::ScreensChanged(list) =
            wait(&rx, |e| matches!(e, PlatformEvent::ScreensChanged(_)))
        else {
            unreachable!()
        };
        assert!(!list.is_empty());
        let s = &list[0];
        assert_eq!(
            (s.x, s.y, s.width, s.height),
            (0, 0, 1920, 1080),
            "{list:?}"
        );
        // Xvfb marks no monitor primary; the id is the monitor's name.
        assert!(
            !s.id.0.is_empty() && s.name.as_deref() == Some(s.id.0.as_str()) && s.scaling == 1.0
        );
        let front = |e: &PlatformEvent| matches!(e, PlatformEvent::FrontWindow { .. });
        let set_active = |v: Window| {
            c.change_property32(
                PropMode::REPLACE,
                root,
                a("_NET_ACTIVE_WINDOW"),
                AtomEnum::WINDOW,
                &[v],
            )
            .unwrap();
            c.sync().unwrap();
        };
        set_active(w);
        let program = comm(std::process::id());
        let mut want = PlatformEvent::FrontWindow {
            fullscreen: false,
            covers_notch: false,
            program: program.clone(),
            maximized: false,
            on_notch_display: true,
        };
        assert_eq!(wait(&rx, |e| *e == want), want);
        assert!(!program.is_empty());
        // A fake client sets fullscreen: seen within 1.5 s.
        let t = Instant::now();
        c.change_property32(
            PropMode::REPLACE,
            w,
            a("_NET_WM_STATE"),
            AtomEnum::ATOM,
            &[a("_NET_WM_STATE_FULLSCREEN")],
        )
        .unwrap();
        c.sync().unwrap();
        if let PlatformEvent::FrontWindow { fullscreen, .. } = &mut want {
            *fullscreen = true;
        }
        assert_eq!(wait(&rx, |e| *e == want), want);
        assert!(t.elapsed() < Duration::from_millis(1500));
        // A Holm window in front keeps the last value; the same state again sends nothing.
        set_active(notch);
        none_within(&rx, Duration::from_millis(300), front);
        // No active window: nothing in front.
        set_active(0);
        let nothing = PlatformEvent::FrontWindow {
            fullscreen: false,
            covers_notch: false,
            program: String::new(),
            maximized: false,
            on_notch_display: false,
        };
        assert_eq!(wait(&rx, front), nothing);
        p.want(Topic::Front, false).unwrap();
    }

    /// Ends the test program with the test's name if it runs longer than 60 s (a hang shows in the CI log).
    struct Dog(Arc<AtomicBool>);
    impl Drop for Dog {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    fn watchdog(name: &'static str) -> Dog {
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        std::thread::spawn(move || {
            for _ in 0..60 {
                std::thread::sleep(Duration::from_secs(1));
                if d.load(Ordering::SeqCst) {
                    return;
                }
            }
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "watchdog: {name} hangs");
            std::process::abort();
        });
        Dog(done)
    }

    /// The clipboard tests share Xvfb's one `CLIPBOARD`: one at a time.
    static CLIP: Mutex<()> = Mutex::new(());
    fn clip_lock() -> std::sync::MutexGuard<'static, ()> {
        CLIP.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A second client that owns `CLIPBOARD` and answers each target in `offer` (none: it never answers).
    fn foreign_owner(offer: Option<Vec<(&'static str, Vec<u8>)>>) {
        let (c, _, w) = client();
        let clip = atom(&c, "CLIPBOARD").unwrap();
        let targets = atom(&c, "TARGETS").unwrap();
        let offer: Vec<(Atom, Vec<u8>)> = offer
            .unwrap_or_default()
            .into_iter()
            .map(|(n, v)| (atom(&c, n).unwrap(), v))
            .collect();
        c.set_selection_owner(w, clip, x11rb::CURRENT_TIME).unwrap();
        c.sync().unwrap();
        let silent = offer.is_empty();
        std::thread::spawn(move || {
            while let Ok(e) = c.wait_for_event() {
                let Event::SelectionRequest(r) = e else {
                    if matches!(e, Event::SelectionClear(_)) {
                        return;
                    }
                    continue;
                };
                if silent {
                    continue;
                }
                let ok = if r.target == targets {
                    let t: Vec<u32> = offer.iter().map(|o| o.0).chain([targets]).collect();
                    c.change_property32(
                        PropMode::REPLACE,
                        r.requestor,
                        r.property,
                        AtomEnum::ATOM,
                        &t,
                    )
                    .unwrap();
                    true
                } else if let Some((a, v)) = offer.iter().find(|o| o.0 == r.target) {
                    c.change_property8(PropMode::REPLACE, r.requestor, r.property, *a, v)
                        .unwrap();
                    true
                } else {
                    false
                };
                let ev = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: r.time,
                    requestor: r.requestor,
                    selection: r.selection,
                    target: r.target,
                    property: if ok { r.property } else { x11rb::NONE },
                };
                c.send_event(false, r.requestor, EventMask::NO_EVENT, ev)
                    .unwrap();
                c.flush().unwrap();
            }
        });
    }

    /// A second client reads `CLIPBOARD` as `target`: the value, or `None` when refused.
    fn foreign_read(target: &str) -> Option<Vec<u8>> {
        let (c, _, w) = client();
        let clip = atom(&c, "CLIPBOARD").unwrap();
        let t = atom(&c, target).unwrap();
        let p = atom(&c, "TEST_READ").unwrap();
        c.convert_selection(w, clip, t, p, x11rb::CURRENT_TIME)
            .unwrap();
        c.flush().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(
                Instant::now() < end,
                "Holm answers a selection request within 5 s"
            );
            let Some(e) = c.poll_for_event().unwrap() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            if let Event::SelectionNotify(n) = e {
                if n.property == x11rb::NONE {
                    return None;
                }
                let r = c
                    .get_property(true, w, p, AtomEnum::ANY, 0, 1 << 20)
                    .unwrap()
                    .reply()
                    .unwrap();
                return Some(r.value);
            }
        }
    }

    fn read(
        p: &LinuxPlatform,
        rx: &mpsc::Receiver<PlatformEvent>,
        n: u64,
        ask: ClipboardAsk,
    ) -> ClipboardRead {
        p.read_clipboard(op(n), ask).unwrap();
        match wait(
            rx,
            |e| matches!(e, PlatformEvent::ClipboardRead(o, _) if *o == op(n)),
        ) {
            PlatformEvent::ClipboardRead(_, r) => r,
            _ => unreachable!(),
        }
    }

    fn written(
        p: &LinuxPlatform,
        rx: &mpsc::Receiver<PlatformEvent>,
        n: u64,
        c: ClipboardContent,
        m: ClipboardMark,
    ) -> Option<u64> {
        p.write_clipboard(op(n), c, m).unwrap();
        match wait(
            rx,
            |e| matches!(e, PlatformEvent::ClipboardWritten(o, _) if *o == op(n)),
        ) {
            PlatformEvent::ClipboardWritten(_, r) => r,
            _ => unreachable!(),
        }
    }

    fn formats(
        p: &LinuxPlatform,
        rx: &mpsc::Receiver<PlatformEvent>,
        n: u64,
    ) -> Option<Vec<String>> {
        p.read_clipboard_formats(op(n)).unwrap();
        match wait(
            rx,
            |e| matches!(e, PlatformEvent::ClipboardFormats(o, _) if *o == op(n)),
        ) {
            PlatformEvent::ClipboardFormats(_, r) => r.map(|(names, can)| {
                assert!(!can, "can_include is none on Linux");
                names
            }),
            _ => unreachable!(),
        }
    }

    fn cleared(
        p: &LinuxPlatform,
        rx: &mpsc::Receiver<PlatformEvent>,
        n: u64,
        if_seq: u64,
    ) -> ClipboardCleared {
        p.clear_clipboard(op(n), if_seq).unwrap();
        match wait(
            rx,
            |e| matches!(e, PlatformEvent::ClipboardCleared(o, _) if *o == op(n)),
        ) {
            PlatformEvent::ClipboardCleared(_, r) => r,
            _ => unreachable!(),
        }
    }

    #[test]
    fn clipboard_write_private_mark_read_by_second_client() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_write_private_mark_read_by_second_client");
        let (p, rx) = start();
        let text = ClipboardContent::Text("héllo".into());
        let seq = written(&p, &rx, 1, text, ClipboardMark::Private).expect("Ok(seq)");
        assert_eq!(seq, p.x.as_ref().unwrap().seq.load(Ordering::SeqCst));
        assert_eq!(
            foreign_read("UTF8_STRING").as_deref(),
            Some("héllo".as_bytes())
        );
        assert_eq!(
            foreign_read("text/plain;charset=utf-8").as_deref(),
            Some("héllo".as_bytes())
        );
        assert_eq!(
            foreign_read("x-kde-passwordManagerHint").as_deref(),
            Some(&b"secret"[..])
        );
        // The content has no picture or file variant.
        assert_eq!(foreign_read("image/png"), None);
        assert_eq!(foreign_read("text/uri-list"), None);
        let names = formats(&p, &rx, 2).expect("readable");
        for n in [
            "TARGETS",
            "TIMESTAMP",
            "MULTIPLE",
            "UTF8_STRING",
            "x-kde-passwordManagerHint",
        ] {
            assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
        }
        // TLA-017: a history read sees the hint and asks for nothing; a paste the user asked for reads it.
        assert_eq!(
            read(&p, &rx, 3, ClipboardAsk::TextOrPicture),
            ClipboardRead::Nothing
        );
        assert_eq!(
            read(&p, &rx, 4, ClipboardAsk::PasteText),
            ClipboardRead::Text("héllo".into())
        );
        assert_eq!(
            read(&p, &rx, 5, ClipboardAsk::Picture),
            ClipboardRead::Nothing
        );
        // Without the mark there is no hint.
        written(
            &p,
            &rx,
            6,
            ClipboardContent::Text("plain".into()),
            ClipboardMark::None,
        )
        .unwrap();
        assert_eq!(foreign_read("x-kde-passwordManagerHint"), None);
        assert_eq!(
            read(&p, &rx, 7, ClipboardAsk::TextOrPicture),
            ClipboardRead::Text("plain".into())
        );
    }

    #[test]
    fn clipboard_incr_both_ways() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_incr_both_ways");
        let (p, rx) = start();
        // Over one 64 KiB piece: Holm answers by INCR and reads the pieces back.
        let big: String = (0..700_000)
            .map(|i| char::from(b'a' + (i % 26) as u8))
            .collect();
        written(
            &p,
            &rx,
            1,
            ClipboardContent::Text(big.clone()),
            ClipboardMark::None,
        )
        .unwrap();
        p.read_clipboard(op(2), ClipboardAsk::TextOrPicture)
            .unwrap();
        let mut logs = Vec::new();
        let got = loop {
            match rx.recv_timeout(Duration::from_secs(15)).expect("an answer") {
                PlatformEvent::ClipboardRead(o, r) if o == op(2) => break r,
                e @ PlatformEvent::Log { .. } => logs.push(e),
                _ => {}
            }
        };
        match &got {
            ClipboardRead::Text(t) => assert!(*t == big, "text of {} bytes, {logs:?}", t.len()),
            other => panic!("{other:?}, {logs:?}"),
        }
        // Over the 1 MiB text limit: nothing.
        let huge = "x".repeat(1024 * 1024 + 1);
        written(
            &p,
            &rx,
            3,
            ClipboardContent::Text(huge),
            ClipboardMark::None,
        )
        .unwrap();
        assert_eq!(
            read(&p, &rx, 4, ClipboardAsk::TextOrPicture),
            ClipboardRead::Nothing
        );
        // The transfer that was cut off does not stop the next one.
        written(
            &p,
            &rx,
            5,
            ClipboardContent::Text("after".into()),
            ClipboardMark::None,
        )
        .unwrap();
        assert_eq!(
            read(&p, &rx, 6, ClipboardAsk::TextOrPicture),
            ClipboardRead::Text("after".into())
        );
    }

    #[test]
    fn clipboard_foreign_text_latin1_silent_owner_and_no_owner() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_foreign_text_latin1_silent_owner_and_no_owner");
        let (p, rx) = start();
        foreign_owner(Some(vec![("STRING", vec![b'c', b'a', b'f', 0xE9])]));
        assert_eq!(
            read(&p, &rx, 1, ClipboardAsk::TextOrPicture),
            ClipboardRead::Text("café".into())
        );
        // UTF8_STRING comes before STRING.
        foreign_owner(Some(vec![
            ("STRING", b"latin".to_vec()),
            ("UTF8_STRING", "ütf".as_bytes().to_vec()),
        ]));
        assert_eq!(
            read(&p, &rx, 2, ClipboardAsk::TextOrPicture),
            ClipboardRead::Text("ütf".into())
        );
        // No usable target.
        foreign_owner(Some(vec![("application/x-other", b"?".to_vec())]));
        assert_eq!(
            read(&p, &rx, 3, ClipboardAsk::TextOrPicture),
            ClipboardRead::Nothing
        );
        // An owner that never answers: Busy after 2 s, and its formats are unreadable, never an empty list.
        foreign_owner(None);
        let t = Instant::now();
        p.read_clipboard(op(4), ClipboardAsk::TextOrPicture)
            .unwrap();
        let e = wait_long(
            &rx,
            |e| matches!(e, PlatformEvent::ClipboardRead(o, _) if *o == op(4)),
        );
        assert_eq!(e, PlatformEvent::ClipboardRead(op(4), ClipboardRead::Busy));
        assert!(t.elapsed() >= Duration::from_secs(2));
        p.read_clipboard_formats(op(5)).unwrap();
        let e = wait_long(
            &rx,
            |e| matches!(e, PlatformEvent::ClipboardFormats(o, _) if *o == op(5)),
        );
        assert_eq!(e, PlatformEvent::ClipboardFormats(op(5), None));
        // No owner: nothing, and an empty list.
        let (c, _, _) = client();
        let clip = atom(&c, "CLIPBOARD").unwrap();
        c.set_selection_owner(x11rb::NONE, clip, x11rb::CURRENT_TIME)
            .unwrap();
        c.sync().unwrap();
        assert_eq!(
            read(&p, &rx, 6, ClipboardAsk::TextOrPicture),
            ClipboardRead::Nothing
        );
        assert_eq!(formats(&p, &rx, 7), Some(Vec::new()));
    }

    #[test]
    fn clipboard_picture_file_and_limits() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_picture_file_and_limits");
        let (p, rx) = start();
        let decoded = Picture {
            width: 2,
            height: 1,
            bgra: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        let d = decoded.clone();
        p.set_decode_png(Arc::new(move |b: &[u8]| {
            assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n");
            Ok(d.clone())
        }));
        let png = |w: u32, h: u32| {
            let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            v.extend(w.to_be_bytes());
            v.extend(h.to_be_bytes());
            v.extend([8, 6, 0, 0, 0]);
            v
        };
        let dir = std::env::temp_dir().join(format!("holm-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.png");
        std::fs::write(&file, png(2, 1)).unwrap();
        written(
            &p,
            &rx,
            1,
            ClipboardContent::PictureFile(file.clone()),
            ClipboardMark::None,
        )
        .unwrap();
        assert_eq!(foreign_read("image/png"), Some(png(2, 1)));
        assert_eq!(foreign_read("UTF8_STRING"), None);
        assert_eq!(
            read(&p, &rx, 2, ClipboardAsk::TextOrPicture),
            ClipboardRead::Picture(decoded)
        );
        // A paste the user asked for never reads a picture.
        assert_eq!(
            read(&p, &rx, 3, ClipboardAsk::PasteText),
            ClipboardRead::Nothing
        );
        // A side over 16384 is refused on the header, before decoding.
        std::fs::write(&file, png(16385, 1)).unwrap();
        written(
            &p,
            &rx,
            4,
            ClipboardContent::PictureFile(file.clone()),
            ClipboardMark::None,
        )
        .unwrap();
        assert_eq!(
            read(&p, &rx, 5, ClipboardAsk::TextOrPicture),
            ClipboardRead::Nothing
        );
        // An unreadable file is Busy.
        let gone = dir.join("missing.png");
        assert_eq!(
            written(
                &p,
                &rx,
                6,
                ClipboardContent::PictureFile(gone),
                ClipboardMark::None
            ),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_clear_only_if_unchanged() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_clear_only_if_unchanged");
        let (p, rx) = start();
        let (c, _, _) = client();
        let clip = atom(&c, "CLIPBOARD").unwrap();
        let owner = || c.get_selection_owner(clip).unwrap().reply().unwrap().owner;
        let s1 = written(
            &p,
            &rx,
            1,
            ClipboardContent::Text("one".into()),
            ClipboardMark::None,
        )
        .unwrap();
        assert_ne!(owner(), x11rb::NONE);
        assert_eq!(cleared(&p, &rx, 2, s1), ClipboardCleared::Cleared);
        assert_eq!(owner(), x11rb::NONE);
        let s2 = written(
            &p,
            &rx,
            3,
            ClipboardContent::Text("two".into()),
            ClipboardMark::None,
        )
        .unwrap();
        assert!(s2 > s1, "seq never goes back");
        // Another program takes the clipboard: Holm's SelectionClear moves `seq`, so the clear leaves it alone.
        foreign_owner(Some(vec![("UTF8_STRING", b"theirs".to_vec())]));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(cleared(&p, &rx, 4, s2), ClipboardCleared::Moved);
        assert_eq!(
            read(&p, &rx, 5, ClipboardAsk::TextOrPicture),
            ClipboardRead::Text("theirs".into())
        );
    }

    #[test]
    fn clipboard_own_write_notice_carries_its_seq() {
        let _one = clip_lock();
        let _dog = watchdog("clipboard_own_write_notice_carries_its_seq");
        let (p, rx) = start();
        p.want(Topic::Clipboard, true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let s = written(
            &p,
            &rx,
            1,
            ClipboardContent::Text("mine".into()),
            ClipboardMark::None,
        )
        .unwrap();
        let e = wait(&rx, |e| matches!(e, PlatformEvent::ClipboardChanged { .. }));
        assert_eq!(
            e,
            PlatformEvent::ClipboardChanged {
                seq: s,
                owner: None
            }
        );
        none_within(&rx, Duration::from_millis(300), |e| {
            matches!(e, PlatformEvent::ClipboardChanged { .. })
        });
    }

    #[track_caller]
    fn wait_long(
        rx: &mpsc::Receiver<PlatformEvent>,
        f: impl Fn(&PlatformEvent) -> bool,
    ) -> PlatformEvent {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let e = rx
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .expect("event within 15 s");
            if f(&e) {
                return e;
            }
        }
    }

    /// A 32-bit window as `winit` makes it (see-through), 40 × 20 at (5, 5), not mapped.
    fn argb_window(c: &RustConnection, root: Window) -> Window {
        let s = &c.setup().roots[0];
        let visual = s
            .allowed_depths
            .iter()
            .find(|d| d.depth == 32)
            .and_then(|d| d.visuals.first())
            .expect("Xvfb offers a 32-bit visual")
            .visual_id;
        let cmap = c.generate_id().unwrap();
        c.create_colormap(ColormapAlloc::NONE, cmap, root, visual)
            .unwrap();
        let w = c.generate_id().unwrap();
        let aux = CreateWindowAux::new()
            .border_pixel(0)
            .colormap(cmap)
            .override_redirect(1);
        c.create_window(
            32,
            w,
            root,
            5,
            5,
            40,
            20,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )
        .unwrap()
        .check()
        .unwrap();
        w
    }

    fn pixel(c: &RustConnection, w: Window, x: i16, y: i16) -> [u8; 4] {
        let r = c
            .get_image(ImageFormat::Z_PIXMAP, w, x, y, 1, 1, !0)
            .unwrap()
            .reply()
            .unwrap();
        [r.data[0], r.data[1], r.data[2], r.data[3]]
    }

    fn presenter(shm: bool) {
        let _dog = watchdog(if shm {
            "presenter_with_mit_shm"
        } else {
            "presenter_without_mit_shm"
        });
        let (p, rx) = start();
        let x = p.x.as_ref().unwrap();
        x.shm_off.store(!shm, Ordering::Relaxed);
        let (c, root, _) = client();
        let w = argb_window(&c, root);
        p.create(op(1), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(w, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        let mapped = || {
            c.get_window_attributes(w)
                .unwrap()
                .reply()
                .unwrap()
                .map_state
                == MapState::VIEWABLE
        };
        // Show is kept until the first successful present.
        p.show(WindowId::Notch).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!mapped(), "not mapped before the first present");
        // A buffer of 10 × 4 at (8, 6) in the 40 × 20 box; pixels blue first, premultiplied.
        let area = Rect {
            x: 8,
            y: 6,
            width: 10,
            height: 4,
        };
        let buf: Vec<u8> = [10u8, 20, 30, 255].repeat(40);
        let whole = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 4,
        };
        assert_eq!(
            p.present(WindowId::Notch, &buf, area, &[whole]),
            Presented::Done
        );
        std::thread::sleep(Duration::from_millis(300));
        assert!(mapped(), "mapped inside the first present");
        assert_eq!(pixel(&c, w, 8, 6), [10, 20, 30, 255]);
        assert_eq!(pixel(&c, w, 17, 9), [10, 20, 30, 255]);
        assert_eq!(
            pixel(&c, w, 7, 6),
            [0, 0, 0, 0],
            "outside the buffer see-through"
        );
        assert_eq!(pixel(&c, w, 18, 9), [0, 0, 0, 0]);
        // Only the changed rectangle is taken.
        let mut buf2 = [1u8, 2, 3, 128].repeat(40);
        buf2[..4].copy_from_slice(&[9, 9, 9, 9]);
        let one = Rect {
            x: 1,
            y: 1,
            width: 1,
            height: 1,
        };
        assert_eq!(
            p.present(WindowId::Notch, &buf2, area, &[one]),
            Presented::Done
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pixel(&c, w, 9, 7), [1, 2, 3, 128]);
        assert_eq!(
            pixel(&c, w, 8, 6),
            [10, 20, 30, 255],
            "unchanged rectangle kept"
        );
        // A new buffer rectangle: the whole buffer is taken and the old area cleared.
        let area2 = Rect {
            x: 20,
            y: 0,
            width: 10,
            height: 4,
        };
        assert_eq!(
            p.present(WindowId::Notch, &buf2, area2, &[one]),
            Presented::Done
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pixel(&c, w, 20, 0), [9, 9, 9, 9]);
        assert_eq!(pixel(&c, w, 29, 3), [1, 2, 3, 128]);
        assert_eq!(
            pixel(&c, w, 9, 7),
            [0, 0, 0, 0],
            "the last buffer's area cleared"
        );
        // A size not yet applied: another client resizes the window, the box stays 40 × 20.
        p.place(
            WindowId::Notch,
            Rect {
                x: 5,
                y: 5,
                width: 40,
                height: 20,
            },
        )
        .unwrap();
        // The backend's own configure of that `Place` comes first.
        std::thread::sleep(Duration::from_millis(300));
        c.configure_window(w, &ConfigureWindowAux::new().width(60))
            .unwrap();
        c.sync().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            p.present(WindowId::Notch, &buf2, area2, &[one]),
            Presented::NotYet
        );
        // A buffer of the wrong length fails.
        p.place(
            WindowId::Notch,
            Rect {
                x: 5,
                y: 5,
                width: 60,
                height: 20,
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            p.present(WindowId::Notch, &buf2[4..], area2, &[one]),
            Presented::Failed
        );
        // The new size makes a new segment and takes the whole buffer.
        assert_eq!(
            p.present(WindowId::Notch, &buf2, area2, &[one]),
            Presented::Done
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pixel(&c, w, 29, 3), [1, 2, 3, 128]);
        assert_eq!(pixel(&c, w, 59, 19), [0, 0, 0, 0]);
        p.destroy(WindowId::Notch).unwrap();
    }

    #[test]
    fn presenter_with_mit_shm() {
        let (p, _rx) = start();
        assert!(
            p.x.as_ref().unwrap().found.shm_fd,
            "Xvfb offers MIT-SHM 1.2"
        );
        drop(p);
        presenter(true);
    }

    #[test]
    fn presenter_without_mit_shm() {
        presenter(false);
    }

    #[test]
    fn capabilities_follow_the_server() {
        let (p, rx) = start();
        let c = p.capabilities();
        let f = p.x.as_ref().unwrap().found;
        assert!(f.shape, "Xvfb offers SHAPE");
        assert_eq!(c.get(Cap::ClickThrough), Capability::Available);
        assert_eq!(c.get(Cap::Overlay), Capability::Available);
        // Xvfb runs without a compositor and without a window manager.
        assert_eq!(
            c.get(Cap::Transparency),
            Capability::Limited("no compositor")
        );
        assert_eq!(
            c.get(Cap::CameraMonitor),
            Capability::Missing("not built yet")
        );
        // Reported once after start.
        wait(&rx, |e| {
            *e == PlatformEvent::Capability(Cap::ClickThrough, Capability::Available)
        });
    }

    #[test]
    fn lnx_027_029_grab_screen_and_frame() {
        let (p, rx) = start();
        let (c, n) = RustConnection::connect(Some(&display())).unwrap();
        let root = c.setup().roots[n].root;
        // A red window (no window manager, no compositor on Xvfb) at (100, 100).
        let w = c.generate_id().unwrap();
        c.create_window(
            0,
            w,
            root,
            100,
            100,
            64,
            64,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0xff0000)
                .override_redirect(1),
        )
        .unwrap();
        c.map_window(w).unwrap();
        c.sync().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let id = p.x.as_ref().unwrap().screens()[0].id.clone();
        p.grab_screen(op(27), id.clone()).unwrap();
        let PlatformEvent::ScreenGrabbed(o, Some((pic, r, scale, x11_only))) =
            wait(&rx, |e| matches!(e, PlatformEvent::ScreenGrabbed(..)))
        else {
            panic!("the X11 grab gives a picture")
        };
        assert_eq!(o, op(27));
        assert_eq!((pic.width, pic.height), (1920, 1080));
        assert_eq!((r.x, r.y, r.width, r.height), (0, 0, 1920, 1080));
        assert_eq!((scale, x11_only), (1.0, false));
        let at = |x: usize, y: usize| pic.bgra[(y * 1920 + x) * 4..][..4].to_vec();
        assert_eq!(at(130, 130), vec![0, 0, 255, 255], "red, blue first");
        p.grab_screen(op(28), ScreenId("no such screen".into()))
            .unwrap();
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::ScreenGrabbed(..))),
            PlatformEvent::ScreenGrabbed(op(28), None)
        );
        // C.4: 1920 x 1080 streams at 1280 x 720; the red square lands at 2/3 of its place.
        let f = p.grab_frame(&id).expect("a stream picture");
        assert_eq!(
            (f.width, f.height, f.bgra.len()),
            (1280, 720, 1280 * 720 * 4)
        );
        let i = (90 * 1280 + 90) * 4;
        assert_eq!(&f.bgra[i..i + 4], &[0, 0, 255, 255]);
        assert_eq!(p.grab_frame(&ScreenId("none".into())), None);
        c.destroy_window(w).unwrap();
        c.sync().unwrap();
    }

    /// An XDND peer program (K.9, K.10): a mapped window with `XdndAware` 5 that owns `XdndSelection` and offers `list`
    /// as `text/uri-list`. It forwards every XDND message it gets, accepts each position with copy, and on a drop reads
    /// the selection, hands it over and answers `XdndFinished` with success.
    struct Peer {
        c: Arc<RustConnection>,
        w: Window,
        msgs: mpsc::Receiver<(Atom, [u32; 5])>,
        got: mpsc::Receiver<Vec<u8>>,
    }

    impl Peer {
        fn a(&self, name: &str) -> Atom {
            atom(&self.c, name).unwrap()
        }
        /// The next message of type `name` within 5 s; earlier ones are dropped.
        #[track_caller]
        fn next(&self, name: &str) -> [u32; 5] {
            let t = self.a(name);
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                let left = end.saturating_duration_since(Instant::now());
                let (ty, d) = self
                    .msgs
                    .recv_timeout(left)
                    .expect("XDND message within 5 s");
                if ty == t {
                    return d;
                }
            }
        }
    }

    use std::path::PathBuf;

    fn xdnd_peer(list: &'static [u8], at: (i16, i16, u16, u16)) -> Peer {
        let (c, root, _) = client();
        let w = window_at(&c, root, at);
        let a = |n: &str| atom(&c, n).unwrap();
        let (sel, uri, prop) = (a("XdndSelection"), a("text/uri-list"), a("PEER_DROP"));
        let (status, position, dropped, finished, copy) = (
            a("XdndStatus"),
            a("XdndPosition"),
            a("XdndDrop"),
            a("XdndFinished"),
            a("XdndActionCopy"),
        );
        c.change_property32(PropMode::REPLACE, w, a("XdndAware"), AtomEnum::ATOM, &[5])
            .unwrap();
        c.map_window(w).unwrap();
        c.set_selection_owner(w, sel, x11rb::CURRENT_TIME).unwrap();
        c.sync().unwrap();
        let c = Arc::new(c);
        let (tx, msgs) = mpsc::channel();
        let (gtx, got) = mpsc::channel();
        let c2 = c.clone();
        std::thread::spawn(move || {
            let mut source = 0;
            while let Ok(e) = c2.wait_for_event() {
                match e {
                    Event::SelectionRequest(r) => {
                        let ok = r.target == uri
                            && c2
                                .change_property8(
                                    PropMode::REPLACE,
                                    r.requestor,
                                    r.property,
                                    uri,
                                    list,
                                )
                                .is_ok();
                        let ev = SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: r.time,
                            requestor: r.requestor,
                            selection: r.selection,
                            target: r.target,
                            property: if ok { r.property } else { x11rb::NONE },
                        };
                        let _ = c2.send_event(false, r.requestor, EventMask::NO_EVENT, ev);
                    }
                    Event::ClientMessage(m) => {
                        let d = m.data.as_data32();
                        if m.type_ == position {
                            let ev = ClientMessageEvent::new(32, d[0], status, [w, 1, 0, 0, copy]);
                            let _ = c2.send_event(false, d[0], EventMask::NO_EVENT, ev);
                        } else if m.type_ == dropped {
                            source = d[0];
                            let _ = c2.convert_selection(w, sel, uri, prop, x11rb::CURRENT_TIME);
                        }
                        let _ = tx.send((m.type_, d));
                    }
                    Event::SelectionNotify(n) if n.requestor == w => {
                        let v = c2
                            .get_property(true, w, prop, AtomEnum::ANY, 0, 1 << 20)
                            .ok()
                            .and_then(|r| r.reply().ok())
                            .map(|r| r.value)
                            .unwrap_or_default();
                        let _ = gtx.send(v);
                        let ev = ClientMessageEvent::new(32, source, finished, [w, 1, copy, 0, 0]);
                        let _ = c2.send_event(false, source, EventMask::NO_EVENT, ev);
                    }
                    _ => {}
                }
                let _ = c2.flush();
            }
        });
        Peer { c, w, msgs, got }
    }

    #[test]
    fn k9_drop_in_through_the_proxy() {
        // Xvfb has one `XdndSelection`: one XDND test at a time (with the pointer tests).
        let _k = keys_lock();
        let _d = watchdog("k9_drop_in_through_the_proxy");
        let (p, rx) = start();
        let (c, root, _) = client();
        let notch = window_at(&c, root, (300, 0, 200, 40));
        c.map_window(notch).unwrap();
        c.sync().unwrap();
        p.create(op(40), WindowId::Notch, WindowKind::Overlay)
            .unwrap();
        p.adopt_window(notch, WindowId::Notch, WindowKind::Overlay);
        wait(&rx, |e| matches!(e, PlatformEvent::WindowCreated(..)));
        let peer = xdnd_peer(
            b"# from a file manager\r\nfile:///tmp/a%20b\r\nfile:///c\r\n",
            (0, 400, 40, 40),
        );
        // The notch names Holm's proxy window, which names itself and speaks version 5.
        let prop = |w: Window, name: &str, ty: AtomEnum| {
            c.get_property(false, w, atom(&c, name).unwrap(), ty, 0, 1)
                .unwrap()
                .reply()
                .unwrap()
                .value32()
                .and_then(|mut v| v.next())
        };
        let proxy = prop(notch, "XdndProxy", AtomEnum::WINDOW).expect("XdndProxy on the notch");
        assert_eq!(prop(proxy, "XdndProxy", AtomEnum::WINDOW), Some(proxy));
        assert_eq!(prop(proxy, "XdndAware", AtomEnum::ATOM), Some(5));
        let to_holm = |name: &str, d: [u32; 5]| {
            let ev = ClientMessageEvent::new(32, notch, peer.a(name), d);
            peer.c
                .send_event(false, proxy, EventMask::NO_EVENT, ev)
                .unwrap();
            peer.c.flush().unwrap();
        };
        let copy = peer.a("XdndActionCopy");
        let paths = vec![PathBuf::from("/tmp/a b"), PathBuf::from("/c")];
        to_holm(
            "XdndEnter",
            [peer.w, 5 << 24, peer.a("text/uri-list"), 0, 0],
        );
        to_holm("XdndPosition", [peer.w, 0, (350 << 16) | 20, 0, copy]);
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::DragEntered { .. })),
            PlatformEvent::DragEntered {
                paths: paths.clone(),
                from_holm: false
            }
        );
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::DragOver { .. })),
            PlatformEvent::DragOver { point: (50, 20) }
        );
        let st = peer.next("XdndStatus");
        assert_eq!((st[0], st[1] & 1, st[4]), (notch, 1, copy));
        // A second position: no second enter.
        to_holm("XdndPosition", [peer.w, 0, (360 << 16) | 25, 0, copy]);
        assert_eq!(
            wait(&rx, |e| matches!(
                e,
                PlatformEvent::DragOver { .. } | PlatformEvent::DragEntered { .. }
            )),
            PlatformEvent::DragOver { point: (60, 25) }
        );
        to_holm("XdndDrop", [peer.w, 0, 0, 0, 0]);
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::DropOffered { .. })),
            PlatformEvent::DropOffered {
                paths,
                point: (60, 25),
                from_holm: false
            }
        );
        let f = peer.next("XdndFinished");
        assert_eq!((f[0], f[1] & 1), (notch, 1));
        // A drag that leaves.
        to_holm(
            "XdndEnter",
            [peer.w, 5 << 24, peer.a("text/uri-list"), 0, 0],
        );
        to_holm("XdndPosition", [peer.w, 0, (310 << 16) | 5, 0, copy]);
        wait(&rx, |e| matches!(e, PlatformEvent::DragEntered { .. }));
        to_holm("XdndLeave", [peer.w, 0, 0, 0, 0]);
        wait(&rx, |e| *e == PlatformEvent::DragLeft);
    }

    #[test]
    fn k10_drag_out_dropped_and_cancelled_by_escape() {
        let _k = keys_lock();
        let _d = watchdog("k10_drag_out_dropped_and_cancelled_by_escape");
        let (p, rx) = start();
        let peer = xdnd_peer(b"", (600, 300, 200, 100));
        run("xdotool", &["mousemove", "50", "550", "mousedown", "1"]);
        p.start_drag(vec![PathBuf::from("/tmp/x y"), PathBuf::from("/tmp/z")])
            .unwrap();
        run("xdotool", &["mousemove", "700", "350"]);
        peer.next("XdndEnter");
        peer.next("XdndPosition");
        run("xdotool", &["mouseup", "1"]);
        assert_eq!(
            wait(&rx, |e| matches!(e, PlatformEvent::DropDone { .. })),
            PlatformEvent::DropDone {
                taken: true,
                accepted: true
            }
        );
        assert_eq!(
            peer.got.recv_timeout(Duration::from_secs(1)).unwrap(),
            b"file:///tmp/x%20y\r\nfile:///tmp/z\r\n"
        );
        // Escape cancels: a leave to the target, no `EscapePressed`.
        run("xdotool", &["mousedown", "1"]);
        p.start_drag(vec![PathBuf::from("/tmp/z")]).unwrap();
        peer.next("XdndEnter");
        run("xdotool", &["key", "Escape"]);
        let seen = std::cell::RefCell::new(Vec::new());
        let done = wait(&rx, |e| {
            seen.borrow_mut().push(e.clone());
            matches!(e, PlatformEvent::DropDone { .. })
        });
        assert_eq!(
            done,
            PlatformEvent::DropDone {
                taken: false,
                accepted: false
            }
        );
        peer.next("XdndLeave");
        run("xdotool", &["mouseup", "1"]);
        none_within(&rx, Duration::from_millis(300), |e| {
            *e == PlatformEvent::EscapePressed
        });
        assert!(!seen.borrow().contains(&PlatformEvent::EscapePressed));
    }
}

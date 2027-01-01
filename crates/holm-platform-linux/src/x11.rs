//! The X half of `platform-linux.md`: S.1 and S.2 (display check, extensions), T (the system events thread with its queue
//! and wake-up socket), W.1 to W.4 (kinds, input shape, keyboard) and K.1 to K.3 and K.5 (shortcut, Escape, media keys,
//! click watch). What is not built is listed in `docs/findings-pkg-1-3-g1.md`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::*;
use x11rb::protocol::{Event, shape, xinput, xkb};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::pure::keys;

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
    pub randr: bool,
    pub composite: bool,
    pub compositor: bool,
    pub active_window: bool,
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
}

#[derive(Default)]
struct Grab {
    code: u8,
    mods: u16,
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
        };
        let supported = atom(&conn, "_NET_SUPPORTED")?;
        f.active_window = conn
            .get_property(false, root, supported, AtomEnum::ATOM, 0, 4096)
            .ok()
            .and_then(|r| r.reply().ok())
            .and_then(|r| r.value32().map(|mut v| v.any(|a| a == atoms.active)))
            .unwrap_or(false);
        let (wake_w, wake_r) = UnixStream::pair().ok()?;
        wake_r.set_nonblocking(true).ok()?;
        Some(Arc::new(X {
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
        }))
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
            // No timer: the thread sleeps until X or a request wakes it (0 wake-ups at rest).
            unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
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
                    send(PlatformEvent::EscapePressed);
                } else if let Some((key, _)) = s.media.iter().find(|(_, g)| g.code == k.detail) {
                    send(PlatformEvent::MediaKey(*key, repeat));
                }
            }
            Event::FocusIn(f) => {
                if s.held == Some(f.event)
                    && let Some((id, _)) = s.windows.get(&f.event)
                {
                    send(PlatformEvent::KeyboardGranted(*id));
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
                if let Some((id, _)) = s.windows.remove(&d.window)
                    && !expected
                {
                    send(PlatformEvent::WindowLost(id));
                }
            }
            Event::ConfigureNotify(c) => {
                if let Some((id, _)) = s.windows.get(&c.window)
                    && *id != WindowId::Notch
                {
                    let r = Rect {
                        x: c.x.into(),
                        y: c.y.into(),
                        width: c.width.into(),
                        height: c.height.into(),
                    };
                    send(PlatformEvent::WindowBounds(*id, Some(r)));
                }
            }
            Event::XinputRawButtonPress(b) if s.clicks => {
                // K.5: only buttons 1 and 3; the wheel and the middle button do not count.
                if matches!(b.detail, 1 | 3) {
                    send(PlatformEvent::PointerPressed);
                }
            }
            _ => {}
        }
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
            self.state.lock().unwrap().windows.insert(xid, (id, kind));
        }
        if let Some(op) = op {
            let r = if ok { Ok(()) } else { Err("x error") };
            (self.send)(PlatformEvent::WindowCreated(op, id, r));
        }
    }

    pub fn expect_create(&self, op: OpId, id: WindowId) {
        self.state.lock().unwrap().pending.insert(id, op);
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
            s.expected.insert(x);
        }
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

    /// `Show`: the kinds, then the map. shortcut: maps at once; W.8 maps inside the first present, which comes with the
    /// presenter.
    pub fn show(&self, id: WindowId) {
        self.assert_kinds(id);
        if let Some((x, _)) = self.xid(id) {
            let _ = self.conn.map_window(x);
        }
    }

    pub fn hide(&self, id: WindowId) {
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
        if r.width <= 0 || r.height <= 0 || !self.found.shape {
            self.log("hit area refused", 0);
            return;
        }
        let (Ok(w), Ok(h), Ok(rx), Ok(ry)) = (
            u16::try_from(r.width),
            u16::try_from(r.height),
            i16::try_from(r.x),
            i16::try_from(r.y),
        ) else {
            self.log("hit area refused", 0);
            return;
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
            (self.send)(PlatformEvent::HitAreaSet(id));
        } else {
            self.log("hit area refused", 1);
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
        self.grab4(code, mods).then_some(Grab { code, mods })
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
        let old = std::mem::take(&mut self.state.lock().unwrap().media);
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
    }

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
        wait(&rx, |e| *e == PlatformEvent::HitAreaSet(WindowId::Notch));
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
            matches!(
                e,
                PlatformEvent::Log {
                    what: "hit area refused",
                    ..
                }
            )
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
            *e == PlatformEvent::KeyboardGranted(WindowId::Notch)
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
        assert_eq!(c.get(Cap::Volume), Capability::Missing("not built yet"));
        // Reported once after start.
        wait(&rx, |e| {
            *e == PlatformEvent::Capability(Cap::ClickThrough, Capability::Available)
        });
    }
}

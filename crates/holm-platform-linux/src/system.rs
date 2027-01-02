//! The half that talks to the system. Built so far: the `LinuxPlatform` value, start at sign-in (F.1) and the plain
//! names of F.7; every other call answers `Unsupported` and its capability is `Missing` (`docs/findings-pkg-1-3.md`).

use std::ffi::CStr;
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use holm_base::msg::{CallQueues, OpId, WorkerId};
use holm_platform::*;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::dbus as bus;
use crate::pure::{autostart, caps, media, sys};
use crate::x11::X;

/// `decode_png` of `holm` (`crates.md` rule 5).
pub type DecodePng = fn(&[u8]) -> Option<Picture>;

const NOT_BUILT: Capability = Capability::Missing("not built yet");

pub struct LinuxPlatform {
    send: EventSender,
    /// The backend's one X connection (S.1); `None` without an X server.
    pub(crate) x: Option<Arc<X>>,
    threads: Option<Arc<dyn Threads>>,
    autostart_file: PathBuf,
    /// `<command>` of this running program; `None` when its path has CR, LF, NUL or is not UTF-8.
    command: Option<String>,
    /// `/sys/class/power_supply` (D.1); tests point it at a fixture folder.
    power_root: PathBuf,
    /// Bus addresses (B); tests give private buses.
    buses: bus::Addresses,
    /// The threads of the wanted D-Bus topics (B.2); dropping one ends it.
    topics: Mutex<HashMap<Topic, Vec<bus::Running>>>,
    /// logind for the whole run (D.2), from `start_system_events`.
    logind: Mutex<Option<bus::Running>>,
    /// The sound client (P); `libpulse` is loaded at its first use.
    sound: crate::sound::Sound,
    /// S.3: whether `libpulse.so.0` loads, checked once.
    libpulse: std::sync::OnceLock<bool>,
    /// D.4: the netlink watch for the whole run, from `start_system_events`; its count goes up on every change.
    net: Mutex<Option<crate::devices::NetWatch>>,
    pub(crate) net_changes: Arc<std::sync::atomic::AtomicU64>,
    /// C.1: the write end of the camera watcher's stop pipe while `Privacy` is wanted; dropping it ends the watcher.
    camera_stop: std::sync::Mutex<Option<std::os::fd::OwnedFd>>,
    /// N: the worker of the `Notifications` topic while wanted, and what it keeps per app.
    notify_stop: std::sync::Mutex<Option<Arc<crate::bus::Stop>>>,
    kept: crate::bus::Shared,
    /// For tests: another session bus address than the environment's.
    pub bus_addr: Option<String>,
    /// C.5: the camera session of the call while open, where its frames go (the call's `queues`, made by `holm`),
    /// and the `decode_jpeg` for MJPEG cameras.
    camera: std::sync::Mutex<Option<crate::cam::Session>>,
    pub camera_sink: Option<Arc<dyn Fn(Picture) + Send + Sync>>,
    pub jpeg: Option<crate::cam::DecodeJpeg>,
    /// `decode_png` handed in by `holm` (`crates.md` rule 5); without it logos and Wayland pictures are none.
    pub png: Option<DecodePng>,
    /// W.9: the reduced-motion watch was started.
    motion: std::sync::atomic::AtomicBool,
}

impl LinuxPlatform {
    pub fn new(send: EventSender) -> Self {
        let home = home();
        let file = autostart::file(std::env::var("XDG_CONFIG_HOME").ok().as_deref(), &home);
        // current_exe reads /proc/self/exe, the resolved path formats-files.md 11.3 asks for.
        let exe = std::env::current_exe().ok();
        let command = exe
            .as_deref()
            .and_then(Path::to_str)
            .and_then(|p| autostart::command(&[p]));
        Self::with_autostart(send, file, command)
    }

    /// For tests: another file and command.
    pub fn with_autostart(
        send: EventSender,
        autostart_file: PathBuf,
        command: Option<String>,
    ) -> Self {
        LinuxPlatform {
            send: send.clone(),
            x: None,
            threads: None,
            autostart_file,
            command,
            power_root: PathBuf::from("/sys/class/power_supply"),
            buses: bus::Addresses::default(),
            topics: Mutex::new(HashMap::new()),
            logind: Mutex::new(None),
            sound: crate::sound::Sound::new(send.clone(), None),
            libpulse: std::sync::OnceLock::new(),
            net: Mutex::new(None),
            net_changes: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            camera_stop: std::sync::Mutex::new(None),
            notify_stop: std::sync::Mutex::new(None),
            kept: Default::default(),
            bus_addr: None,
            png: None,
            motion: Default::default(),
            camera: std::sync::Mutex::new(None),
            camera_sink: None,
            jpeg: None,
        }
    }

    /// For tests: private buses.
    pub fn with_buses(mut self, buses: bus::Addresses) -> Self {
        self.bus_addr = buses.session.clone();
        self.buses = buses;
        self
    }

    /// For tests: a private sound server (`unix:<path>`).
    pub fn with_sound_server(mut self, server: &str) -> Self {
        self.sound = crate::sound::Sound::new(self.send.clone(), Some(server.to_string()));
        self
    }

    /// D.2: logind on the system bus for the whole run; D.4: the netlink socket for the whole run. The program calls
    /// this right after it makes the platform.
    pub fn start_system_events(&self) {
        let h = bus::Logind::new(self.send.clone());
        *self.logind.lock().unwrap() = Some(bus::run(self.buses.clone(), true, h));
        let (send, n) = (self.send.clone(), self.net_changes.clone());
        *self.net.lock().unwrap() = crate::devices::NetWatch::start(
            crate::devices::netlink_socket(),
            crate::devices::adapters,
            move |_| {
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                send(PlatformEvent::NetworkChanged);
            },
        );
    }

    fn has_libpulse(&self) -> bool {
        *self
            .libpulse
            .get_or_init(|| crate::devices::library_loads("libpulse.so.0"))
    }

    /// A sound effect runs when its capability is not `Missing` (T).
    fn on_sound(&self, cap: Cap, f: impl FnOnce(&crate::sound::Sound)) -> Done {
        let mut c = Capabilities::all(Capability::Available);
        if !self.has_libpulse() {
            return Err(Unsupported);
        }
        self.sound.fix_capabilities(&mut c);
        if matches!(c.get(cap), Capability::Missing(_)) {
            return Err(Unsupported);
        }
        f(&self.sound);
        Ok(None)
    }

    /// An effect that needs the bus runs on its own thread, so the caller never waits for D-Bus (B.5: 5 s a call).
    fn on_bus(&self, f: impl FnOnce(&bus::Addresses, &EventSender) + Send + 'static) -> Done {
        let (a, send) = (self.buses.clone(), self.send.clone());
        std::thread::spawn(move || f(&a, &send));
        Ok(None)
    }

    /// For tests: another power supply folder.
    pub fn with_power_root(mut self, root: PathBuf) -> Self {
        self.power_root = root;
        self
    }

    /// `start` (S.1, T): after `check_display` the program calls this; it opens the backend's own X connection and
    /// starts the system events thread. `display` `None` reads `DISPLAY`.
    pub fn start(send: EventSender, threads: Arc<dyn Threads>, display: Option<&str>) -> Self {
        let mut p = Self::new(send.clone());
        p.x = X::open(display, send);
        if let Some(x) = &p.x {
            x.spawn(&*threads);
        }
        p.threads = Some(threads);
        p.start_system_events();
        for (cap, v) in p.capabilities().iter() {
            (p.send)(PlatformEvent::Capability(cap, v));
        }
        p
    }

    /// W.8 `present(buffer, offset, changed rectangles)` of a window, on the main thread: `buffer` is premultiplied
    /// BGRA of `area`'s size, `area` its place in the box, `changed` relative to the buffer.
    pub fn present(
        &self,
        window: WindowId,
        buffer: &[u8],
        area: Rect,
        changed: &[Rect],
    ) -> crate::x11::Presented {
        match &self.x {
            Some(x) => x.present(window, buffer, area, changed),
            None => crate::x11::Presented::Failed,
        }
    }

    /// `decode_png` of `start` (`crates.md` rule 5), for clipboard pictures (K.7).
    pub fn set_decode_png(&self, d: crate::x11::DecodePng) {
        if let Some(x) = &self.x {
            x.set_decode_png(d);
        }
    }

    /// W.1: the program hands the X id of a window it built (`raw-window-handle`), with its id and kind.
    pub fn adopt_window(&self, xid: u32, window: WindowId, kind: WindowKind) {
        if let Some(x) = &self.x {
            let _ = x.push(move |x| x.adopt(xid, window, kind));
        }
    }

    /// W.1: called before the program drops a window it adopted.
    pub fn forget_window(&self, window: WindowId) {
        if let Some(x) = &self.x {
            let _ = x.push(move |x| x.forget(window));
        }
    }

    /// C.1: `Privacy` wanted starts the `inotify` watcher of `/dev` on its own thread; unwanted drops its stop pipe.
    fn want_camera(&self, on: bool) -> Done {
        let mut stop = self.camera_stop.lock().unwrap_or_else(|e| e.into_inner());
        if !on {
            *stop = None;
            return Ok(None);
        }
        if !matches!(
            self.capabilities().get(Cap::CameraMonitor),
            Capability::Available
        ) {
            return Err(Unsupported);
        }
        if stop.is_some() {
            return Ok(None);
        }
        let mut fds = [0; 2];
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(Unsupported);
        }
        let (r, w) = unsafe {
            (
                std::os::fd::OwnedFd::from_raw_fd(fds[0]),
                std::os::fd::OwnedFd::from_raw_fd(fds[1]),
            )
        };
        let send = self.send.clone();
        let body = move || {
            let at = crate::sense::CameraPlaces {
                dev: "/dev".into(),
                proc_root: "/proc".into(),
                own_pid: std::process::id(),
                uid: unsafe { libc::getuid() },
            };
            let _ = crate::sense::watch_camera(&at, std::os::fd::AsFd::as_fd(&r), wall_now, |l| {
                send(PlatformEvent::Camera(l))
            });
        };
        // shortcut: a plain thread until `WorkerId` names a camera watcher; it ends when the pipe closes.
        std::thread::Builder::new()
            .name("holm-camera".into())
            .spawn(body)
            .map_err(|_| Unsupported)?;
        *stop = Some(w);
        Ok(None)
    }

    /// N.1, N.4: `Notifications` wanted starts the bus worker; unwanted stops it and clears badges, logos and icons (N.3).
    fn want_notifications(&self, on: bool) -> Done {
        let mut stop = self.notify_stop.lock().unwrap_or_else(|e| e.into_inner());
        if !on {
            if let Some(s) = stop.take() {
                s.stop();
            }
            *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            return Ok(None);
        }
        if self.session_bus().is_none() {
            return Err(Unsupported);
        }
        if stop.is_some() {
            return Ok(None);
        }
        let s = Arc::new(crate::bus::Stop::default());
        let (addr, send, kept, st) = (
            self.bus_addr.clone(),
            self.send.clone(),
            self.kept.clone(),
            s.clone(),
        );
        // shortcut: a plain thread until `WorkerId` names the D-Bus thread; it ends when `Stop` is set.
        std::thread::Builder::new()
            .name("holm-dbus".into())
            .spawn(move || {
                crate::bus::run(addr, send, kept, st, Arc::new(|| net_ticks(wall_now())))
            })
            .map_err(|_| Unsupported)?;
        *stop = Some(s);
        Ok(None)
    }

    /// C.5: opens the first camera and starts its session thread; an unplugged camera later sends `Missing`.
    fn open_camera(&self, op: OpId) -> CallDeviceResult {
        let mut slot = self.camera.lock().unwrap_or_else(|e| e.into_inner());
        *slot = None;
        let cam = match crate::cam::open(Path::new("/dev")) {
            Ok(c) => c,
            Err(r) => return r,
        };
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (st, send, jpeg) = (stop.clone(), self.send.clone(), self.jpeg);
        let sink = self.camera_sink.clone().unwrap_or_else(|| Arc::new(|_| {}));
        let body = move || {
            if crate::cam::stream(cam, &st, jpeg, &*sink).is_err() {
                send(PlatformEvent::CallDevice(
                    op,
                    CallDevice::Camera,
                    CallDeviceResult::Missing,
                ));
            }
        };
        // shortcut: a plain thread until `WorkerId` names the call's device sessions.
        if std::thread::Builder::new()
            .name("holm-camera-call".into())
            .spawn(body)
            .is_err()
        {
            return CallDeviceResult::Failed;
        }
        *slot = Some(crate::cam::Session { stop });
        CallDeviceResult::Opened
    }

    /// The session bus address: the handed-in one, `DBUS_SESSION_BUS_ADDRESS`, or `$XDG_RUNTIME_DIR/bus`.
    fn session_bus(&self) -> Option<String> {
        self.bus_addr
            .clone()
            .or_else(|| std::env::var("DBUS_SESSION_BUS_ADDRESS").ok())
            .or_else(|| {
                let d = std::env::var("XDG_RUNTIME_DIR").ok()?;
                Path::new(&d)
                    .join("bus")
                    .exists()
                    .then(|| format!("unix:path={d}/bus"))
            })
    }

    /// K.11: one portal dialog on its own thread (it waits for the user); no portal answers with no path.
    fn pick(&self, op: OpId, which: crate::portal::Pick) -> Done {
        let addr = self.session_bus().ok_or(Unsupported)?;
        let parent = self
            .x
            .as_ref()
            .and_then(|x| x.window_xid(WindowId::Notch))
            .map_or(String::new(), |w| format!("x11:{w:x}"));
        let send = self.send.clone();
        let token = format!("holm{}", op.0);
        // shortcut: a plain thread per dialog until `WorkerId` names the D-Bus thread.
        std::thread::Builder::new()
            .name("holm-portal".into())
            .spawn(move || {
                let paths = crate::portal::pick(Some(&addr), which, &parent, &token);
                send(crate::portal::answer(op, which, paths));
            })
            .map_err(|_| Unsupported)?;
        Ok(None)
    }

    /// W.9: the first `Want(Front, true)` starts the reduced-motion watch once.
    fn start_motion(&self) {
        use std::sync::atomic::Ordering;
        let Some(addr) = self.session_bus() else {
            return;
        };
        if self.motion.swap(true, Ordering::SeqCst) {
            return;
        }
        let send = self.send.clone();
        // shortcut: a plain thread for the run until `WorkerId` names the D-Bus thread.
        let _ = std::thread::Builder::new()
            .name("holm-motion".into())
            .spawn(move || crate::portal::reduced_motion(Some(addr), send));
    }

    fn on_x(&self, cap: Cap, job: impl FnOnce(&X) + Send + 'static) -> Done {
        match (&self.x, self.capabilities().get(cap)) {
            (Some(x), Capability::Available | Capability::Limited(_)) => x.push(job),
            _ => Err(Unsupported),
        }
    }

    fn autostart_write(&self, on: bool) -> Result<(), ()> {
        let dir = self.autostart_file.parent().ok_or(())?;
        let name = c_name(self.autostart_file.file_name().ok_or(())?)?;
        if !dir.exists() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(drop)?;
        }
        // A link in place of the folder refuses (O_NOFOLLOW); everything below goes through this handle.
        let d = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(dir)
            .map_err(drop)?;
        match lstat_at(&d, &name) {
            Some(m) if m == libc::S_IFLNK => return Err(()),
            None if !on => return Ok(()),
            _ => {}
        }
        if !on {
            return check(unsafe { libc::unlinkat(d.as_raw_fd(), name.as_ptr(), 0) });
        }
        let text = autostart::entry(self.command.as_deref().ok_or(())?);
        let tmp = c_name(format!("holm.desktop.{:012x}.tmp", random48()).as_ref())?;
        let fd = unsafe {
            libc::openat(
                d.as_raw_fd(),
                tmp.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(());
        }
        let mut f = unsafe { File::from_raw_fd(fd) };
        let written = f
            .write_all(text.as_bytes())
            .and_then(|_| f.sync_all())
            .is_ok()
            && check(unsafe {
                libc::renameat(d.as_raw_fd(), tmp.as_ptr(), d.as_raw_fd(), name.as_ptr())
            })
            .is_ok();
        if !written {
            unsafe { libc::unlinkat(d.as_raw_fd(), tmp.as_ptr(), 0) };
            return Err(());
        }
        Ok(())
    }

    fn autostart_is_on(&self) -> bool {
        let Some(cmd) = &self.command else {
            return false;
        };
        let mut text = String::new();
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&self.autostart_file)
            .and_then(|mut f| f.read_to_string(&mut text))
            .is_ok()
            && autostart::is_on(&text, cmd)
    }
}

fn is_wayland() -> bool {
    caps::is_wayland(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
    )
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn c_name(s: &std::ffi::OsStr) -> Result<std::ffi::CString, ()> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(s.as_bytes()).map_err(drop)
}

fn check(r: libc::c_int) -> Result<(), ()> {
    if r == 0 { Ok(()) } else { Err(()) }
}

/// The file type bits of `name` in `dir`, links not followed; `None` when it does not exist (or cannot be read).
fn lstat_at(dir: &File, name: &CStr) -> Option<libc::mode_t> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let r = unsafe {
        libc::fstatat(
            dir.as_raw_fd(),
            name.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    (r == 0).then_some(st.st_mode & libc::S_IFMT)
}

/// `Wall`: milliseconds since 1970 UTC.
fn wall_now() -> holm_base::msg::Wall {
    holm_base::msg::Wall(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
    )
}

/// The box around all screens in device pixels (C.2).
fn desktop_box(all: &[Screen]) -> crate::pure::capture::Box2 {
    let x0 = all.iter().map(|s| s.x).min().unwrap_or(0);
    let y0 = all.iter().map(|s| s.y).min().unwrap_or(0);
    let x1 = all.iter().map(|s| s.x + s.width).max().unwrap_or(0);
    let y1 = all.iter().map(|s| s.y + s.height).max().unwrap_or(0);
    crate::pure::capture::Box2 {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// Holm's private temp folder (C.2): `$XDG_RUNTIME_DIR/holm`, else `/tmp/holm-<uid>`, made 0700 and owned by us.
fn private_temp() -> PathBuf {
    let uid = unsafe { libc::getuid() };
    let d = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|d| d.starts_with('/'))
        .map_or_else(
            || PathBuf::from(format!("/tmp/holm-{uid}")),
            |d| Path::new(&d).join("holm"),
        );
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&d);
    // A folder someone else made, or a link, is not used: the tools then write nowhere and the chain goes on.
    match std::fs::symlink_metadata(&d) {
        Ok(m) if m.is_dir() && std::os::unix::fs::MetadataExt::uid(&m) == uid => {
            let _ =
                std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o700));
            d
        }
        _ => PathBuf::from("/nonexistent/holm"),
    }
}

/// A program clock value as .NET UTC ticks (N.2 `ticks`).
fn net_ticks(w: holm_base::msg::Wall) -> i64 {
    w.0 * 10_000 + holm_base::time::UNIX_TICKS
}

/// 48 bits for a helper name; not a secret, the name only has to be new (`O_EXCL` refuses a clash).
fn random48() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish() & 0xffff_ffff_ffff
}

/// Login name and full name field of the effective user (`getpwuid_r`).
fn passwd() -> Option<(String, String)> {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let r = unsafe {
        libc::getpwuid_r(
            libc::geteuid(),
            &mut pw,
            buf.as_mut_ptr(),
            buf.len(),
            &mut out,
        )
    };
    if r != 0 || out.is_null() || pw.pw_name.is_null() {
        return None;
    }
    let s = |p: *const libc::c_char| {
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    Some((s(pw.pw_name), s(pw.pw_gecos)))
}

// P.3 to P.9: each effect is handed to the sound client, which answers on the library thread.
impl AudioControl for LinuxPlatform {
    fn set_volume(&self, level: f32) -> Done {
        self.on_sound(Cap::Volume, |s| s.set_volume(level))
    }
    fn set_mute(&self, on: bool) -> Done {
        self.on_sound(Cap::Volume, |s| s.set_mute(on))
    }
    fn set_app_volume(&self, app: String, level: f32) -> Done {
        self.on_sound(Cap::AppVolume, |s| s.set_app_volume(app, level))
    }
    fn set_app_mute(&self, app: String, on: bool) -> Done {
        self.on_sound(Cap::AppVolume, |s| s.set_app_mute(app, on))
    }
    /// Always carried out; without library or server the answer is an empty list (P.3).
    fn read_outputs(&self) -> Done {
        self.sound.read_outputs();
        Ok(None)
    }
    fn choose_output(&self, op: OpId, id: String) -> Done {
        self.on_sound(Cap::ChooseOutput, |s| s.choose_output(op, id))
    }
    fn mute_mic(&self, op: OpId, on: bool) -> Done {
        self.on_sound(Cap::MicMute, |s| s.mute_mic(op, on))
    }
}

impl Power for LinuxPlatform {
    /// D.1: read on every `ReadPower`, on the calling thread (a few small files).
    fn read_power(&self) -> Done {
        let p = sys::battery(&self.power_root);
        (self.send)(PlatformEvent::Power {
            percent: p.percent,
            charging: p.charging,
            on_mains: p.on_mains,
        });
        Ok(None)
    }
}

/// K.10: on the system events thread until the drag ends.
impl DragDrop for LinuxPlatform {
    fn start_drag(&self, paths: Vec<PathBuf>) -> Done {
        self.on_x(Cap::Overlay, move |x| x.start_drag(paths))
    }
}

/// K.11: the file dialogs; the other shell effects are group 3's (F) and answer `Unsupported` until built.
impl Shell for LinuxPlatform {
    fn pick_files(&self, op: OpId) -> Done {
        self.pick(op, crate::portal::Pick::Files)
    }
    fn pick_program(&self, op: OpId) -> Done {
        self.pick(op, crate::portal::Pick::Program)
    }
    fn pick_design_file(&self, op: OpId) -> Done {
        self.pick(op, crate::portal::Pick::Design)
    }
    fn pick_code_file(&self, op: OpId) -> Done {
        self.pick(op, crate::portal::Pick::Code)
    }
}

/// K.7, K.8: on the system events thread, through Holm's hidden window.
impl Clipboard for LinuxPlatform {
    fn read_clipboard_formats(&self, op: OpId) -> Done {
        self.on_x(Cap::Clipboard, move |x| x.read_formats(op))
    }
    fn read_clipboard(&self, op: OpId, ask: ClipboardAsk) -> Done {
        self.on_x(Cap::Clipboard, move |x| x.read(op, ask))
    }
    fn write_clipboard(&self, op: OpId, content: ClipboardContent, mark: ClipboardMark) -> Done {
        self.on_x(Cap::Clipboard, move |x| x.write(op, content, mark))
    }
    fn clear_clipboard(&self, op: OpId, if_seq: u64) -> Done {
        self.on_x(Cap::Clipboard, move |x| x.clear(op, if_seq))
    }
}

impl OverlayWindow for LinuxPlatform {
    fn create(&self, op: OpId, window: WindowId, _kind: WindowKind) -> Done {
        // The handle arrives with adopt_window; WindowCreated answers then.
        self.on_x(Cap::Overlay, move |x| x.expect_create(op, window))
    }
    fn show(&self, window: WindowId) -> Done {
        self.on_x(Cap::Overlay, move |x| x.show(window))
    }
    fn hide(&self, window: WindowId) -> Done {
        self.on_x(Cap::Overlay, move |x| x.hide(window))
    }
    fn reassert_kinds(&self) -> Done {
        self.on_x(Cap::Overlay, X::reassert_all)
    }
    fn place(&self, window: WindowId, rect: Rect) -> Done {
        if let Some(x) = &self.x {
            x.note_place(window, rect);
        }
        self.on_x(Cap::Overlay, move |x| x.place(window, rect))
    }
    fn set_hit_rect(&self, window: WindowId, rect: Rect) -> Done {
        self.on_x(Cap::ClickThrough, move |x| x.set_hit_rect(window, rect))
    }
    fn take_keyboard(&self, window: WindowId) -> Done {
        self.on_x(Cap::Overlay, move |x| x.take_keyboard(window))
    }
    fn give_keyboard(&self, window: WindowId) -> Done {
        self.on_x(Cap::Overlay, move |x| x.give_keyboard(window))
    }
    fn destroy(&self, window: WindowId) -> Done {
        self.on_x(Cap::Overlay, move |x| x.forget(window))
    }
    // W.1: the program carries these out with winit; SetCorners, SetBackdrop and HighResTimer do nothing.
    fn activate(&self, _: WindowId) -> Done {
        Ok(None)
    }
    fn set_minimized(&self, _: WindowId, _: bool) -> Done {
        Ok(None)
    }
    fn set_maximized(&self, _: WindowId, _: bool) -> Done {
        Ok(None)
    }
    fn set_fullscreen(&self, _: WindowId, _: bool) -> Done {
        Ok(None)
    }
    fn begin_drag(&self, _: WindowId) -> Done {
        Ok(None)
    }
    fn set_corners(&self, _: WindowId, _: f32) -> Done {
        Ok(None)
    }
    fn set_backdrop(&self, _: WindowId, _: Backdrop) -> Done {
        Ok(None)
    }
    fn high_res_timer(&self, _: bool) -> Done {
        Ok(None)
    }
}

// Eject and text recognition run on the calling thread, as autostart does (gap 5 of docs/findings-pkg-1-3-g3.md).
impl Drives for LinuxPlatform {
    fn eject(&self, op: OpId, drive: String) -> Done {
        let r = crate::drives::eject(&crate::drives::Helpers::from_env(), &drive);
        (self.send)(PlatformEvent::Ejected(
            op,
            r.map_err(|e| crate::drives::static_reason(&e)),
        ));
        Ok(None)
    }
}

// A.4: a topic is always accepted; those of other groups are not built yet (docs/findings-pkg-1-3-g1.md).
impl Topics for LinuxPlatform {
    fn want(&self, topic: Topic, on: bool) -> Done {
        match topic {
            Topic::Front => {
                if on {
                    self.start_motion();
                }
                self.on_x(Cap::Screens, move |x| x.want_front(on))
            }
            Topic::CapsLock => self.on_x(Cap::CapsLock, move |x| x.want_caps(on)),
            Topic::Clipboard => self.on_x(Cap::Clipboard, move |x| x.watch_clipboard(on)),
            Topic::Privacy => {
                self.sound.want(topic, on);
                self.want_camera(on)
            }
            Topic::Volume | Topic::AppVolume | Topic::Loudness | Topic::Dictation => {
                self.sound.want(topic, on);
                Ok(None)
            }
            Topic::Notifications => self.want_notifications(on),
            _ => self.want_bus(topic, on),
        }
    }
}

impl Keyboard for LinuxPlatform {
    fn register_hot_key(&self, op: OpId, combo: HotKeyCombo) -> Done {
        self.on_x(Cap::HotKey, move |x| x.register_hot_key(op, &combo))
    }
    fn unregister_hot_key(&self) -> Done {
        self.on_x(Cap::HotKey, X::unregister_hot_key)
    }
    fn grab_escape(&self, on: bool) -> Done {
        self.on_x(Cap::Overlay, move |x| x.grab_escape(on))
    }
    fn watch_clicks(&self, on: bool) -> Done {
        self.on_x(Cap::ClickWatch, move |x| x.watch_clicks(on))
    }
    fn take_keys(&self, keys: KeySet) -> Done {
        self.on_x(Cap::MediaKeys, move |x| x.take_keys(keys))
    }
}

/// C.5: the camera of `OpenCallDevices`; microphone and speakers are group 3's (P) and answer `Failed` here.
impl AudioStreams for LinuxPlatform {
    /// C.5: the camera here; microphone and speakers go to the sound client (P.8).
    fn open_call_devices(&self, op: OpId, devices: Vec<CallDevice>, _queues: CallQueues) -> Done {
        let (cams, sound): (Vec<_>, Vec<_>) =
            devices.into_iter().partition(|d| *d == CallDevice::Camera);
        for d in cams {
            let r = self.open_camera(op);
            (self.send)(PlatformEvent::CallDevice(op, d, r));
        }
        if !sound.is_empty()
            && self
                .on_sound(Cap::Calls, |s| s.open_calls(op, sound.clone()))
                .is_err()
        {
            for d in sound {
                (self.send)(PlatformEvent::CallDevice(op, d, CallDeviceResult::Failed));
            }
        }
        Ok(None)
    }
    fn close_call_devices(&self, devices: Vec<CallDevice>) -> Done {
        let (cams, sound): (Vec<_>, Vec<_>) =
            devices.into_iter().partition(|d| *d == CallDevice::Camera);
        if !cams.is_empty() {
            *self.camera.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        if !sound.is_empty() {
            let _ = self.on_sound(Cap::Calls, |s| s.close_calls(sound));
        }
        Ok(None)
    }
}

impl Notifications for LinuxPlatform {
    /// N.1: answered at once; monitoring needs no permission.
    fn ask_notification_access(&self, op: OpId) -> Done {
        (self.send)(PlatformEvent::NotificationAccess(op, true));
        Ok(None)
    }
    /// N.1: ignored, no answer (the monitor sends each notification as it comes).
    fn refresh_notifications(&self, _: OpId) -> Done {
        Ok(None)
    }
    /// N.5 on a job: the kept logo, else found by `LogoPlaces` and decoded by the handed-in `decode_png`.
    fn app_logo(&self, op: OpId, app: String) -> Done {
        let (send, kept, png) = (self.send.clone(), self.kept.clone(), self.png);
        let job = move || {
            let lock = || kept.lock().unwrap_or_else(|e| e.into_inner());
            let known = lock().logo(&app);
            let logo = known.unwrap_or_else(|| {
                let icon = lock().icon(&app);
                let p = crate::sense::LogoPlaces::system(&home())
                    .find(&app, icon.as_deref())
                    .and_then(|b| png.and_then(|d| d(&b)));
                lock().keep_logo(&app, p.clone());
                p
            });
            send(PlatformEvent::Logo(op, logo));
        };
        // shortcut: a plain thread per logo until `Threads` offers a job pool to the backend.
        std::thread::Builder::new()
            .name("holm-logo".into())
            .spawn(job)
            .map_err(|_| Unsupported)?;
        Ok(None)
    }
}

impl Capture for LinuxPlatform {
    /// C.2: on X11 the X server; under Wayland the chain of `shot` on its own thread, the X server last ("X11 windows
    /// only"). Without a handed-in `decode_png` only the X server is asked.
    fn grab_screen(&self, op: OpId, screen: ScreenId) -> Done {
        let send = self.send.clone();
        let wayland = is_wayland();
        let chain = self.png.filter(|_| wayland).map(|png| crate::shot::Ways {
            path: std::env::var("PATH").unwrap_or_default(),
            bus: self.bus_addr.clone(),
            temp: private_temp(),
            png,
            portal_wait: Duration::from_secs(60),
        });
        let xa = self.x.clone();
        self.on_x(Cap::ScreenPicture, move |x| {
            let (id, s2) = (screen.clone(), send.clone());
            let from_x = move |x: &X| {
                let r = x.grab_screen(&id).map(|(p, r, s)| (p, r, s, wayland));
                s2(PlatformEvent::ScreenGrabbed(op, r));
            };
            let (Some(ways), Some(xa)) = (chain, xa) else {
                return from_x(x);
            };
            let all = x.screens();
            let Some(s) = all.iter().find(|s| s.id == screen).cloned() else {
                return from_x(x);
            };
            let desktop = desktop_box(&all);
            let job = move || {
                let token = format!("holm-shot-{:012x}", random48());
                let r = Rect {
                    x: s.x,
                    y: s.y,
                    width: s.width,
                    height: s.height,
                };
                match crate::shot::wayland(&ways, &s, desktop, &token) {
                    crate::shot::Shot::Got(p) => {
                        let scale =
                            crate::pure::capture::picture_scale(p.width, s.width, s.scaling) as f32;
                        send(PlatformEvent::ScreenGrabbed(op, Some((p, r, scale, false))));
                    }
                    crate::shot::Shot::Refused => send(PlatformEvent::ScreenGrabbed(op, None)),
                    crate::shot::Shot::Fallback => {
                        let _ = xa.push(from_x);
                    }
                }
            };
            // shortcut: a plain thread per grab until `Threads` offers a job pool to the backend.
            let _ = std::thread::Builder::new()
                .name("holm-shot".into())
                .spawn(job);
        })
    }
    fn read_text(&self, op: OpId, file: PathBuf) -> Done {
        let e = match crate::drives::read_text(&crate::drives::Helpers::from_env(), &file) {
            Ok(lines) => PlatformEvent::TextRead(op, lines),
            Err(f) => PlatformEvent::TextFailed(op, f),
        };
        (self.send)(e);
        Ok(None)
    }
}

impl LinuxPlatform {
    /// B.2: a D-Bus topic starts its thread when wanted and ends it when unwanted; other topics are accepted (A.4).
    fn want_bus(&self, topic: Topic, on: bool) -> Done {
        let mut t = self.topics.lock().unwrap();
        if !on {
            t.remove(&topic); // dropping the threads ends them
            return Ok(None);
        }
        if t.contains_key(&topic) {
            return Ok(None);
        }
        let (a, send) = (self.buses.clone(), self.send.clone());
        let started = match topic {
            Topic::Media => vec![bus::run(a, false, bus::Players::new(send))],
            Topic::Bluetooth => vec![bus::run(a, true, bus::Bluetooth::new(send))],
            Topic::Connectivity => vec![bus::run(
                a,
                true,
                bus::Online::new(send, self.net_changes.clone()),
            )],
            // D.1: read on every `ReadPower`; UPower's signal is not needed for that.
            _ => return Ok(None),
        };
        t.insert(topic, started);
        Ok(None)
    }
}

impl MediaControl for LinuxPlatform {
    fn media_command(&self, op: OpId, player: String, command: MediaCommand) -> Done {
        self.on_bus(move |a, send| {
            let ok = bus::once(a, false, |c| bus::command(c, &player, command)).unwrap_or(false);
            send(PlatformEvent::MediaCommandDone(op, ok));
        })
    }
    fn read_cover(&self, op: OpId, player: String) -> Done {
        self.on_bus(move |a, send| {
            let url = bus::once(a, false, |c| bus::art_url(c, &player)).flatten();
            let bytes = url.and_then(|u| match media::cover_address(&u) {
                media::CoverAddress::File(p) => crate::devices::read_cover_file(&p),
                media::CoverAddress::Data(b) => Some(b),
                media::CoverAddress::Https(_) | media::CoverAddress::None => None,
            });
            send(PlatformEvent::Cover(op, bytes));
        })
    }
    fn raise_player(&self, op: OpId, player: String) -> Done {
        self.on_bus(move |a, send| {
            let ok = bus::once(a, false, |c| bus::raise(c, &player)).unwrap_or(false);
            send(PlatformEvent::PlayerRaised(op, ok));
        })
    }
}

impl Bluetooth for LinuxPlatform {
    fn read_bluetooth(&self, op: OpId) -> Done {
        self.on_bus(move |a, send| send(bus::read_bluetooth(a, op)))
    }
    fn set_radio(&self, op: OpId, on: bool) -> Done {
        self.on_bus(move |a, send| {
            let ok = bus::once(a, true, |c| bus::bt_set_radio(c, on)).unwrap_or(false);
            send(PlatformEvent::RadioDone(op, ok));
        })
    }
    fn connect_device(&self, op: OpId, id: String, on: bool) -> Done {
        self.on_bus(move |a, send| {
            send(PlatformEvent::ConnectDone(op, bus::bt_connect(a, &id, on)))
        })
    }
}

// D.5 `ReadLink` is not built: it answers Unsupported (docs/findings-pkg-1-3-g2.md).
impl Connectivity for LinuxPlatform {}

impl Location for LinuxPlatform {
    fn ask_position(&self, op: OpId) -> Done {
        self.on_bus(move |a, send| {
            send(match bus::position(a, std::time::Duration::from_secs(12)) {
                Ok((lat, lon)) => PlatformEvent::PositionFound(op, lat, lon),
                Err(f) => PlatformEvent::PositionFailed(op, f),
            })
        })
    }
}

impl Autostart for LinuxPlatform {
    fn autostart(&self, op: OpId, on: bool) -> Done {
        let r = self.autostart_write(on).map(|_| on);
        (self.send)(PlatformEvent::AutostartDone(op, r));
        Ok(None)
    }
    fn autostart_read(&self) -> Done {
        (self.send)(PlatformEvent::AutostartState(self.autostart_is_on()));
        Ok(None)
    }
}

impl Plain for LinuxPlatform {
    /// D.4: the adapter list, also handed to `holm-net` for the nearby broadcast.
    fn adapters(&self) -> Vec<Adapter> {
        crate::devices::adapters()
    }
    // seal, open_sealed, open_foreign: the defaults answer NoSystemSeal (F.7); holm-data seals with secret.key.
    fn user_name(&self) -> Option<String> {
        passwd().map(|(login, gecos)| sys::user_name(&gecos, &login))
    }
    fn computer_name(&self) -> Option<String> {
        let mut buf = [0 as libc::c_char; 256];
        if unsafe { libc::gethostname(buf.as_mut_ptr(), buf.len()) } != 0 {
            return None;
        }
        buf[255] = 0;
        sys::computer_name(&unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy())
    }
    fn pointer_x(&self) -> Option<i32> {
        self.x.as_ref()?.pointer_x()
    }
    /// C.4, on the capturer's thread.
    fn grab_frame(&self, screen: &ScreenId) -> Option<Picture> {
        if matches!(
            self.capabilities().get(Cap::ScreenShare),
            Capability::Missing(_)
        ) {
            return None;
        }
        self.x.as_ref()?.grab_frame(screen)
    }
    fn known_folder(&self, which: KnownFolder) -> Option<PathBuf> {
        let home = home();
        let config = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|p| p.starts_with('/'));
        let dirs = config
            .map_or_else(|| home.join(".config"), PathBuf::from)
            .join("user-dirs.dirs");
        let text = std::fs::read_to_string(dirs).ok();
        let (downloads, pictures) = sys::user_dirs(text.as_deref(), &home);
        Some(match which {
            KnownFolder::Downloads => downloads,
            KnownFolder::Screenshots => pictures.join("Screenshots"),
        })
    }
}

impl Platform for LinuxPlatform {
    fn capabilities(&self) -> Capabilities {
        let mut c = Capabilities::all(NOT_BUILT);
        c.set(Cap::Autostart, Capability::Available);
        c.set(
            Cap::Battery,
            if crate::devices::has_battery(&self.power_root) {
                Capability::Available
            } else {
                Capability::Missing("no battery")
            },
        );
        if let Some(x) = &self.x {
            let f = x.found;
            let probe = caps::Probe {
                wayland: is_wayland(),
                compositor: f.compositor,
                shape: f.shape,
                xinput2: f.xinput2,
                xfixes: f.xfixes,
                xkb: f.xkb,
                active_window: f.active_window,
                // C.2's Wayland ways need the handed-in decoder.
                wayland_shot_tool: self.png.is_some() && {
                    let path = std::env::var("PATH").unwrap_or_default();
                    ["grim", "spectacle", "gnome-screenshot"]
                        .iter()
                        .any(|t| sys::find_helper(&path, t).is_some())
                },
                session_bus: self.png.is_some() && self.session_bus().is_some(),
                ..caps::Probe::default()
            };
            let all = caps::capabilities(&probe);
            // Only the X parts built in this package; the others stay "not built yet".
            for k in [
                Cap::Overlay,
                Cap::Transparency,
                Cap::ClickThrough,
                Cap::ClickWatch,
                Cap::HotKey,
                Cap::MediaKeys,
                Cap::Screens,
                Cap::FrontWindow,
                Cap::CapsLock,
                Cap::Clipboard,
                // C.2 (X11, and under Wayland the helpers and the portal), C.4.
                Cap::ScreenPicture,
                Cap::ScreenShare,
            ] {
                c.set(k, all.get(k));
            }
        }
        // C.5: a `/dev/video*` present; whether it streams is answered by `OpenCallDevices`.
        let video = std::fs::read_dir("/dev").is_ok_and(|d| {
            d.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("video"))
        });
        c.set(
            Cap::Camera,
            if video {
                Capability::Available
            } else {
                Capability::Missing("no camera")
            },
        );
        // C.1 watches `/dev` even while no camera is plugged in.
        c.set(
            Cap::CameraMonitor,
            if Path::new("/dev").is_dir() {
                Capability::Available
            } else {
                Capability::Missing("no camera")
            },
        );
        c.set(Cap::Secrets, Capability::Missing("secret.key is used"));
        // S.3: the D-Bus rows from the cheap checks; Online is always there (D.4).
        let env = |k| std::env::var(k).ok();
        let system_bus = self.buses.system.is_some()
            || crate::devices::system_bus(Path::new("/run/dbus/system_bus_socket"));
        let probe = caps::Probe {
            session_bus: self.buses.session.is_some()
                || crate::devices::session_bus(
                    env("DBUS_SESSION_BUS_ADDRESS").as_deref(),
                    env("XDG_RUNTIME_DIR").as_deref(),
                ),
            system_bus,
            bluetooth_adapter: crate::devices::bluetooth_adapter(
                system_bus,
                Path::new("/sys/class/bluetooth"),
            ),
            libpulse: self.has_libpulse(),
            handy: crate::devices::handy(&env("PATH").unwrap_or_default()),
            ..Default::default()
        };
        let table = caps::capabilities(&probe);
        for k in [
            Cap::Music,
            Cap::BadgeCounts,
            Cap::Sleep,
            Cap::BluetoothBatteries,
            Cap::BluetoothRadio,
            Cap::Location,
            Cap::Online,
            Cap::Volume,
            Cap::AppVolume,
            Cap::Loudness,
            Cap::Outputs,
            Cap::ChooseOutput,
            Cap::MicMute,
            Cap::Calls,
            Cap::CallSound,
            Cap::Dictation,
        ] {
            c.set(k, table.get(k));
        }
        self.sound.fix_capabilities(&mut c);
        // K.11: the portal is asked only when a dialog opens; a session bus is the cheap check (S.3).
        c.set(
            Cap::FileChooser,
            if self.session_bus().is_some() {
                Capability::Available
            } else {
                Capability::Missing("no file chooser portal")
            },
        );
        // N: badges and logos need the session bus; texts follow the monitor's last answer (N.1).
        let bus = if self.session_bus().is_some() {
            Capability::Available
        } else {
            Capability::Missing("no session bus")
        };
        let texts = self.kept.lock().unwrap_or_else(|e| e.into_inner()).access;
        c.set(Cap::Notifications, bus);
        c.set(
            Cap::NotificationTexts,
            texts
                .filter(|_| bus == Capability::Available)
                .unwrap_or(bus),
        );
        crate::drives::set_capabilities(&mut c, &std::env::var("PATH").unwrap_or_default());
        c
    }
    // The queue lives in the X value; requests of a dead thread are kept for the new one (T).
    fn clear(&self, _: WorkerId) {}
    fn restart(&self, worker: WorkerId) {
        if let (WorkerId::SystemEvents, Some(x), Some(t)) = (worker, &self.x, &self.threads) {
            x.spawn(&**t);
        }
    }
    fn cancel(&self, _: OpId) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};

    fn platform(file: PathBuf, cmd: &str) -> (LinuxPlatform, Arc<Mutex<Vec<PlatformEvent>>>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let send: EventSender = Arc::new(move |e| g.lock().unwrap().push(e));
        (
            LinuxPlatform::with_autostart(send, file, autostart::command(&[cmd])),
            got,
        )
    }

    fn op(n: u64) -> OpId {
        OpId(n)
    }

    /// C.1 wiring: `Privacy` wanted sends one `Camera` list at once (empty or not); unwanted stops the watcher.
    #[test]
    fn lnx_026_privacy_topic_sends_camera_list() {
        let (p, got) = platform(sys::temp("cam").join("x.desktop"), "/bin/holm");
        assert_eq!(p.want(Topic::Privacy, true), Ok(None));
        assert_eq!(
            p.want(Topic::Privacy, true),
            Ok(None),
            "a second want starts no second watcher"
        );
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !got
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, PlatformEvent::Camera(_)))
            && std::time::Instant::now() < end
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(p.want(Topic::Privacy, false), Ok(None));
        assert!(p.camera_stop.lock().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(300));
        // The sound client's microphone list also answers `Privacy`; only the camera lists count here.
        let g = got.lock().unwrap();
        let cams: Vec<_> = g
            .iter()
            .filter(|e| matches!(e, PlatformEvent::Camera(_)))
            .collect();
        assert_eq!(cams.len(), 1, "one list, from one watcher");
    }

    #[test]
    fn lnx_020_on_off_twice_and_percent_path() {
        let d = sys::temp("autostart");
        let file = d.join("cfg/autostart/holm.desktop");
        let (p, got) = platform(file.clone(), "/home/a b/50%$x\"");
        assert_eq!(p.autostart(op(1), true), Ok(None));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("Exec=\"/home/a b/50%%\\$x\\\"\"\n"));
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(file.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        p.autostart_read().unwrap();
        p.autostart(op(2), false).unwrap();
        assert!(!file.exists());
        p.autostart(op(3), false).unwrap();
        p.autostart_read().unwrap();
        let left: Vec<_> = std::fs::read_dir(file.parent().unwrap()).unwrap().collect();
        assert!(left.is_empty(), "no helper file left");
        assert_eq!(
            *got.lock().unwrap(),
            vec![
                PlatformEvent::AutostartDone(op(1), Ok(true)),
                PlatformEvent::AutostartState(true),
                PlatformEvent::AutostartDone(op(2), Ok(false)),
                PlatformEvent::AutostartDone(op(3), Ok(false)),
                PlatformEvent::AutostartState(false),
            ]
        );
    }

    #[test]
    fn lnx_020_links_and_unwritable_folder_refuse() {
        let d = sys::temp("autostart-links");
        let real = d.join("real");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(d.join("cfg")).unwrap();
        std::os::unix::fs::symlink(&real, d.join("cfg/autostart")).unwrap();
        let (p, got) = platform(d.join("cfg/autostart/holm.desktop"), "/opt/Holm/Holm");
        p.autostart(op(1), true).unwrap();
        assert!(!real.join("holm.desktop").exists(), "linked folder refused");

        let dir = d.join("own");
        std::fs::create_dir_all(&dir).unwrap();
        let target = d.join("elsewhere");
        std::fs::write(&target, "x").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("holm.desktop")).unwrap();
        let (q, got2) = platform(dir.join("holm.desktop"), "/opt/Holm/Holm");
        q.autostart(op(2), true).unwrap();
        q.autostart(op(3), false).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "x");
        assert!(
            std::fs::symlink_metadata(dir.join("holm.desktop")).is_ok(),
            "link left alone"
        );
        q.autostart_read().unwrap();

        let ro = d.join("ro");
        std::fs::create_dir_all(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o500)).unwrap();
        let (r, got3) = platform(ro.join("holm.desktop"), "/opt/Holm/Holm");
        r.autostart(op(4), true).unwrap();
        let root = unsafe { libc::geteuid() } == 0; // root writes anyway
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o700)).unwrap();

        assert_eq!(
            *got.lock().unwrap(),
            vec![PlatformEvent::AutostartDone(op(1), Err(()))]
        );
        assert_eq!(
            *got2.lock().unwrap(),
            vec![
                PlatformEvent::AutostartDone(op(2), Err(())),
                PlatformEvent::AutostartDone(op(3), Err(())),
                PlatformEvent::AutostartState(false),
            ]
        );
        if !root {
            assert_eq!(
                *got3.lock().unwrap(),
                vec![PlatformEvent::AutostartDone(op(4), Err(()))]
            );
        }
    }

    #[test]
    fn bad_program_path_writes_nothing() {
        let d = sys::temp("autostart-bad");
        let (p, got) = platform(d.join("a/holm.desktop"), "/a\nb");
        p.autostart(op(1), true).unwrap();
        assert!(!d.join("a/holm.desktop").exists());
        assert_eq!(
            *got.lock().unwrap(),
            vec![PlatformEvent::AutostartDone(op(1), Err(()))]
        );
    }

    #[test]
    fn lnx_032_names_and_no_system_seal() {
        let (p, _) = platform(PathBuf::from("/nonexistent/holm.desktop"), "/x");
        assert!(p.user_name().is_some_and(|n| !n.is_empty()));
        assert!(
            p.computer_name()
                .is_some_and(|n| !n.contains('.') && !n.is_empty())
        );
        assert_eq!(
            p.seal(b"Holm account", b"hello"),
            Err(SealError::NoSystemSeal)
        );
        assert_eq!(
            p.open_sealed(b"Holm account", b"hello"),
            Err(SealError::NoSystemSeal)
        );
        assert!(
            p.known_folder(KnownFolder::Screenshots)
                .is_some_and(|f| f.ends_with("Screenshots"))
        );
    }

    #[test]
    fn missing_capability_answers_unsupported() {
        let (p, _) = platform(PathBuf::from("/nonexistent/holm.desktop"), "/x");
        let c = p.capabilities();
        assert_eq!(c.get(Cap::ForeignDb), NOT_BUILT);
        assert_eq!(c.get(Cap::Autostart), Capability::Available);
        assert_eq!(p.read_link(op(1)), Err(Unsupported));
        assert_eq!(p.grab_screen(op(2), ScreenId::default()), Err(Unsupported));
    }

    #[test]
    fn lnx_018_read_power_from_folder_and_capability() {
        let d = sys::temp("power");
        let (p, got) = platform(PathBuf::from("/nonexistent/holm.desktop"), "/x");
        let p = p.with_power_root(d.clone());
        assert_eq!(
            p.capabilities().get(Cap::Battery),
            Capability::Missing("no battery")
        );
        assert_eq!(p.read_power(), Ok(None));
        std::fs::create_dir(d.join("BAT0")).unwrap();
        for (f, v) in [
            ("type", "Battery"),
            ("capacity", "41"),
            ("status", "Charging"),
        ] {
            std::fs::write(d.join("BAT0").join(f), v).unwrap();
        }
        assert_eq!(p.capabilities().get(Cap::Battery), Capability::Available);
        assert_eq!(p.read_power(), Ok(None));
        let got = got.lock().unwrap();
        assert!(matches!(
            got[0],
            PlatformEvent::Power {
                percent: None,
                charging: false,
                on_mains: true
            }
        ));
        assert!(matches!(
            got[1],
            PlatformEvent::Power {
                percent: Some(41),
                charging: true,
                on_mains: true
            }
        ));
    }

    #[test]
    fn lnx_018_real_sys_folder_answers() {
        let (p, got) = platform(PathBuf::from("/nonexistent/holm.desktop"), "/x");
        assert_eq!(p.read_power(), Ok(None));
        let want = sys::battery(Path::new("/sys/class/power_supply"));
        assert!(
            matches!(&got.lock().unwrap()[0], PlatformEvent::Power { percent, .. } if *percent == want.percent)
        );
    }
}

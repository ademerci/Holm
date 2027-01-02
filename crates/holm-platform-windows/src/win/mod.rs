//! The Windows half: the system calls of `platform-windows.md`. Every raw answer goes through `crate::pure`.
//! Built so far (docs/findings-pkg-1-2.md, *Not done*): capabilities, power, Start with Windows, opening and showing,
//! sounds, free space and path checks, sealed secrets, user and computer name, known folders, the pointer, the job pool,
//! the system events thread (power, session, hot key, clipboard, USB drives), the Bluetooth list, screen pictures,
//! connectivity and adapters, eject; group 1: screens, front window and reduced motion (C.3), volume, outputs and
//! microphone mute (C.6).

mod audio;
mod badges;
mod bt;
mod calldev;
mod calls;
mod clipboard;
mod com;
mod dialogs;
mod eject;
mod env;
mod front;
mod grab;
mod handy;
mod hook;
mod loopback;
mod media;
mod net;
mod overlay;
mod privacy;
pub mod procs;
mod sessions;
mod sqlite;
mod sys;
mod watch;
mod winrt;

pub use env::Locale;
pub use overlay::Presented;

use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use holm_base::msg::{CallQueues, OpId, WorkerId};
use holm_platform::*;

use crate::pool::{IDLE, Pool};
use crate::pure::dialogs::Pick;
use crate::pure::front::{Last, Names};
use crate::pure::screens::Screen;
use crate::pure::sqlite::{Cell, ForeignError};
use crate::pure::{audio as pa, autostart, caps::CapTable, keys, power, proxy::ProxyAnswer, shell};

/// The backend value (A.3). It holds no app state, only what was asked for and the last raw answers.
pub struct WindowsPlatform {
    events: EventSender,
    threads: Arc<dyn Threads>,
    caps: Mutex<CapTable>,
    last_power: Mutex<power::LastPower>,
    chime: Mutex<Option<&'static [u8]>>,
    /// The `Run` value name; tests use their own so they never touch a real Holm's entry.
    run_value: String,
    pool: Pool,
    wants: Mutex<sys::Wants>,
    /// Window *H* of the system events thread; 0 until it is up.
    h: AtomicIsize,
    bt_reading: Mutex<crate::pure::bluetooth::OneReading>,
    me: std::sync::Weak<WindowsPlatform>,
    names: Mutex<Names>,
    last_front: Mutex<Last<PlatformEvent>>,
    last_motion: Mutex<Last<bool>>,
    last_screens: Mutex<Last<PlatformEvent>>,
    /// The `ConsentStore` key the privacy watch reads; tests use their own.
    consent_root: String,
    /// The stop event of the privacy watch; 0 while it does not run.
    privacy_stop: AtomicIsize,
    /// The stop event of the notification database watch; 0 while it does not run.
    badges_stop: AtomicIsize,
    /// App logos asked for notifications (WIN-039).
    logos: Arc<Mutex<crate::pure::logos::Logos>>,
    /// The notification folder tests watch instead of the real one.
    #[cfg(test)]
    test_notif_dir: Mutex<Option<PathBuf>>,
    /// `RefreshNotifications` never runs twice at once.
    notifications_busy: Arc<Mutex<()>>,
    /// The stop flag of each open call device (C.22).
    call_stops: Mutex<std::collections::HashMap<CallDevice, calldev::Stop>>,
    #[cfg(test)]
    test_folders: Mutex<Vec<(KnownFolder, PathBuf)>>,
    /// The attached Holm windows (C.2).
    wins: Mutex<std::collections::HashMap<WindowId, overlay::Win>>,
    /// Their presenters, never touched by the subclass procedure.
    pres: Mutex<std::collections::HashMap<WindowId, overlay::Pres>>,
}

impl WindowsPlatform {
    /// `start` of A.3. Returns at once; registrations report later as events. One `Capability` event per name follows.
    pub fn start(events: EventSender, threads: Arc<dyn Threads>) -> Arc<Self> {
        Self::start_with_run_value(events, threads, autostart::VALUE)
    }

    /// As `start`, with another `Run` value name (tests).
    pub fn start_with_run_value(
        events: EventSender,
        threads: Arc<dyn Threads>,
        run_value: &str,
    ) -> Arc<Self> {
        Self::start_with(events, threads, run_value, privacy::CONSENT_STORE)
    }

    /// As `start`, with another `Run` value name and `ConsentStore` root (tests).
    pub(crate) fn start_with(
        events: EventSender,
        threads: Arc<dyn Threads>,
        run_value: &str,
        consent_root: &str,
    ) -> Arc<Self> {
        let p = Arc::new_cyclic(|me| WindowsPlatform {
            pool: Pool::new(threads.clone(), events.clone(), IDLE),
            events,
            threads,
            caps: Mutex::new(CapTable::new(first_caps())),
            last_power: Mutex::new(power::LastPower::default()),
            chime: Mutex::new(None),
            run_value: run_value.to_string(),
            wants: Mutex::default(),
            h: AtomicIsize::new(0),
            bt_reading: Mutex::default(),
            me: me.clone(),
            names: Mutex::default(),
            last_front: Mutex::default(),
            last_motion: Mutex::default(),
            last_screens: Mutex::default(),
            consent_root: consent_root.to_string(),
            privacy_stop: AtomicIsize::new(0),
            badges_stop: AtomicIsize::new(0),
            logos: Arc::default(),
            #[cfg(test)]
            test_notif_dir: Mutex::default(),
            notifications_busy: Arc::default(),
            call_stops: Mutex::default(),
            #[cfg(test)]
            test_folders: Mutex::default(),
            wins: Mutex::default(),
            pres: Mutex::default(),
        });
        for (cap, value) in p.capabilities().iter() {
            (p.events)(PlatformEvent::Capability(cap, value));
        }
        p.spawn_system_events();
        p
    }

    fn spawn_system_events(self: &Arc<Self>) {
        let me = self.clone();
        self.threads.spawn(
            WorkerId::SystemEvents,
            256 * 1024,
            Box::new(move || sys::run(me)),
        );
    }

    fn log(&self, what: &'static str, number: i64) {
        self.send(PlatformEvent::Log {
            area: "win",
            what,
            number,
        });
    }

    fn hwnd(&self) -> Option<HWND> {
        let h = self.h.load(Ordering::Acquire);
        (h != 0).then_some(HWND(h as *mut _))
    }

    /// Changes what was asked for and lets the system events thread match it (or its start does).
    fn ask(&self, f: impl FnOnce(&mut sys::Wants)) {
        f(&mut self.wants.lock().unwrap());
        if let Some(h) = self.hwnd() {
            let _ = unsafe { PostMessageW(Some(h), sys::SYNC, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Runs `job` on the system events thread (B.1); false, and `job` dropped, while the thread is not up.
    #[cfg_attr(not(test), allow(dead_code))] // shortcut: only the B.1 test uses it until C.6 notices and C.17/C.18 land
    fn on_system(&self, job: sys::Job) -> bool {
        let Some(h) = self.hwnd() else { return false };
        let raw = Box::into_raw(Box::new(job));
        if unsafe { PostMessageW(Some(h), sys::RUN, WPARAM(0), LPARAM(raw as isize)) }.is_err() {
            drop(unsafe { Box::from_raw(raw) });
            return false;
        }
        true
    }

    fn send(&self, e: PlatformEvent) {
        (self.events)(e);
    }

    fn set_cap(&self, cap: Cap, value: Capability) {
        if self.caps.lock().unwrap().set(cap, value) {
            self.send(PlatformEvent::Capability(cap, value));
        }
    }

    /// Runs one call that can take time on the job pool (*State*).
    fn job(&self, op: Option<OpId>, body: impl FnOnce() -> PlatformEvent + Send + 'static) -> Done {
        self.pool.submit(op, Box::new(move |_| body()));
        Ok(Some(WorkerId::Job))
    }

    fn send_power(&self) {
        let Some(raw) = calls::power_status() else {
            self.send(PlatformEvent::Log {
                area: "win",
                what: "power",
                number: calls::last_error(),
            });
            return;
        };
        let (e, cap) = power::power(raw);
        if let Some(c) = cap {
            self.set_cap(Cap::Battery, c);
        }
        if let Some(e) = self.last_power.lock().unwrap().changed(e) {
            self.send(e);
        }
    }

    /// The monitors of C.3, sent as `ScreensChanged` at `Want(Front)` and on each display change while wanted.
    pub fn screens(&self) -> Vec<Screen> {
        front::screens()
    }

    fn send_front(&self) {
        let e = front::front_window(None, &mut self.names.lock().unwrap());
        if let Some(e) = self.last_front.lock().unwrap().changed(e) {
            self.send(e);
        }
    }

    /// `ReducedMotion(!animations)` the first time and when the value changed.
    fn send_motion(&self) {
        if let Some(on) = front::animations_on()
            && let Some(on) = self.last_motion.lock().unwrap().changed(on)
        {
            self.send(PlatformEvent::ReducedMotion(!on));
        }
    }

    fn volume_event() -> PlatformEvent {
        let v = audio::volume();
        PlatformEvent::Volume {
            level: v.map(|v| v.0),
            muted: v.is_some_and(|v| v.1),
            cause: VolumeCause::Read,
        }
    }

    fn exe() -> String {
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    }
}

/// Plain functions of C.24, C.28 and C.29 that `Plain` of `holm-platform` does not name yet (findings 1).
impl WindowsPlatform {
    pub fn foreign_rows(
        &self,
        file: &std::path::Path,
        query: &str,
        key: Option<&str>,
    ) -> Result<Vec<Vec<Cell>>, ForeignError> {
        sqlite::foreign_rows(file, query, key)
    }
    pub fn proxy_lookup(&self, url: &str) -> ProxyAnswer {
        env::lookup(url)
    }
    pub fn locale(&self) -> Locale {
        env::locale()
    }
    pub fn offset_at(&self, wall: holm_base::msg::Wall) -> i32 {
        env::offset_at(wall)
    }
    pub fn mono_now(&self) -> holm_base::msg::Mono {
        env::mono_now()
    }
    pub fn process_info(&self, pid: u32) -> Option<procs::ProcessInfo> {
        procs::info(pid)
    }
    pub fn run_process(
        &self,
        program: &std::path::Path,
        args: &[String],
        folder: &std::path::Path,
        time_limit: std::time::Duration,
        output_limit: usize,
    ) -> procs::RunOutput {
        procs::run(program, args, folder, time_limit, output_limit)
    }

    /// A file dialog on a thread of its own, so no other thread waits for it.
    fn dialog(
        &self,
        pick: Pick,
        answer: impl FnOnce(Vec<PathBuf>) -> PlatformEvent + Send + 'static,
    ) -> Done {
        let events = self.events.clone();
        // shortcut: counted as a job thread, as `WorkerId` has no dialog name (findings 7).
        self.threads.spawn(
            WorkerId::Job,
            256 * 1024,
            Box::new(move || events(answer(dialogs::pick(pick)))),
        );
        Ok(Some(WorkerId::Job))
    }
}

/// `ReadFileFacts` for one path: links are not followed; `head` is empty for a folder or a link and absent if the
/// content could not be read.
fn file_facts(p: &std::path::Path) -> Option<FileFacts> {
    use std::io::Read;
    use std::os::windows::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).ok()?;
    let link = m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0;
    let folder = m.is_dir();
    let modified = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    let head = if link || folder {
        Some(Vec::new())
    } else {
        std::fs::File::open(p).ok().and_then(|f| {
            let mut b = Vec::with_capacity(256);
            f.take(256).read_to_end(&mut b).ok().map(|_| b)
        })
    };
    Some(FileFacts {
        size: m.len(),
        modified: holm_base::msg::Wall(modified),
        head,
        link,
        folder,
    })
}

impl Platform for WindowsPlatform {
    fn capabilities(&self) -> Capabilities {
        self.caps.lock().unwrap().get()
    }
    /// The system events thread keeps its asks in `wants`, so there is no queue to empty.
    fn clear(&self, _: WorkerId) {}
    fn restart(&self, worker: WorkerId) {
        if worker == WorkerId::SystemEvents {
            self.h.store(0, Ordering::Release);
            if let Some(me) = self.me.upgrade() {
                me.spawn_system_events();
            }
        }
    }
    fn cancel(&self, op: OpId) {
        self.pool.cancel(op);
    }
}

impl Topics for WindowsPlatform {
    fn want(&self, topic: Topic, on: bool) -> Done {
        match topic {
            // Send current value (D); the instant power notices are not registered yet (findings, Not done).
            Topic::Power => {
                self.ask(|w| w.power = on);
                if on {
                    self.send_power();
                }
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Clipboard => {
                self.ask(|w| w.clipboard = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Screenshots => {
                if matches!(
                    self.capabilities().get(Cap::ScreenPicture),
                    Capability::Missing(_)
                ) {
                    return Err(Unsupported);
                }
                self.ask(|w| w.shots = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Drives => {
                self.ask(|w| w.drives = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Front => {
                self.ask(|w| w.front = on);
                if on {
                    let e = crate::pure::screens::event(self.screens());
                    *self.last_screens.lock().unwrap() = Last::default();
                    if let Some(e) = self.last_screens.lock().unwrap().changed(e) {
                        self.send(e);
                    }
                    self.send_motion();
                    self.send_front();
                }
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Volume => {
                self.ask(|w| w.volume = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::AppVolume => {
                self.ask(|w| w.apps = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            // A thread of its own while wanted (C.17).
            Topic::Privacy => {
                if on {
                    if self.privacy_stop.load(Ordering::Acquire) == 0
                        && let Some(me) = self.me.upgrade()
                        && let Some(stop) = privacy::start(&me)
                    {
                        self.privacy_stop.store(stop, Ordering::Release);
                    }
                } else {
                    let stop = self.privacy_stop.swap(0, Ordering::AcqRel);
                    if stop != 0 {
                        privacy::stop(stop);
                    }
                }
                Ok(None)
            }
            // The database watch on a thread of its own while wanted (C.18).
            Topic::Notifications => {
                if on {
                    #[cfg(test)]
                    let dir = self.test_notif_dir.lock().unwrap().clone();
                    #[cfg(not(test))]
                    let dir = badges::folder();
                    if self.badges_stop.load(Ordering::Acquire) == 0
                        && let Some(me) = self.me.upgrade()
                        && let Some(dir) = dir
                        && let Some(stop) = badges::start(&me, dir)
                    {
                        self.badges_stop.store(stop, Ordering::Release);
                    }
                } else {
                    let stop = self.badges_stop.swap(0, Ordering::AcqRel);
                    if stop != 0 {
                        privacy::stop(stop);
                    }
                }
                Ok(None)
            }
            Topic::Dictation => {
                self.ask(|w| w.dictation = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Connectivity => {
                self.ask(|w| w.connectivity = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            // Only `DBT_DEVNODES_CHANGED` so far (findings-pkg-1-2-g2, radio and Core Audio notices not built).
            Topic::Bluetooth => {
                self.ask(|w| w.bluetooth = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            Topic::Media => {
                media::want(self, on);
                Ok(Some(WorkerId::Media))
            }
            // Nothing is sent until sound is read (D).
            Topic::Loudness => {
                loopback::want(self, on);
                Ok(Some(WorkerId::Loopback))
            }
            // Nothing is sent until the key is pressed (D).
            Topic::CapsLock => {
                hook::set(self, keys::T_CAPS, if on { keys::T_CAPS } else { 0 });
                Ok(Some(WorkerId::Keyboard))
            }
            // `Want(MediaKeys, ..)` does nothing on Windows: the keys are switched by `TakeKeys`.
            Topic::MediaKeys => Ok(None),
        }
    }
}

impl OverlayWindow for WindowsPlatform {
    /// C.2: the program makes the window and calls `attach`; it sends `WindowCreated` from that result.
    fn create(&self, _: OpId, _: WindowId, _: WindowKind) -> Done {
        Ok(None)
    }
    fn show(&self, window: WindowId) -> Done {
        self.ov_show(window);
        Ok(None)
    }
    fn hide(&self, window: WindowId) -> Done {
        self.ov_hide(window);
        Ok(None)
    }
    fn reassert_kinds(&self) -> Done {
        self.ov_reassert();
        Ok(None)
    }
    fn place(&self, window: WindowId, rect: Rect) -> Done {
        self.ov_place(window, rect);
        Ok(None)
    }
    fn set_hit_rect(&self, window: WindowId, rect: Rect) -> Done {
        self.ov_hit(window, rect);
        Ok(None)
    }
    fn take_keyboard(&self, window: WindowId) -> Done {
        self.ov_take(window);
        Ok(None)
    }
    fn give_keyboard(&self, window: WindowId) -> Done {
        self.ov_give(window);
        Ok(None)
    }
    fn destroy(&self, window: WindowId) -> Done {
        self.ov_destroy(window);
        Ok(None)
    }
    fn raise(&self, window: WindowId) -> Done {
        self.ov_raise(window);
        Ok(None)
    }
    /// C.3: computed at once, sent only if a field changed.
    fn check_front(&self) -> Done {
        self.send_front();
        Ok(None)
    }
    /// Accepted, does nothing (rule R9, C.25).
    fn high_res_timer(&self, _: bool) -> Done {
        Ok(None)
    }
}

impl Keyboard for WindowsPlatform {
    fn register_hot_key(&self, op: OpId, combo: HotKeyCombo) -> Done {
        self.ask(|w| w.hot = sys::HotAsk::Register(op, combo));
        Ok(Some(WorkerId::SystemEvents))
    }
    fn unregister_hot_key(&self) -> Done {
        self.ask(|w| w.hot = sys::HotAsk::Unregister);
        Ok(Some(WorkerId::SystemEvents))
    }
    fn grab_escape(&self, on: bool) -> Done {
        hook::set(self, keys::T_ESCAPE, if on { keys::T_ESCAPE } else { 0 });
        Ok(Some(WorkerId::Keyboard))
    }
    fn watch_clicks(&self, on: bool) -> Done {
        hook::set(self, keys::T_MOUSE, if on { keys::T_MOUSE } else { 0 });
        Ok(Some(WorkerId::Keyboard))
    }
    /// Which keys is `media.md` K1; a press already begun keeps the mark of its first down.
    fn take_keys(&self, set: KeySet) -> Done {
        let all = keys::with_keys(0, KeySet(0x7F));
        hook::set(self, all, keys::with_keys(0, set));
        Ok(Some(WorkerId::Keyboard))
    }
}

impl Clipboard for WindowsPlatform {
    fn read_clipboard_formats(&self, op: OpId) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::ClipboardFormats(op, clipboard::formats())
        })
    }
    fn read_clipboard(&self, op: OpId, ask: ClipboardAsk) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::ClipboardRead(op, clipboard::read(ask))
        })
    }
    fn write_clipboard(&self, op: OpId, content: ClipboardContent, mark: ClipboardMark) -> Done {
        let h = self.h.load(Ordering::Acquire);
        self.job(Some(op), move || {
            let seq = match (h, content) {
                (0, _) => None,
                (h, ClipboardContent::Text(t)) => {
                    clipboard::write_text(HWND(h as *mut _), &t, mark)
                }
                // shortcut: pictures are not written yet (needs the WinRT decoder); answers `Busy`.
                (_, ClipboardContent::PictureFile(_)) => None,
            };
            PlatformEvent::ClipboardWritten(op, seq)
        })
    }
    fn clear_clipboard(&self, op: OpId, if_seq: u64) -> Done {
        let h = self.h.load(Ordering::Acquire);
        self.job(Some(op), move || {
            let r = if h == 0 {
                ClipboardCleared::Busy
            } else {
                clipboard::clear(HWND(h as *mut _), if_seq)
            };
            PlatformEvent::ClipboardCleared(op, r)
        })
    }
}
// shortcut: `RegisterDragDrop` and `StartDrag` wait for the notch window of C.2 and COM objects (findings 4); the
// rules are `pure::drag`.
impl DragDrop for WindowsPlatform {}
impl MediaControl for WindowsPlatform {
    fn media_command(&self, op: OpId, player: String, command: MediaCommand) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::MediaCommandDone(op, media::command(&player, command))
        })
    }
    fn read_cover(&self, op: OpId, player: String) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::Cover(op, media::cover(&player))
        })
    }
    fn raise_player(&self, op: OpId, player: String) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::PlayerRaised(op, media::raise(&player))
        })
    }
}
impl AudioControl for WindowsPlatform {
    fn set_volume(&self, level: f32) -> Done {
        let level = pa::level(level);
        let events = self.events.clone();
        self.job(None, move || {
            if audio::set_volume(level) {
                Self::volume_event()
            } else {
                failed(&events, "set volume")
            }
        })
    }
    fn set_mute(&self, on: bool) -> Done {
        let events = self.events.clone();
        self.job(None, move || {
            if audio::set_mute(on) {
                Self::volume_event()
            } else {
                failed(&events, "set mute")
            }
        })
    }
    fn read_outputs(&self) -> Done {
        self.job(None, || {
            let (raw, current) = audio::outputs();
            PlatformEvent::OutputsChanged(pa::outputs(raw, current.as_deref()))
        })
    }
    /// The rows are read again at once, so the core sees what Windows took.
    fn set_app_volume(&self, app: String, level: f32) -> Done {
        let level = pa::level(level);
        let events = self.events.clone();
        self.job(None, move || {
            if !audio::set_app_volume(&app, level) {
                log(&events, "set app volume");
            }
            PlatformEvent::AppVolumes(audio::app_rows())
        })
    }
    fn set_app_mute(&self, app: String, on: bool) -> Done {
        let events = self.events.clone();
        self.job(None, move || {
            if !audio::set_app_mute(&app, on) {
                log(&events, "set app mute");
            }
            PlatformEvent::AppVolumes(audio::app_rows())
        })
    }
    /// All three defaults or none (WIN-017); an interface that cannot be made turns the capability off.
    fn choose_output(&self, op: OpId, id: String) -> Done {
        let me = self.me.clone();
        self.job(Some(op), move || {
            let ok = audio::choose_output(&id);
            if let Some(p) = me.upgrade() {
                if ok.is_none() {
                    p.set_cap(Cap::ChooseOutput, Capability::Missing("system refuses"));
                }
                let (raw, current) = audio::outputs();
                p.send(PlatformEvent::OutputsChanged(pa::outputs(
                    raw,
                    current.as_deref(),
                )));
            }
            PlatformEvent::OutputChosen(op, ok == Some(true))
        })
    }
    fn mute_mic(&self, op: OpId, on: bool) -> Done {
        let events = self.events.clone();
        self.job(Some(op), move || {
            let (console, comms) = audio::mic_mute(on);
            events(PlatformEvent::MicMuteDone {
                op,
                result: pa::mic_mute_result(console, comms),
            });
            PlatformEvent::MicMuted(audio::mic_muted())
        })
    }
}

fn log(events: &EventSender, what: &'static str) {
    events(PlatformEvent::Log {
        area: "win",
        what,
        number: calls::last_error(),
    });
}

/// A refused audio call: the state is read again so the core shows the truth; the error goes to the log first.
fn failed(events: &EventSender, what: &'static str) -> PlatformEvent {
    events(PlatformEvent::Log {
        area: "win",
        what,
        number: calls::last_error(),
    });
    WindowsPlatform::volume_event()
}
impl AudioStreams for WindowsPlatform {
    /// One thread for each named device; a device already open is closed and opened again.
    fn open_call_devices(&self, op: OpId, devices: Vec<CallDevice>, queues: CallQueues) -> Done {
        for d in devices {
            let stop = calldev::Stop::default();
            if let Some(old) = self.call_stops.lock().unwrap().insert(d, stop.clone()) {
                old.store(true, Ordering::Release);
            }
            let events = self.events.clone();
            let queues = queues.clone();
            self.threads.spawn(
                WorkerId::Session,
                256 * 1024,
                Box::new(move || calldev::run(d, op, queues, stop, events)),
            );
        }
        Ok(Some(WorkerId::Session))
    }
    fn close_call_devices(&self, devices: Vec<CallDevice>) -> Done {
        for d in devices {
            if let Some(s) = self.call_stops.lock().unwrap().remove(&d) {
                s.store(true, Ordering::Release);
            }
        }
        Ok(None)
    }
}
impl Location for WindowsPlatform {
    fn ask_position(&self, op: OpId) -> Done {
        self.job(Some(op), move || match winrt::position() {
            Ok((lat, lon)) => PlatformEvent::PositionFound(op, lat, lon),
            Err(e) => PlatformEvent::PositionFailed(op, e),
        })
    }
}

impl Notifications for WindowsPlatform {
    fn ask_notification_access(&self, op: OpId) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::NotificationAccess(op, winrt::ask_access())
        })
    }
    fn refresh_notifications(&self, op: OpId) -> Done {
        let busy = self.notifications_busy.clone();
        let me = self.me.clone();
        self.job(Some(op), move || {
            let _one = busy.lock().unwrap_or_else(|e| e.into_inner());
            let r = winrt::notifications();
            if let Some(p) = me.upgrade() {
                match r {
                    Err(NotificationsFailure::NoListener) => {
                        p.set_cap(Cap::NotificationTexts, Capability::Missing("no listener"))
                    }
                    Err(NotificationsFailure::AccessRefused) => {
                        p.set_cap(Cap::NotificationTexts, Capability::Limited("no access"))
                    }
                    Err(NotificationsFailure::Failed) => p.log("notifications", 0),
                    Ok(_) => p.set_cap(Cap::NotificationTexts, Capability::Available),
                }
            }
            PlatformEvent::Notifications(op, r)
        })
    }
    /// Asked once per app: the cache answers again (WIN-039, T39).
    fn app_logo(&self, op: OpId, app: String) -> Done {
        use crate::pure::logos::Cached;
        let logos = self.logos.clone();
        self.job(Some(op), move || {
            let cached = logos.lock().unwrap().get(&app);
            let logo = match cached {
                Cached::Logo(p) => Some(p),
                Cached::NoLogo => None,
                Cached::Ask => {
                    let l = winrt::logo(&app);
                    logos.lock().unwrap().put(&app, l.clone());
                    l
                }
            };
            PlatformEvent::Logo(op, logo)
        })
    }
}
impl Bluetooth for WindowsPlatform {
    /// Never twice at once: a second request while one runs gets the same answer (C.10, T22).
    fn read_bluetooth(&self, op: OpId) -> Done {
        if !self.bt_reading.lock().unwrap().ask(op) {
            return Ok(Some(WorkerId::Job));
        }
        let me = self.me.clone();
        self.pool.submit(
            Some(op),
            Box::new(move |_| {
                // shortcut: no sound filters yet (Core Audio, C.6), so `can_connect` is false; upgrade with C.6.
                let list = bt::entries().map(|e| crate::pure::bluetooth::build_list(&e, &[]));
                if let Some(p) = me.upgrade() {
                    let ops = p.bt_reading.lock().unwrap().done();
                    for o in ops.into_iter().filter(|&o| o != op) {
                        p.send(PlatformEvent::BluetoothList(o, list.clone()));
                    }
                }
                PlatformEvent::BluetoothList(op, list)
            }),
        );
        Ok(Some(WorkerId::Job))
    }
}
impl Connectivity for WindowsPlatform {}
impl Capture for WindowsPlatform {
    fn grab_screen(&self, op: OpId, screen: ScreenId) -> Done {
        self.job(Some(op), move || {
            let got = grab::screens()
                .into_iter()
                .find(|s| s.0 == screen.0)
                .and_then(|(_, r, scale)| grab::grab(r, false).map(|pic| (pic, r, scale, false)));
            PlatformEvent::ScreenGrabbed(op, got)
        })
    }
}

impl Power for WindowsPlatform {
    fn read_power(&self) -> Done {
        self.send_power();
        Ok(None)
    }
}

impl Drives for WindowsPlatform {
    fn free_space(&self, op: OpId, folder: PathBuf) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::FreeSpace(op, calls::disk_space(&folder).map(|(free, _)| free))
        })
    }
    fn read_system_disk(&self, op: OpId) -> Done {
        self.job(Some(op), move || {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
            PlatformEvent::SystemDisk(op, calls::disk_space(&PathBuf::from(format!("{drive}\\"))))
        })
    }
    fn open_storage(&self, op: OpId) -> Done {
        self.open(op, "ms-settings:storagesense".into())
    }
    fn eject(&self, op: OpId, drive: String) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::Ejected(op, crate::pure::eject::answer(eject::eject(&drive)))
        })
    }
    fn read_file_facts(&self, op: OpId, paths: Vec<PathBuf>) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::FileFacts(op, paths.iter().map(|p| file_facts(p)).collect())
        })
    }
    fn watch_folder(&self, folder: WatchedFolder, on: bool) -> Done {
        match folder {
            WatchedFolder::Downloads => self.ask(|w| w.downloads = on),
        }
        Ok(Some(WorkerId::SystemEvents))
    }
    fn check_paths(&self, op: OpId, paths: Vec<PathBuf>) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::PathExists(
                op,
                paths
                    .into_iter()
                    .map(|p| {
                        let s = calls::path_state(&p);
                        (p, s)
                    })
                    .collect(),
            )
        })
    }
}

impl Shell for WindowsPlatform {
    fn open(&self, op: OpId, target: String) -> Done {
        self.job(Some(op), move || {
            let ok = shell::may_open(&target, calls::path_facts) && calls::shell_open(&target);
            if ok {
                PlatformEvent::Opened(op)
            } else {
                PlatformEvent::OpenFailed(op)
            }
        })
    }
    fn show_in_folder(&self, op: OpId, path: PathBuf) -> Done {
        self.job(Some(op), move || {
            let p = path.display().to_string();
            let ok = shell::may_show(&p) && calls::explorer(&shell::explorer_args(&p));
            if ok {
                PlatformEvent::Opened(op)
            } else {
                PlatformEvent::OpenFailed(op)
            }
        })
    }
    fn open_target(&self, op: OpId, target: AiTarget) -> Done {
        match target {
            AiTarget::Site(url) => self.open(op, url),
            AiTarget::Program(p) => self.open(op, p.display().to_string()),
        }
    }
    fn open_settings(&self, page: SettingsPage) -> Done {
        let target = match page {
            SettingsPage::Bluetooth => "ms-settings:bluetooth",
            SettingsPage::Sound => "ms-settings:sound",
        };
        self.job(None, move || {
            if calls::shell_open(target) {
                PlatformEvent::Log {
                    area: "win",
                    what: "settings opened",
                    number: 0,
                }
            } else {
                PlatformEvent::Log {
                    area: "win",
                    what: "settings",
                    number: calls::last_error(),
                }
            }
        })
    }
    fn pick_files(&self, op: OpId) -> Done {
        self.dialog(Pick::Files, move |p| PlatformEvent::Picked(op, p))
    }
    fn pick_design_file(&self, op: OpId) -> Done {
        self.dialog(Pick::Design, move |p| PlatformEvent::FilePicked {
            op,
            path: p.into_iter().next(),
        })
    }
    fn pick_code_file(&self, op: OpId) -> Done {
        self.dialog(Pick::Code, move |p| PlatformEvent::FilePicked {
            op,
            path: p.into_iter().next(),
        })
    }
    fn pick_program(&self, op: OpId) -> Done {
        self.dialog(Pick::Program, move |p| {
            PlatformEvent::ProgramPicked(op, p.into_iter().next())
        })
    }
    fn play(&self, sound: Sound) -> Done {
        match sound {
            Sound::Alarm => calls::play_alarm(),
            Sound::Chime => calls::play_memory(*self.chime.lock().unwrap()),
        }
        Ok(None)
    }
    fn stop_sound(&self) -> Done {
        calls::stop_sound();
        Ok(None)
    }
    fn find_handy(&self, op: OpId) -> Done {
        let me = self.me.clone();
        self.job(Some(op), move || {
            let mut events = handy::find_events();
            let first = events.remove(0);
            if let Some(p) = me.upgrade() {
                for e in events {
                    p.send(e);
                }
            }
            first
        })
    }
    fn start_handy(&self, path: PathBuf) -> Done {
        self.job(None, move || PlatformEvent::Log {
            area: "win",
            what: if handy::start(&path.display().to_string()) {
                "handy started"
            } else {
                "handy not started"
            },
            number: 0,
        })
    }
    fn move_handy_bar(&self) -> Done {
        if let Some(h) = self.hwnd() {
            let _ = unsafe { PostMessageW(Some(h), sys::HANDY_MOVE, WPARAM(0), LPARAM(0)) };
        }
        Ok(Some(WorkerId::SystemEvents))
    }
    /// Accepted, does nothing (rule R9).
    fn trim_memory(&self) -> Done {
        Ok(None)
    }
}

impl Autostart for WindowsPlatform {
    fn autostart(&self, op: OpId, on: bool) -> Done {
        let name = self.run_value.clone();
        self.job(Some(op), move || {
            let exe = Self::exe();
            let wrote = if on {
                calls::reg_set_string(autostart::RUN_KEY, &name, &autostart::run_value(&exe))
            } else {
                calls::reg_delete(autostart::RUN_KEY, &name)
            };
            let state = read_autostart(&name, &exe);
            PlatformEvent::AutostartDone(op, if wrote { Ok(state) } else { Err(()) })
        })
    }
    fn autostart_read(&self) -> Done {
        let name = self.run_value.clone();
        self.job(None, move || {
            PlatformEvent::AutostartState(read_autostart(&name, &Self::exe()))
        })
    }
}

/// The capabilities this package builds; every other name is `Missing` until its trait group is built, so its switch
/// hides instead of failing (A.4).
pub const BUILT: &[Cap] = &[
    Cap::Overlay,
    Cap::ClickThrough,
    Cap::Raise,
    Cap::Shell,
    Cap::Autostart,
    Cap::Secrets,
    Cap::Sounds,
    Cap::Open,
    Cap::ShowInFolder,
    Cap::Battery,
    Cap::HotKey,
    Cap::Clipboard,
    Cap::ProgramThatCopied,
    Cap::Sleep,
    Cap::Sticks,
    Cap::Screens,
    Cap::FrontWindow,
    Cap::Volume,
    Cap::MicMute,
    Cap::DiskEject,
    Cap::CameraMonitor,
    Cap::Dictation,
    Cap::Location,
    Cap::NotificationTexts,
    Cap::Calls,
    Cap::CallSound,
    Cap::Camera,
    Cap::ScreenPicture,
    Cap::Online,
    Cap::FileChooser,
    Cap::CapsLock,
    Cap::MediaKeys,
    Cap::ClickWatch,
    Cap::Loudness,
    Cap::Music,
    Cap::AppVolume,
    Cap::ChooseOutput,
    Cap::Notifications,
    Cap::BadgeCounts,
];

fn first_caps() -> Capabilities {
    let mut c = Capabilities::all(Capability::Missing("not built yet"));
    for &b in BUILT {
        c.set(b, Capability::Available);
    }
    // The camera monitor runs with the privacy watch, which sets it Available or keeps this (C.17).
    c.set(Cap::CameraMonitor, Capability::Limited("registry only"));
    // Counts need the database; the watch sets the value after each read.
    if !badges::folder().is_some_and(|d| d.join("wpndatabase.db").is_file()) {
        c.set(Cap::BadgeCounts, Capability::Limited("no numbers"));
    }
    c
}

fn read_autostart(name: &str, exe: &str) -> bool {
    let run = calls::reg_get_string(autostart::RUN_KEY, name);
    let approved = calls::reg_get_binary(autostart::APPROVED_KEY, name);
    autostart::is_on(run.as_deref(), approved.as_deref(), exe)
}

impl Plain for WindowsPlatform {
    fn seal(&self, purpose: &[u8], bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        calls::protect(bytes, purpose).ok_or(SealError::NotMine)
    }
    fn open_sealed(&self, purpose: &[u8], bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        calls::unprotect(bytes, Some(purpose)).ok_or(SealError::NotMine)
    }
    fn open_foreign(&self, bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        calls::unprotect(bytes, None).ok_or(SealError::NotMine)
    }
    fn user_name(&self) -> Option<String> {
        crate::pure::text::user_name(
            calls::display_name().as_deref(),
            calls::logon_name().as_deref(),
        )
    }
    fn computer_name(&self) -> Option<String> {
        calls::computer_name()
    }
    fn known_folder(&self, which: KnownFolder) -> Option<PathBuf> {
        calls::known_folder(which)
    }
    fn set_chime(&self, wav: &'static [u8]) {
        *self.chime.lock().unwrap() = Some(wav);
    }
    fn pointer_x(&self) -> Option<i32> {
        calls::pointer_x()
    }
    fn grab_frame(&self, screen: &ScreenId) -> Option<Picture> {
        let (_, r, _) = grab::screens().into_iter().find(|s| s.0 == screen.0)?;
        grab::grab(r, true)
    }
    fn adapters(&self) -> Vec<Adapter> {
        net::adapters()
    }
}

#[cfg(test)]
mod tests;

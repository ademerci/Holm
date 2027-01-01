//! The Windows half: the system calls of `platform-windows.md`. Every raw answer goes through `crate::pure`.
//! Built so far (docs/findings-pkg-1-2.md, *Not done*): capabilities, power, Start with Windows, opening and showing,
//! sounds, free space and path checks, sealed secrets, user and computer name, known folders, the pointer, the job pool,
//! the system events thread (power, session, hot key, clipboard, USB drives).

mod calldev;
mod calls;
mod clipboard;
mod eject;
mod handy;
mod privacy;
mod sys;
mod winrt;

use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;

use crate::pool::{IDLE, Pool};
use crate::pure::{autostart, caps::CapTable, power, shell};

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
    me: std::sync::Weak<WindowsPlatform>,
    /// The `ConsentStore` key the privacy watch reads; tests use their own.
    consent_root: String,
    /// The stop event of the privacy watch; 0 while it does not run.
    privacy_stop: AtomicIsize,
    /// `RefreshNotifications` never runs twice at once.
    notifications_busy: Arc<Mutex<()>>,
    /// The stop flag of each open call device (C.22).
    call_stops: Mutex<std::collections::HashMap<CallDevice, calldev::Stop>>,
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
            me: me.clone(),
            consent_root: consent_root.to_string(),
            privacy_stop: AtomicIsize::new(0),
            notifications_busy: Arc::default(),
            call_stops: Mutex::default(),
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

    fn exe() -> String {
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    }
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
            Topic::Drives => {
                self.ask(|w| w.drives = on);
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
            Topic::Dictation => {
                self.ask(|w| w.dictation = on);
                Ok(Some(WorkerId::SystemEvents))
            }
            // `Want(MediaKeys, ..)` does nothing on Windows: the keys are switched by `TakeKeys`.
            Topic::MediaKeys => Ok(None),
            _ => Err(Unsupported),
        }
    }
}

impl OverlayWindow for WindowsPlatform {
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
impl DragDrop for WindowsPlatform {}
impl MediaControl for WindowsPlatform {}
impl AudioControl for WindowsPlatform {}
impl AudioStreams for WindowsPlatform {
    /// One thread for each named device; a device already open is closed and opened again.
    fn open_call_devices(&self, op: OpId, devices: Vec<CallDevice>) -> Done {
        for d in devices {
            let stop = calldev::Stop::default();
            if let Some(old) = self.call_stops.lock().unwrap().insert(d, stop.clone()) {
                old.store(true, Ordering::Release);
            }
            let events = self.events.clone();
            self.threads.spawn(
                WorkerId::Session,
                256 * 1024,
                Box::new(move || calldev::run(d, op, stop, events)),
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
impl Bluetooth for WindowsPlatform {}
impl Connectivity for WindowsPlatform {}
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
}
impl Capture for WindowsPlatform {}

impl Power for WindowsPlatform {
    fn read_power(&self) -> Done {
        self.send_power();
        Ok(None)
    }
}

impl Drives for WindowsPlatform {
    fn eject(&self, op: OpId, drive: String) -> Done {
        self.job(Some(op), move || {
            PlatformEvent::Ejected(op, eject::eject(&drive))
        })
    }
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
    Cap::DiskEject,
    Cap::CameraMonitor,
    Cap::Dictation,
    Cap::Location,
    Cap::NotificationTexts,
    Cap::Calls,
    Cap::CallSound,
    Cap::Camera,
];

fn first_caps() -> Capabilities {
    let mut c = Capabilities::all(Capability::Missing("not built yet"));
    for &b in BUILT {
        c.set(b, Capability::Available);
    }
    // The camera monitor is not built: the records only (C.17, findings-pkg-1-2-g3 1).
    c.set(Cap::CameraMonitor, Capability::Limited("registry only"));
    // Devices open but no queues carry audio or frames yet (C.22, findings-pkg-1-2-g3 6).
    for cap in [Cap::Calls, Cap::CallSound, Cap::Camera] {
        c.set(
            cap,
            Capability::Limited("devices open, no media queues yet"),
        );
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
}

#[cfg(test)]
mod tests;

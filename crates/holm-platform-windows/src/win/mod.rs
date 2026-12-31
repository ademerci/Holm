//! The Windows half: the system calls of `platform-windows.md`. Every raw answer goes through `crate::pure`.
//! Built so far (docs/findings-pkg-1-2.md, *Not done*): capabilities, power, Start with Windows, opening and showing,
//! sounds, free space and path checks, sealed secrets, user and computer name, known folders and the pointer.

mod calls;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use holm_base::msg::{OpId, WorkerId};
use holm_platform::*;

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
        let p = Arc::new(WindowsPlatform {
            events,
            threads,
            caps: Mutex::new(CapTable::new(first_caps())),
            last_power: Mutex::new(power::LastPower::default()),
            chime: Mutex::new(None),
            run_value: run_value.to_string(),
        });
        for (cap, value) in p.capabilities().iter() {
            (p.events)(PlatformEvent::Capability(cap, value));
        }
        p
    }

    fn send(&self, e: PlatformEvent) {
        (self.events)(e);
    }

    fn set_cap(&self, cap: Cap, value: Capability) {
        if self.caps.lock().unwrap().set(cap, value) {
            self.send(PlatformEvent::Capability(cap, value));
        }
    }

    /// Runs one call that can take time on a job thread.
    // shortcut: one thread per job instead of the pool of at most 4 (State); upgrade when a job runs often.
    fn job(&self, op: Option<OpId>, body: impl FnOnce() -> PlatformEvent + Send + 'static) -> Done {
        let events = self.events.clone();
        let threads = self.threads.clone();
        self.threads.spawn(
            WorkerId::Job,
            256 * 1024,
            Box::new(move || {
                if let Some(op) = op {
                    threads.took(op);
                }
                events(body());
            }),
        );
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
    fn clear(&self, _: WorkerId) {}
    fn restart(&self, _: WorkerId) {}
    fn cancel(&self, _: OpId) {}
}

impl Topics for WindowsPlatform {
    fn want(&self, topic: Topic, on: bool) -> Done {
        match topic {
            // Send current value (D); the instant power notices are not registered yet (findings, Not done).
            Topic::Power => {
                if on {
                    self.send_power();
                }
                Ok(None)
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

impl Keyboard for WindowsPlatform {}
impl Clipboard for WindowsPlatform {}
impl DragDrop for WindowsPlatform {}
impl MediaControl for WindowsPlatform {}
impl AudioControl for WindowsPlatform {}
impl AudioStreams for WindowsPlatform {}
impl Bluetooth for WindowsPlatform {}
impl Connectivity for WindowsPlatform {}
impl Location for WindowsPlatform {}
impl Notifications for WindowsPlatform {}
impl Capture for WindowsPlatform {}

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
];

fn first_caps() -> Capabilities {
    let mut c = Capabilities::all(Capability::Missing("not built yet"));
    for &b in BUILT {
        c.set(b, Capability::Available);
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

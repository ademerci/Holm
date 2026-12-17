//! Privacy sensor monitoring: microphones via PulseAudio (`libpulse.so.0`) and
//! cameras via `inotify` (`/dev` + `/dev/video*`) and `/proc/<pid>/fd` + `/proc/<pid>/comm`.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_int, c_void};
use std::fs;
use std::mem::MaybeUninit;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use holm_platform::{EventHub, SensorActivity, SensorPlatform, Subscription};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fd::OwnedFd;
use rustix::fs::inotify::{CreateFlags, ReadFlags, Reader, WatchFlags, add_watch, init};

use crate::pulse::PulseLib;
use crate::pulse::abi::*;

const PRIVACY_APP_NAME: &CStr = c"Holm privacy";
const PROP_APP_ID: &CStr = c"application.id";
const PROP_MEDIA_NAME: &CStr = c"media.name";
const PROP_APP_PID: &CStr = c"application.process.id";
const PROP_APP_BIN: &CStr = c"application.process.binary";
const PROP_APP_NAME: &CStr = c"application.name";

#[derive(Default)]
struct SensorInner {
    lib: Option<&'static PulseLib>,
    mloop: usize,
    context: usize,
    pulse_unavailable: bool,

    reading: bool,
    read_again: bool,
    default_source: String,
    monitors: HashSet<u32>,
    read_muted: Option<bool>,
    read_microphones: Vec<(String, String)>,

    microphones: Vec<(String, String)>,
    cameras: Vec<(String, String)>,
    muted: Option<bool>,
    last_muted: Option<bool>,
    since: HashMap<(bool, String), jiff::Timestamp>,
    in_use: Vec<SensorActivity>,
}

struct SensorShared {
    inner: Mutex<SensorInner>,
    changed: EventHub<()>,
}

pub struct LinuxSensorPlatform {
    shared: Arc<SensorShared>,
    stopping: Arc<AtomicBool>,
    camera_thread: Mutex<Option<JoinHandle<()>>>,
    /// Wakes the camera watch's blocking poll so `stop` needn't wait for a time-out.
    camera_wake: Mutex<Option<Arc<OwnedFd>>>,
}

impl Default for LinuxSensorPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxSensorPlatform {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SensorShared {
                inner: Mutex::new(SensorInner::default()),
                changed: EventHub::new(),
            }),
            stopping: Arc::new(AtomicBool::new(false)),
            camera_thread: Mutex::new(None),
            camera_wake: Mutex::new(None),
        }
    }

    /// Normalizes Linux binary/process names into canonical call-list keys.
    pub fn key(program: &str) -> String {
        let base = Path::new(program)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(program);
        match base {
            "google-chrome" | "google-chrome-stable" | "chrome" => "chrome".to_string(),
            "chromium" | "chromium-browser" | "chromium-browse" => "chromium".to_string(),
            "brave" | "brave-browser" => "brave".to_string(),
            "microsoft-edge" | "msedge" => "msedge".to_string(),
            "firefox" | "firefox-bin" | "firefox-esr" => "firefox".to_string(),
            "zoom" | "ZoomWebviewHost" => "Zoom".to_string(),
            "teams" | "teams-for-linux" => "Teams".to_string(),
            "discord" | "Discord" => "Discord".to_string(),
            "slack" => "slack".to_string(),
            "telegram-desktop" | "Telegram" => "Telegram".to_string(),
            "signal-desktop" => "Signal".to_string(),
            "skypeforlinux" => "Skype".to_string(),
            "whatsapp-for-linux" => "WhatsApp".to_string(),
            other => other.to_string(),
        }
    }

    /// Formats a program name for user display (`"obs"` -> `"OBS Studio"`, `"firefox"` -> `"Firefox"`).
    pub fn name_of(name: &str) -> String {
        let k = Self::key(name);
        match k.as_str() {
            "chrome" => "Chrome".to_string(),
            "chromium" => "Chromium".to_string(),
            "brave" => "Brave".to_string(),
            "msedge" => "Edge".to_string(),
            "firefox" => "Firefox".to_string(),
            "slack" => "Slack".to_string(),
            "obs" => "OBS Studio".to_string(),
            _ => {
                let mut chars = k.chars();
                if let Some(first) = chars.next()
                    && first.is_lowercase()
                    && !k.contains(' ')
                {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(chars.as_str());
                    out
                } else {
                    k
                }
            }
        }
    }

    /// True if a PulseAudio source output should be excluded as a volume-meter peak detector.
    pub fn is_meter_peak_monitor(app_id: &str, media_name: &str) -> bool {
        app_id == "org.PulseAudio.pavucontrol" || media_name == "Peak detect"
    }

    fn userdata_ptr(shared: &Arc<SensorShared>) -> *mut c_void {
        Arc::as_ptr(shared) as *mut c_void
    }

    unsafe fn from_userdata<'a>(userdata: *mut c_void) -> Option<&'a SensorShared> {
        if userdata.is_null() {
            None
        } else {
            Some(unsafe { &*(userdata as *const SensorShared) })
        }
    }

    fn start_pulse(&self) {
        if crate::pulse::pulse_disabled_by_env() {
            return;
        }
        {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.pulse_unavailable || inner.mloop != 0 {
                return;
            }
        }
        let Some(lib) = PulseLib::get() else {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pulse_unavailable = true;
            return;
        };

        let mloop = unsafe { (lib.mainloop_new)() };
        if mloop.is_null() || unsafe { (lib.mainloop_start)(mloop) } < 0 {
            if !mloop.is_null() {
                unsafe { (lib.mainloop_free)(mloop) };
            }
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pulse_unavailable = true;
            return;
        }

        {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.lib = Some(lib);
            inner.mloop = mloop as usize;
        }

        let ud = Self::userdata_ptr(&self.shared);
        unsafe {
            (lib.mainloop_lock)(mloop);
            let ctx = (lib.context_new)((lib.mainloop_get_api)(mloop), PRIVACY_APP_NAME.as_ptr());
            if !ctx.is_null() {
                self.shared
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .context = ctx as usize;
                (lib.context_set_state_callback)(ctx, Some(on_sensor_state_cb), ud);
                let _ = (lib.context_connect)(ctx, ptr::null(), 0, ptr::null());
            }
            (lib.mainloop_unlock)(mloop);
        }
    }

    fn refresh_pulse(shared: &SensorShared, ctx: *mut c_void, userdata: *mut c_void) {
        let lib = {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if ctx.is_null() {
                return;
            }
            if inner.reading {
                inner.read_again = true;
                return;
            }
            inner.reading = true;
            inner.read_again = false;
            inner.monitors.clear();
            inner.read_microphones.clear();
            inner.read_muted = None;
            inner.lib
        };
        let Some(lib) = lib else {
            return;
        };
        let op = unsafe { (lib.context_get_server_info)(ctx, on_sensor_server_cb, userdata) };
        if op.is_null() {
            shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reading = false;
        } else {
            unsafe { lib.unref_op(op) };
        }
    }

    fn read_cameras(shared: &SensorShared) {
        let own = std::process::id();
        let mut found: Vec<(String, String)> = Vec::new();
        if let Ok(procs) = fs::read_dir("/proc") {
            for entry in procs.flatten() {
                let name = entry.file_name();
                let Some(s) = name.to_str() else { continue };
                let Ok(pid) = s.parse::<u32>() else { continue };
                if pid == own {
                    continue;
                }
                let fd_dir = entry.path().join("fd");
                let Ok(fds) = fs::read_dir(fd_dir) else {
                    continue;
                };
                for fd in fds.flatten() {
                    let Ok(target) = fs::read_link(fd.path()) else {
                        continue;
                    };
                    if target
                        .to_str()
                        .is_some_and(|t| t.starts_with("/dev/video"))
                    {
                        if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
                            let comm = comm.trim();
                            if !comm.is_empty() {
                                let k = Self::key(comm);
                                if !found.iter().any(|(_, existing)| existing == &k) {
                                    found.push((Self::name_of(comm), k));
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }
        shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cameras = found;
        Self::publish(shared);
    }

    fn publish(shared: &SensorShared) {
        let emit = {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            let now = jiff::Timestamp::now();
            let mut seen = HashSet::new();
            let mut current: Vec<(bool, String, String)> = Vec::new();
            for (name, key) in &inner.cameras {
                if seen.insert((true, key.clone())) {
                    current.push((true, name.clone(), key.clone()));
                }
            }
            for (name, key) in &inner.microphones {
                if seen.insert((false, key.clone())) {
                    current.push((false, name.clone(), key.clone()));
                }
            }

            inner
                .since
                .retain(|k, _| current.iter().any(|c| c.0 == k.0 && c.2 == k.1));

            let mut list: Vec<SensorActivity> = current
                .into_iter()
                .map(|(camera, name, key)| {
                    let since = *inner.since.entry((camera, key.clone())).or_insert(now);
                    SensorActivity {
                        camera,
                        name,
                        key,
                        since,
                    }
                })
                .collect();

            list.sort_by(|a, b| {
                b.camera
                    .cmp(&a.camera)
                    .then_with(|| a.since.cmp(&b.since))
            });

            let mut changed = list != inner.in_use;
            inner.in_use = list;
            if inner.muted != inner.last_muted {
                changed = true;
                inner.last_muted = inner.muted;
            }
            changed
        };

        if emit {
            shared.changed.emit(&());
        }
    }

    fn start_camera_watch(&self) {
        let mut guard = self
            .camera_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        self.stopping.store(false, Ordering::SeqCst);
        let shared = Arc::clone(&self.shared);
        let stopping = Arc::clone(&self.stopping);
        let wake = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
            .ok()
            .map(Arc::new);
        (*self.camera_wake.lock().unwrap_or_else(|e| e.into_inner())).clone_from(&wake);

        let handle = std::thread::Builder::new()
            .name("Holm camera watch".to_string())
            .spawn(move || {
                let Ok(ino) = init(CreateFlags::CLOEXEC) else {
                    return;
                };
                let _ = add_watch(&ino, "/dev", WatchFlags::CREATE | WatchFlags::DELETE);
                if let Ok(entries) = fs::read_dir("/dev") {
                    for entry in entries.flatten() {
                        if let Some(name) = entry.file_name().to_str()
                            && name.starts_with("video")
                        {
                            let _ = add_watch(
                                &ino,
                                entry.path(),
                                WatchFlags::OPEN | WatchFlags::CLOSE_WRITE | WatchFlags::CLOSE_NOWRITE,
                            );
                        }
                    }
                }
                Self::read_cameras(&shared);

                let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
                let mut debounce_due: Option<Instant> = None;

                while !stopping.load(Ordering::SeqCst) {
                    // Blocks until a camera opens or closes, or `stop` wakes it; it only times
                    // out for a pending debounce (or every 200 ms without an eventfd).
                    let wait = match (debounce_due, &wake) {
                        (Some(due), _) => Some(due.saturating_duration_since(Instant::now())),
                        (None, None) => Some(Duration::from_millis(200)),
                        (None, Some(_)) => None,
                    };
                    let timeout = wait.map(|d| Timespec {
                        tv_sec: d.as_secs() as i64,
                        tv_nsec: i64::from(d.subsec_nanos()),
                    });
                    let polled = match &wake {
                        Some(w) => {
                            let mut pfd =
                                [PollFd::new(&ino, PollFlags::IN), PollFd::new(&**w, PollFlags::IN)];
                            poll(&mut pfd, timeout.as_ref())
                                .map(|n| (n, pfd[0].revents().contains(PollFlags::IN)))
                        }
                        None => {
                            let mut pfd = [PollFd::new(&ino, PollFlags::IN)];
                            poll(&mut pfd, timeout.as_ref())
                                .map(|n| (n, pfd[0].revents().contains(PollFlags::IN)))
                        }
                    };
                    match polled {
                        Ok((_, true)) => {}
                        Ok((0, false)) => {
                            if let Some(due) = debounce_due
                                && Instant::now() >= due
                            {
                                debounce_due = None;
                                Self::read_cameras(&shared);
                            }
                            continue;
                        }
                        // Only `stop` woke it: the loop condition ends the thread.
                        Ok(_) => continue,
                        Err(_) => break,
                    }

                    let mut reader = Reader::new(&ino, &mut buf);
                    while let Ok(ev) = reader.next() {
                        if ev.events().contains(ReadFlags::CREATE)
                            && let Some(name) = ev.file_name()
                        {
                            let s = name.to_string_lossy();
                            if s.starts_with("video") {
                                let dev = Path::new("/dev").join(s.as_ref());
                                let _ = add_watch(
                                    &ino,
                                    dev,
                                    WatchFlags::OPEN
                                        | WatchFlags::CLOSE_WRITE
                                        | WatchFlags::CLOSE_NOWRITE,
                                );
                            }
                        }
                    }
                    debounce_due = Some(Instant::now() + Duration::from_millis(250));
                }
            })
            .ok();
        *guard = handle;
    }
}

impl Drop for LinuxSensorPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

unsafe extern "C" fn on_sensor_state_cb(ctx: *mut c_void, userdata: *mut c_void) {
    let Some(shared) = (unsafe { LinuxSensorPlatform::from_userdata(userdata) }) else {
        return;
    };
    let Some(lib) = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib else {
        return;
    };
    if unsafe { (lib.context_get_state)(ctx) } != PA_CONTEXT_READY {
        return;
    }
    unsafe {
        (lib.context_set_subscribe_callback)(ctx, Some(on_sensor_event_cb), userdata);
        let op = (lib.context_subscribe)(
            ctx,
            PA_SUBSCRIPTION_MASK_SOURCE
                | PA_SUBSCRIPTION_MASK_SOURCE_OUTPUT
                | PA_SUBSCRIPTION_MASK_SERVER,
            ptr::null(),
            ptr::null_mut(),
        );
        lib.unref_op(op);
    }
    LinuxSensorPlatform::refresh_pulse(shared, ctx, userdata);
}

unsafe extern "C" fn on_sensor_event_cb(
    ctx: *mut c_void,
    _event_type: c_int,
    _idx: u32,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxSensorPlatform::from_userdata(userdata) }) else {
        return;
    };
    LinuxSensorPlatform::refresh_pulse(shared, ctx, userdata);
}

unsafe extern "C" fn on_sensor_server_cb(
    ctx: *mut c_void,
    info: *const PaServerInfo,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxSensorPlatform::from_userdata(userdata) }) else {
        return;
    };
    let lib = {
        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.default_source = if info.is_null() {
            String::new()
        } else {
            unsafe { PulseLib::cstr_to_string((*info).default_source_name) }
        };
        inner.lib
    };
    let Some(lib) = lib else {
        return;
    };
    let op = unsafe { (lib.context_get_source_info_list)(ctx, on_sensor_source_cb, userdata) };
    if op.is_null() {
        shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reading = false;
    } else {
        unsafe { lib.unref_op(op) };
    }
}

unsafe extern "C" fn on_sensor_source_cb(
    ctx: *mut c_void,
    info: *const PaSourceInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxSensorPlatform::from_userdata(userdata) }) else {
        return;
    };
    let lib = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib;
    let Some(lib) = lib else {
        return;
    };
    if eol != 0 || info.is_null() {
        let op =
            unsafe { (lib.context_get_source_output_info_list)(ctx, on_sensor_output_cb, userdata) };
        if op.is_null() {
            shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reading = false;
        } else {
            unsafe { lib.unref_op(op) };
        }
        return;
    }
    let src = unsafe { &*info };
    let name = unsafe { PulseLib::cstr_to_string(src.name) };
    let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
    if src.monitor_of_sink != PA_INVALID_INDEX {
        inner.monitors.insert(src.index);
    }
    if name == inner.default_source {
        inner.read_muted = Some(src.mute != 0);
    }
}

unsafe extern "C" fn on_sensor_output_cb(
    ctx: *mut c_void,
    info: *const PaSourceOutputInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxSensorPlatform::from_userdata(userdata) }) else {
        return;
    };
    let lib = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib;
    let Some(lib) = lib else {
        return;
    };
    if eol != 0 || info.is_null() {
        let again = {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.reading = false;
            inner.microphones = inner.read_microphones.clone();
            inner.muted = inner.read_muted;
            inner.read_again
        };
        LinuxSensorPlatform::publish(shared);
        if again {
            LinuxSensorPlatform::refresh_pulse(shared, ctx, userdata);
        }
        return;
    }

    let out = unsafe { &*info };
    let is_monitor = {
        shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .monitors
            .contains(&out.source)
    };
    if is_monitor || out.corked != 0 {
        return;
    }
    let pid_str = unsafe { lib.proplist_get(out.proplist, PROP_APP_PID) };
    if let Ok(pid) = pid_str.parse::<u32>()
        && pid == std::process::id()
    {
        return;
    }
    let app_id = unsafe { lib.proplist_get(out.proplist, PROP_APP_ID) };
    let media_name = unsafe { lib.proplist_get(out.proplist, PROP_MEDIA_NAME) };
    if LinuxSensorPlatform::is_meter_peak_monitor(&app_id, &media_name) {
        return;
    }
    let binary = unsafe { lib.proplist_get(out.proplist, PROP_APP_BIN) };
    let name = unsafe { lib.proplist_get(out.proplist, PROP_APP_NAME) };
    let key_src = if !binary.is_empty() {
        binary.as_str()
    } else {
        name.as_str()
    };
    if key_src.is_empty() {
        return;
    }
    let disp_src = if !name.is_empty() {
        name.as_str()
    } else {
        binary.as_str()
    };
    let item = (
        LinuxSensorPlatform::name_of(disp_src),
        LinuxSensorPlatform::key(key_src),
    );
    shared
        .inner
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .read_microphones
        .push(item);
}

impl SensorPlatform for LinuxSensorPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.shared.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        self.start_pulse();
        self.start_camera_watch();
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(w) = self.camera_wake.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = rustix::io::write(&*w, &1u64.to_ne_bytes());
        }
        let cam_handle = self
            .camera_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(h) = cam_handle {
            let _ = h.join();
        }

        let (lib, mloop) = {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.mloop == 0 {
                return;
            }
            (inner.lib, inner.mloop as *mut c_void)
        };
        if let Some(lib) = lib {
            unsafe {
                (lib.mainloop_lock)(mloop);
                let ctx = {
                    let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let c = inner.context;
                    inner.context = 0;
                    c as *mut c_void
                };
                if !ctx.is_null() {
                    (lib.context_set_state_callback)(ctx, None, ptr::null_mut());
                    (lib.context_set_subscribe_callback)(ctx, None, ptr::null_mut());
                    (lib.context_disconnect)(ctx);
                    (lib.context_unref)(ctx);
                }
                (lib.mainloop_unlock)(mloop);
                (lib.mainloop_stop)(mloop);
                (lib.mainloop_free)(mloop);
            }
        }
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mloop = 0;
    }

    fn in_use(&self) -> Vec<SensorActivity> {
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_use
            .clone()
    }

    fn try_get_microphone_mute(&self) -> Option<bool> {
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .muted
    }

    fn set_microphone_mute(&self, mute: bool) {
        let (lib, mloop, ctx, default_source) = {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            (
                inner.lib,
                inner.mloop as *mut c_void,
                inner.context as *mut c_void,
                inner.default_source.clone(),
            )
        };
        let Some(lib) = lib else { return };
        if mloop.is_null() || ctx.is_null() || default_source.is_empty() {
            return;
        }
        let Ok(c_src) = CString::new(default_source) else {
            return;
        };
        unsafe {
            (lib.mainloop_lock)(mloop);
            let op = (lib.context_set_source_mute_by_name)(
                ctx,
                c_src.as_ptr(),
                i32::from(mute),
                ptr::null(),
                ptr::null_mut(),
            );
            lib.unref_op(op);
            (lib.mainloop_unlock)(mloop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_key_and_name_normalization_matrix() {
        assert_eq!(LinuxSensorPlatform::key("/usr/bin/google-chrome"), "chrome");
        assert_eq!(LinuxSensorPlatform::key("firefox-esr"), "firefox");
        assert_eq!(LinuxSensorPlatform::key("ZoomWebviewHost"), "Zoom");
        assert_eq!(LinuxSensorPlatform::key("teams-for-linux"), "Teams");
        assert_eq!(LinuxSensorPlatform::name_of("firefox-esr"), "Firefox");
        assert_eq!(LinuxSensorPlatform::name_of("obs"), "OBS Studio");
        assert_eq!(LinuxSensorPlatform::name_of("vlc"), "Vlc");
        assert!(LinuxSensorPlatform::is_meter_peak_monitor(
            "org.PulseAudio.pavucontrol",
            ""
        ));
        assert!(LinuxSensorPlatform::is_meter_peak_monitor("", "Peak detect"));
        assert!(!LinuxSensorPlatform::is_meter_peak_monitor(
            "org.mozilla.firefox",
            "AudioCallbackDriver"
        ));
    }
}

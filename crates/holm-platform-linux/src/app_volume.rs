//! Per-application PulseAudio/PipeWire mixer (`pa_sink_input_info` -> `AppVolumeList`)
//! and freedesktop hicolor icon lookup.

use std::collections::HashMap;
use std::ffi::{CStr, c_int, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};

use holm_core::system::app_volume_list::{AppVolumeList, AudioSessionInfo};
use holm_platform::{AppIcon, AppVolumeEntry, AppVolumePlatform, EventHub, Subscription};

use crate::pulse::PulseLib;
use crate::pulse::abi::*;

const MIXER_APP_NAME: &CStr = c"Holm mixer";
const PROP_APP_NAME: &CStr = c"application.name";
const PROP_APP_BIN: &CStr = c"application.process.binary";
const PROP_APP_PID: &CStr = c"application.process.id";
const PROP_MEDIA_ROLE: &CStr = c"media.role";
const PROP_ICON_NAME: &CStr = c"application.icon_name";

const ICON_SIZES: &[&str] = &[
    "48x48", "64x64", "32x32", "128x128", "256x256", "96x96", "24x24",
];

struct StreamSample {
    index: u32,
    info: AudioSessionInfo,
    icon: String,
    channels: u8,
}

#[derive(Default)]
struct AppVolumeInner {
    lib: Option<&'static PulseLib>,
    mloop: usize,
    context: usize,
    unavailable: bool,
    reading: Option<Vec<StreamSample>>,
    read_done: bool,
    streams: HashMap<String, Vec<(u32, u8)>>,
    icons: HashMap<String, (String, String)>,
}

struct AppVolumeShared {
    inner: Mutex<AppVolumeInner>,
    changed: EventHub<()>,
}

pub struct LinuxAppVolumePlatform {
    shared: Arc<AppVolumeShared>,
}

impl Default for LinuxAppVolumePlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxAppVolumePlatform {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(AppVolumeShared {
                inner: Mutex::new(AppVolumeInner::default()),
                changed: EventHub::new(),
            }),
        }
    }

    pub fn session(
        name: &str,
        binary: &str,
        pid: &str,
        role: &str,
        volume: f32,
        muted: bool,
        corked: bool,
    ) -> AudioSessionInfo {
        AudioSessionInfo {
            process_id: pid.parse::<i32>().unwrap_or(0),
            exe_path: binary.to_string(),
            name: name.to_string(),
            state: if corked {
                AudioSessionInfo::INACTIVE
            } else {
                AudioSessionInfo::ACTIVE
            },
            volume,
            muted,
            is_system_sounds: role == "event",
        }
    }

    fn default_icon_roots() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        vec![
            home.join(".local/share/icons/hicolor"),
            PathBuf::from("/usr/share/icons/hicolor"),
            PathBuf::from("/usr/local/share/icons/hicolor"),
            PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"),
            PathBuf::from("/var/lib/snapd/desktop/icons"),
        ]
    }

    /// Scans freedesktop icon theme roots (and `/usr/share/pixmaps` when `roots` is `None`),
    /// preferring 48x48 and rejecting path traversal or slashes.
    pub fn find_icon(name: &str, roots: Option<&[PathBuf]>) -> Option<String> {
        if name.trim().is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains('\0')
            || name.contains("..")
        {
            return None;
        }
        let default_roots;
        let scan_roots = match roots {
            Some(r) => r,
            None => {
                default_roots = Self::default_icon_roots();
                &default_roots
            }
        };
        let filename = format!("{name}.png");
        for root in scan_roots {
            for size in ICON_SIZES {
                let candidate = root.join(size).join("apps").join(&filename);
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
        if roots.is_none() {
            let pixmap = PathBuf::from("/usr/share/pixmaps").join(&filename);
            if pixmap.is_file() {
                return Some(pixmap.to_string_lossy().into_owned());
            }
        }
        None
    }

    fn userdata_ptr(shared: &Arc<AppVolumeShared>) -> *mut c_void {
        Arc::as_ptr(shared) as *mut c_void
    }

    unsafe fn from_userdata<'a>(userdata: *mut c_void) -> Option<&'a AppVolumeShared> {
        if userdata.is_null() {
            None
        } else {
            Some(unsafe { &*(userdata as *const AppVolumeShared) })
        }
    }

    fn locked<R>(&self, f: impl FnOnce(&PulseLib, *mut c_void, *mut c_void) -> R) -> Option<R> {
        let (lib, mloop, ctx) = {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            (inner.lib?, inner.mloop as *mut c_void, inner.context as *mut c_void)
        };
        if mloop.is_null() {
            return None;
        }
        Some(unsafe {
            lib.locked(mloop, || {
                if ctx.is_null() || (lib.context_get_state)(ctx) != PA_CONTEXT_READY {
                    return None;
                }
                Some(f(lib, mloop, ctx))
            })
        })?
    }

    unsafe fn wait_for_write(lib: &PulseLib, mloop: *mut c_void, ctx: *mut c_void, op: *mut c_void) {
        if op.is_null() {
            return;
        }
        unsafe {
            while (lib.operation_get_state)(op) == PA_OPERATION_RUNNING
                && (lib.context_get_state)(ctx) == PA_CONTEXT_READY
            {
                (lib.mainloop_wait)(mloop);
            }
            (lib.operation_unref)(op);
        }
    }
}

impl Drop for LinuxAppVolumePlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

unsafe extern "C" fn on_app_state_cb(ctx: *mut c_void, userdata: *mut c_void) {
    let Some(shared) = (unsafe { LinuxAppVolumePlatform::from_userdata(userdata) }) else {
        return;
    };
    let (lib, mloop) = {
        let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.lib, inner.mloop as *mut c_void)
    };
    let Some(lib) = lib else {
        return;
    };
    unsafe {
        if (lib.context_get_state)(ctx) == PA_CONTEXT_READY {
            (lib.context_set_subscribe_callback)(ctx, Some(on_app_event_cb), userdata);
            let op = (lib.context_subscribe)(
                ctx,
                PA_SUBSCRIPTION_MASK_SINK_INPUT,
                ptr::null(),
                ptr::null_mut(),
            );
            lib.unref_op(op);
        }
        if !mloop.is_null() {
            (lib.mainloop_signal)(mloop, 0);
        }
    }
}

unsafe extern "C" fn on_app_write_cb(_ctx: *mut c_void, _success: c_int, userdata: *mut c_void) {
    let Some(shared) = (unsafe { LinuxAppVolumePlatform::from_userdata(userdata) }) else {
        return;
    };
    let (lib, mloop) = {
        let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.lib, inner.mloop as *mut c_void)
    };
    if let Some(lib) = lib
        && !mloop.is_null()
    {
        unsafe { (lib.mainloop_signal)(mloop, 0) };
    }
}

unsafe extern "C" fn on_app_event_cb(
    _ctx: *mut c_void,
    _event_type: c_int,
    _idx: u32,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxAppVolumePlatform::from_userdata(userdata) }) else {
        return;
    };
    shared.changed.emit(&());
}

unsafe extern "C" fn on_sink_input_cb(
    _ctx: *mut c_void,
    info: *const PaSinkInputInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxAppVolumePlatform::from_userdata(userdata) }) else {
        return;
    };
    let (lib, mloop) = {
        let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.lib, inner.mloop as *mut c_void)
    };
    let Some(lib) = lib else {
        return;
    };
    if eol != 0 || info.is_null() {
        {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.read_done = true;
        }
        unsafe { (lib.mainloop_signal)(mloop, 0) };
        return;
    }

    let input = unsafe { &*info };
    let channels = input.volume.channels.clamp(1, 32) as usize;
    let mut sum = 0u64;
    for i in 0..channels {
        sum += input.volume.values[i] as u64;
    }
    let volume = ((sum / channels as u64) as f32 / PA_VOLUME_NORM as f32).clamp(0.0, 1.0);
    let muted = input.mute != 0;
    let corked = input.corked != 0;
    let name = unsafe { lib.proplist_get(input.proplist, PROP_APP_NAME) };
    let binary = unsafe { lib.proplist_get(input.proplist, PROP_APP_BIN) };
    let pid = unsafe { lib.proplist_get(input.proplist, PROP_APP_PID) };
    let role = unsafe { lib.proplist_get(input.proplist, PROP_MEDIA_ROLE) };
    let icon = unsafe { lib.proplist_get(input.proplist, PROP_ICON_NAME) };

    let sample = StreamSample {
        index: input.index,
        info: LinuxAppVolumePlatform::session(&name, &binary, &pid, &role, volume, muted, corked),
        icon,
        channels: channels as u8,
    };
    let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref mut reading) = inner.reading {
        reading.push(sample);
    }
}

impl AppVolumePlatform for LinuxAppVolumePlatform {
    fn supported(&self) -> bool {
        true
    }

    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.shared.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        if crate::pulse::pulse_disabled_by_env() {
            return;
        }
        {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.unavailable || inner.mloop != 0 {
                return;
            }
        }
        let Some(lib) = PulseLib::get() else {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unavailable = true;
            return;
        };

        let mloop = unsafe { (lib.mainloop_new)() };
        if mloop.is_null() {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unavailable = true;
            return;
        }
        if unsafe { (lib.mainloop_start)(mloop) } < 0 {
            unsafe { (lib.mainloop_free)(mloop) };
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unavailable = true;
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
            let ctx = (lib.context_new)((lib.mainloop_get_api)(mloop), MIXER_APP_NAME.as_ptr());
            if !ctx.is_null() {
                self.shared
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .context = ctx as usize;
                (lib.context_set_state_callback)(ctx, Some(on_app_state_cb), ud);
                if (lib.context_connect)(ctx, ptr::null(), 0, ptr::null()) >= 0 {
                    loop {
                        let st = (lib.context_get_state)(ctx);
                        if st == PA_CONTEXT_READY
                            || st == PA_CONTEXT_FAILED
                            || st == PA_CONTEXT_TERMINATED
                        {
                            break;
                        }
                        (lib.mainloop_wait)(mloop);
                    }
                }
            }
            (lib.mainloop_unlock)(mloop);
        }
    }

    fn stop(&self) {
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

    fn read(&self) -> Vec<AppVolumeEntry> {
        let Some(samples) = self.locked(|lib, mloop, ctx| {
            {
                let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.reading = Some(Vec::new());
                inner.read_done = false;
            }
            let ud = Self::userdata_ptr(&self.shared);
            let op = unsafe { (lib.context_get_sink_input_info_list)(ctx, on_sink_input_cb, ud) };
            if op.is_null() {
                self.shared
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .reading = None;
                return Vec::new();
            }
            loop {
                let done = self
                    .shared
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .read_done;
                if done || unsafe { (lib.context_get_state)(ctx) } != PA_CONTEXT_READY {
                    break;
                }
                unsafe { (lib.mainloop_wait)(mloop) };
            }
            unsafe { (lib.operation_unref)(op) };
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reading
                .take()
                .unwrap_or_default()
        }) else {
            return Vec::new();
        };

        let infos: Vec<AudioSessionInfo> = samples.iter().map(|s| s.info.clone()).collect();
        let apps = AppVolumeList::build(&infos, std::process::id() as i32);

        {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.streams.clear();
            inner.icons.clear();
            for app in &apps {
                let strms = app
                    .sessions
                    .iter()
                    .map(|&i| (samples[i].index, samples[i].channels))
                    .collect();
                inner.streams.insert(app.key.clone(), strms);
                if let Some(&first_idx) = app.sessions.first() {
                    inner.icons.insert(
                        app.key.clone(),
                        (samples[first_idx].icon.clone(), app.exe_path.clone()),
                    );
                }
            }
        }

        apps.into_iter()
            .map(|a| AppVolumeEntry {
                key: a.key,
                name: a.name,
                volume: a.volume,
                muted: a.muted,
                playing: a.playing,
            })
            .collect()
    }

    fn set_volume(&self, key: &str, level: f32) {
        let raw = (level.clamp(0.0, 1.0) * PA_VOLUME_NORM as f32).round() as u32;
        let streams = {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .streams
                .get(key)
                .cloned()
                .unwrap_or_default()
        };
        let ud = Self::userdata_ptr(&self.shared);
        for (index, channels) in streams {
            self.locked(|lib, mloop, ctx| {
                let mut vol = PaCVolume {
                    channels,
                    values: [0; 32],
                };
                for i in 0..(channels as usize).min(32) {
                    vol.values[i] = raw;
                }
                unsafe {
                    let op = (lib.context_set_sink_input_volume)(
                        ctx,
                        index,
                        &vol,
                        Some(on_app_write_cb),
                        ud,
                    );
                    Self::wait_for_write(lib, mloop, ctx, op);
                }
            });
        }
    }

    fn set_mute(&self, key: &str, mute: bool) {
        let streams = {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .streams
                .get(key)
                .cloned()
                .unwrap_or_default()
        };
        let ud = Self::userdata_ptr(&self.shared);
        for (index, _) in streams {
            self.locked(|lib, mloop, ctx| unsafe {
                let op = (lib.context_set_sink_input_mute)(
                    ctx,
                    index,
                    i32::from(mute),
                    Some(on_app_write_cb),
                    ud,
                );
                Self::wait_for_write(lib, mloop, ctx, op);
            });
        }
    }

    fn icon_of(&self, key: &str) -> Option<AppIcon> {
        let (icon, binary) = {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .icons
                .get(key)
                .cloned()?
        };
        Self::find_icon(&icon, None)
            .or_else(|| Self::find_icon(&binary, None))
            .map(AppIcon::File)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn streams_of_one_program_are_one_app_and_event_sounds_left_out() {
        let sessions = vec![
            LinuxAppVolumePlatform::session("Firefox", "firefox", "100", "", 0.5, false, false),
            LinuxAppVolumePlatform::session("Firefox", "firefox", "101", "", 0.8, false, true),
            LinuxAppVolumePlatform::session("Spotify", "spotify", "200", "music", 1.0, true, true),
            LinuxAppVolumePlatform::session(
                "GNOME Shell",
                "gnome-shell",
                "300",
                "event",
                1.0,
                false,
                false,
            ),
        ];

        let apps = AppVolumeList::build(&sessions, 999_999);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Firefox", "Spotify"]);
        assert!(apps[0].playing);
        assert_eq!(apps[0].volume, 0.8);
        assert_eq!(apps[0].sessions.len(), 2);
        assert!(apps[1].muted);
        assert!(!apps[1].playing);
    }

    #[test]
    fn icons_come_from_hicolor_theme_at_fitting_size() {
        let dir = TempDir::new().unwrap();
        let p256 = dir.path().join("256x256").join("apps");
        let p48 = dir.path().join("48x48").join("apps");
        fs::create_dir_all(&p256).unwrap();
        fs::create_dir_all(&p48).unwrap();
        fs::write(p256.join("firefox.png"), [1u8]).unwrap();
        fs::write(p48.join("firefox.png"), [1u8]).unwrap();

        let roots = [dir.path().to_path_buf()];
        assert_eq!(
            LinuxAppVolumePlatform::find_icon("firefox", Some(&roots)),
            Some(p48.join("firefox.png").to_string_lossy().into_owned())
        );
        assert_eq!(
            LinuxAppVolumePlatform::find_icon("nothing", Some(&roots)),
            None
        );
        assert_eq!(
            LinuxAppVolumePlatform::find_icon("../48x48/apps/firefox", Some(&roots)),
            None
        );
        assert_eq!(LinuxAppVolumePlatform::find_icon("", Some(&roots)), None);
    }
}

//! Windows `SensorPlatform` adapter (`WindowsSensorPlatform.cs`).

use std::collections::HashSet;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use holm_platform::{EventHub, SensorActivity, SensorPlatform, Subscription};
use jiff::Timestamp;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};

use crate::logic::sensors::{
    Sensor, SensorUse, active_sensor_entries, merge_sensor_uses, stable_live, to_sensor_activities,
};
use crate::win32::async_bridge::ComGuard;
use crate::win32::camera_activity::CameraActivity;
use crate::win32::microphone_activity::MicrophoneActivity;
use crate::win32::sensor_record::{
    ExeNameCache, RegKeyGuard, arm_registry_watch, is_running, open_consent_key, read_consent_store,
};
use crate::win32::volume_service::VolumeService;

const SETTLE_DELAY: Duration = Duration::from_millis(300);
const MIC_DEBOUNCE_DELAY: Duration = Duration::from_millis(150);
const VERIFY_INTERVAL: Duration = Duration::from_secs(5);

struct EventHandle(HANDLE);
unsafe impl Send for EventHandle {}
unsafe impl Sync for EventHandle {}

impl EventHandle {
    fn new_auto_reset() -> Option<Self> {
        let h = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if h.is_null() { None } else { Some(Self(h)) }
    }

    fn signal(&self) {
        unsafe {
            SetEvent(self.0);
        }
    }
}

impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct SensorSharedState {
    exe_names: ExeNameCache,
    observed_live_cameras: HashSet<String>,
    live_microphone: Option<Vec<SensorUse>>,
    live_camera: Option<Vec<SensorUse>>,
    uses: Vec<SensorUse>,
    in_use: Vec<SensorActivity>,
    mic_due: Option<Instant>,
    settle_due: Option<Instant>,
    verify_due: Option<Instant>,
}

impl Default for SensorSharedState {
    fn default() -> Self {
        Self {
            exe_names: ExeNameCache::default(),
            observed_live_cameras: HashSet::new(),
            live_microphone: None,
            live_camera: None,
            uses: Vec::new(),
            in_use: Vec::new(),
            mic_due: None,
            settle_due: None,
            verify_due: None,
        }
    }
}

struct MonitorRuntime {
    stop_flag: Arc<AtomicBool>,
    wake_event: Arc<EventHandle>,
    thread: JoinHandle<()>,
}

pub struct WindowsSensorPlatform {
    changed: EventHub<()>,
    mic: Arc<VolumeService>,
    shared: Arc<Mutex<SensorSharedState>>,
    runtime: Mutex<Option<MonitorRuntime>>,
}

impl Default for WindowsSensorPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsSensorPlatform {
    pub fn new() -> Self {
        let changed = EventHub::new();
        let ch1 = changed.clone();
        let ch2 = changed.clone();

        // Weak self-reference isn't needed if bind() runs through an Arc, so bind inside callback via Arc.
        let mic_holder: Arc<Mutex<Option<Arc<VolumeService>>>> = Arc::new(Mutex::new(None));
        let holder_cb = Arc::clone(&mic_holder);
        let mic = Arc::new(VolumeService::microphone(
            Arc::new(move |_, _| ch1.emit(&())),
            Arc::new(move || {
                let svc = holder_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(svc) = svc {
                    svc.bind();
                }
                ch2.emit(&());
            }),
        ));
        *mic_holder.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&mic));

        Self {
            changed,
            mic,
            shared: Arc::new(Mutex::new(SensorSharedState::default())),
            runtime: Mutex::new(None),
        }
    }
}

impl Drop for WindowsSensorPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl SensorPlatform for WindowsSensorPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        let mut guard = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let Some(wake_event) = EventHandle::new_auto_reset() else {
            return;
        };
        let wake_event = Arc::new(wake_event);
        let stop_flag = Arc::new(AtomicBool::new(false));

        self.mic.bind();

        let shared = Arc::clone(&self.shared);
        let changed = self.changed.clone();
        let wake = Arc::clone(&wake_event);
        let stop = Arc::clone(&stop_flag);

        if let Ok(thread) = thread::Builder::new()
            .name("Holm sensor monitor".to_string())
            .spawn(move || {
                let _com = ComGuard::enter_mta();
                run_monitor(shared, changed, wake, stop);
            })
        {
            *guard = Some(MonitorRuntime {
                stop_flag,
                wake_event,
                thread,
            });
        }
    }

    fn stop(&self) {
        let runtime = {
            let mut guard = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(rt) = runtime {
            rt.stop_flag.store(true, Ordering::SeqCst);
            rt.wake_event.signal();
            let _ = rt.thread.join();
        }
        self.mic.shutdown();
    }

    fn in_use(&self) -> Vec<SensorActivity> {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_use
            .clone()
    }

    fn try_get_microphone_mute(&self) -> Option<bool> {
        self.mic.try_get().map(|(_, muted)| muted)
    }

    fn set_microphone_mute(&self, mute: bool) {
        self.mic.set_mute(mute);
    }
}

struct RegWatch {
    sensor: Sensor,
    key: RegKeyGuard,
    event: EventHandle,
}

fn open_watches() -> Vec<RegWatch> {
    let mut watches = Vec::new();
    for (sensor, subkey) in [
        (Sensor::Microphone, "microphone"),
        (Sensor::Camera, "webcam"),
    ] {
        let Some(key) = open_consent_key(subkey) else {
            continue;
        };
        let Some(event) = EventHandle::new_auto_reset() else {
            continue;
        };
        if arm_registry_watch(key.0, event.0) {
            watches.push(RegWatch { sensor, key, event });
        }
    }
    watches
}

fn run_monitor(
    shared: Arc<Mutex<SensorSharedState>>,
    changed: EventHub<()>,
    wake_event: Arc<EventHandle>,
    stop_flag: Arc<AtomicBool>,
) {
    let watches = open_watches();

    // Start live microphone activity monitor (debounced 150ms).
    let mic_wake = Arc::clone(&wake_event);
    let mic_shared = Arc::clone(&shared);
    let mic_stop = Arc::clone(&stop_flag);
    let mic_activity = MicrophoneActivity::new(Arc::new(move || {
        if mic_stop.load(Ordering::SeqCst) {
            return;
        }
        {
            let mut st = mic_shared.lock().unwrap_or_else(|e| e.into_inner());
            st.mic_due = Some(Instant::now() + MIC_DEBOUNCE_DELAY);
        }
        mic_wake.signal();
    }))
    .ok();

    if let Some(ref mic_act) = mic_activity {
        refresh_microphone(mic_act, &watches, &shared, &changed, &stop_flag);
    }

    // Start live Media Foundation camera activity monitor.
    let cam_shared = Arc::clone(&shared);
    let cam_wake = Arc::clone(&wake_event);
    let cam_stop = Arc::clone(&stop_flag);
    let camera_activity = CameraActivity::new(Arc::new(move |uses| {
        if cam_stop.load(Ordering::SeqCst) {
            return;
        }
        {
            let mut st = cam_shared.lock().unwrap_or_else(|e| e.into_inner());
            let prev = st.live_camera.as_deref().unwrap_or(&[]);
            let stable = stable_live(uses, prev);
            for u in &stable {
                st.observed_live_cameras.insert(u.key.to_ascii_lowercase());
            }
            st.live_camera = Some(stable);
            st.settle_due = Some(Instant::now());
        }
        cam_wake.signal();
    }))
    .ok();

    if let Some(cam) = camera_activity.as_ref()
        && cam.start().is_err()
    {
        cam.stop();
    }

    // Initial scan.
    check_and_publish(&watches, &shared, &changed, &stop_flag);

    let mut handles: Vec<HANDLE> = Vec::with_capacity(1 + watches.len());
    handles.push(wake_event.0);
    for w in &watches {
        handles.push(w.event.0);
    }

    while !stop_flag.load(Ordering::SeqCst) {
        let timeout_ms = next_timeout_ms(&shared);
        let wait = unsafe {
            WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, timeout_ms)
        };
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }

        let wait_idx = wait.wrapping_sub(WAIT_OBJECT_0) as usize;
        if (1..handles.len()).contains(&wait_idx)
            && let Some(w) = watches.get(wait_idx - 1)
        {
            let _ = arm_registry_watch(w.key.0, w.event.0);
            let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
            st.settle_due = Some(Instant::now() + SETTLE_DELAY);
        }

        let now = Instant::now();
        let (do_mic, do_check) = {
            let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
            let do_mic = st.mic_due.is_some_and(|d| now >= d);
            if do_mic {
                st.mic_due = None;
            }
            let do_settle = st.settle_due.is_some_and(|d| now >= d);
            if do_settle {
                st.settle_due = None;
            }
            let do_verify = st.verify_due.is_some_and(|d| now >= d);
            if do_verify {
                st.verify_due = None;
            }
            (do_mic, do_settle || do_verify)
        };

        if do_mic && let Some(mic_act) = mic_activity.as_ref() {
            refresh_microphone(mic_act, &watches, &shared, &changed, &stop_flag);
        } else if do_check {
            check_and_publish(&watches, &shared, &changed, &stop_flag);
        }
    }

    if let Some(cam) = camera_activity {
        cam.stop();
    }
    drop(mic_activity);
    drop(watches);
}

fn next_timeout_ms(shared: &Mutex<SensorSharedState>) -> u32 {
    let st = shared.lock().unwrap_or_else(|e| e.into_inner());
    let earliest = [st.mic_due, st.settle_due, st.verify_due]
        .into_iter()
        .flatten()
        .min();
    match earliest {
        None => INFINITE,
        Some(due) => {
            let rem = due.saturating_duration_since(Instant::now());
            rem.as_millis().min(u32::MAX as u128) as u32
        }
    }
}

fn refresh_microphone(
    mic_act: &MicrophoneActivity,
    watches: &[RegWatch],
    shared: &Mutex<SensorSharedState>,
    changed: &EventHub<()>,
    stop_flag: &AtomicBool,
) {
    if stop_flag.load(Ordering::SeqCst) {
        return;
    }
    match mic_act.read() {
        Ok(current) => {
            let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
            let prev = st.live_microphone.as_deref().unwrap_or(&[]);
            st.live_microphone = Some(stable_live(current, prev));
        }
        Err(hr) => {
            tracing::debug!("Live microphone activity error: 0x{:08X}", hr.0);
            let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
            st.live_microphone = None;
        }
    }
    check_and_publish(watches, shared, changed, stop_flag);
}

fn check_and_publish(
    watches: &[RegWatch],
    shared: &Mutex<SensorSharedState>,
    changed: &EventHub<()>,
    stop_flag: &AtomicBool,
) {
    if stop_flag.load(Ordering::SeqCst) {
        return;
    }
    let emit = {
        let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
        let now = Timestamp::now();
        let mut registry = Vec::new();
        for w in watches {
            let entries = read_consent_store(w.key.0);
            let active = active_sensor_entries(w.sensor, &entries, is_running, now, |p| {
                st.exe_names.exe_name(p)
            });
            registry.extend(active);
        }
        let merged = merge_sensor_uses(
            registry,
            st.live_microphone.as_deref(),
            st.live_camera.as_deref(),
            &st.observed_live_cameras,
        );
        st.verify_due = if merged.is_empty() {
            None
        } else {
            Some(Instant::now() + VERIFY_INTERVAL)
        };

        let is_changed = merged != st.uses;
        if is_changed {
            st.in_use = to_sensor_activities(&merged);
            st.uses = merged;
        }
        is_changed
    };

    if emit {
        changed.emit(&());
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn sensor_platform_initial_state() {
        let sensors = WindowsSensorPlatform::new();
        assert!(sensors.in_use().is_empty());
    }
}

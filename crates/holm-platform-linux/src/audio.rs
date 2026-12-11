//! System volume, mute, output devices, and 8 kHz monitor equalizer level meter via `libpulse.so.0`.

use std::ffi::{CStr, CString, c_int, c_void};
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::audio_math::LevelEnvelope;
use holm_platform::{AudioOutput, AudioPlatform, EventHub, Subscription};

use crate::pulse::PulseLib;
use crate::pulse::abi::*;

const DEFAULT_SINK: &CStr = c"@DEFAULT_SINK@";
const DEFAULT_MONITOR: &CStr = c"@DEFAULT_MONITOR@";
const APP_NAME: &CStr = c"Holm";
const STREAM_NAME: &CStr = c"Loudness for the equalizer";
const PROP_FORM_FACTOR: &CStr = c"device.form_factor";
const METER_RATE: u32 = 8000;
const CHUNK_SAMPLES: usize = (METER_RATE as usize) / 100; // 80 samples = 10ms
const MAX_FAILURES: i32 = 6;

struct AudioInner {
    lib: Option<&'static PulseLib>,
    mloop: usize,   // *mut c_void
    context: usize, // *mut c_void
    stream: usize,  // *mut c_void
    started: bool,
    unavailable: bool,
    known: bool,
    muted: bool,
    meter_wanted: bool,
    meter_working: bool,
    raw_volume: u32,
    channels: u8,
    default_sink_name: Option<String>,
    failures: i32,
    chunk_sum: f64,
    chunk_count: usize,
    reading_outputs: Option<Vec<AudioOutput>>,
    outputs_done: bool,
}

impl Default for AudioInner {
    fn default() -> Self {
        Self {
            lib: None,
            mloop: 0,
            context: 0,
            stream: 0,
            started: false,
            unavailable: false,
            known: false,
            muted: false,
            meter_wanted: false,
            meter_working: false,
            raw_volume: 0,
            channels: 2,
            default_sink_name: None,
            failures: 0,
            chunk_sum: 0.0,
            chunk_count: 0,
            reading_outputs: None,
            outputs_done: false,
        }
    }
}

struct AudioShared {
    inner: Mutex<AudioInner>,
    levels: LevelEnvelope,
    volume_changed: EventHub<(f32, bool)>,
    default_device_changed: EventHub<()>,
}

pub struct LinuxAudioPlatform {
    shared: Arc<AudioShared>,
}

impl Default for LinuxAudioPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxAudioPlatform {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(AudioShared {
                inner: Mutex::new(AudioInner::default()),
                levels: LevelEnvelope::new(),
                volume_changed: EventHub::new(),
                default_device_changed: EventHub::new(),
            }),
        }
    }

    pub fn glyph_of(form_factor: &str, port: &str) -> &'static str {
        if form_factor == "headphone" {
            return AudioOutput::HEADPHONES;
        }
        if matches!(form_factor, "headset" | "handset" | "hands-free") {
            return AudioOutput::HEADSET;
        }
        let port_lower = port.to_ascii_lowercase();
        if matches!(form_factor, "tv" | "display")
            || port_lower.contains("hdmi")
            || port_lower.contains("displayport")
        {
            return AudioOutput::DISPLAY;
        }
        if port_lower.contains("headphone") {
            return AudioOutput::HEADPHONES;
        }
        AudioOutput::SPEAKERS
    }

    fn level_of(raw: u32) -> f32 {
        ((raw as f32) / (PA_VOLUME_NORM as f32)).clamp(0.0, 1.0)
    }

    fn userdata_ptr(shared: &Arc<AudioShared>) -> *mut c_void {
        Arc::as_ptr(shared) as *mut c_void
    }

    unsafe fn from_userdata<'a>(userdata: *mut c_void) -> Option<&'a AudioShared> {
        if userdata.is_null() {
            None
        } else {
            Some(unsafe { &*(userdata as *const AudioShared) })
        }
    }

    fn locked<R>(shared: &AudioShared, f: impl FnOnce(&PulseLib, *mut c_void) -> R) -> Option<R> {
        let (lib, mloop) = {
            let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            (inner.lib?, inner.mloop as *mut c_void)
        };
        if mloop.is_null() {
            return None;
        }
        Some(unsafe { lib.locked(mloop, || f(lib, mloop)) })
    }

    fn connect_ctx(shared: &Arc<AudioShared>, lib: &'static PulseLib, mloop: *mut c_void) {
        let api = unsafe { (lib.mainloop_get_api)(mloop) };
        let ctx = unsafe { (lib.context_new)(api, APP_NAME.as_ptr()) };
        if ctx.is_null() {
            return;
        }
        {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.context = ctx as usize;
        }
        let ud = Self::userdata_ptr(shared);
        unsafe {
            (lib.context_set_state_callback)(ctx, Some(on_state_cb), ud);
            if (lib.context_connect)(ctx, ptr::null(), PA_CONTEXT_NOFAIL, ptr::null()) < 0 {
                Self::schedule_reconnect(shared, ctx);
            }
        }
    }

    fn schedule_reconnect(shared: &Arc<AudioShared>, failed_ctx: *mut c_void) {
        let wait_ms = {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.failures += 1;
            if inner.failures > MAX_FAILURES {
                return;
            }
            2000u64 * (inner.failures as u64)
        };
        let failed_addr = failed_ctx as usize;
        let weak = Arc::downgrade(shared);
        crate::spawn_task(async move {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            let Some(shared) = weak.upgrade() else {
                return;
            };
            let (lib, mloop, should_run) = {
                let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                (inner.lib, inner.mloop, inner.started && inner.mloop != 0)
            };
            if !should_run {
                return;
            }
            let Some(lib) = lib else {
                return;
            };
            let mloop_ptr = mloop as *mut c_void;
            unsafe {
                lib.locked(mloop_ptr, || {
                    let matches = {
                        let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                        inner.context == failed_addr
                    };
                    if !matches {
                        return;
                    }
                    let ctx = failed_addr as *mut c_void;
                    (lib.context_set_state_callback)(ctx, None, ptr::null_mut());
                    (lib.context_unref)(ctx);
                    {
                        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                        inner.context = 0;
                    }
                    Self::connect_ctx(&shared, lib, mloop_ptr);
                });
            }
        });
    }

    fn request_sink(shared: &AudioShared, lib: &PulseLib, ctx: *mut c_void, announce: bool) {
        let ud = (shared as *const AudioShared) as *mut c_void;
        // Pack announce flag into a small tag? Wait: on_sink_cb needs shared AND announce.
        // Instead store pending announce or pass shared as userdata and track announce in Inner.
        let _ = announce;
        unsafe {
            let op = (lib.context_get_sink_info_by_name)(
                ctx,
                DEFAULT_SINK.as_ptr(),
                on_sink_cb,
                ud,
            );
            lib.unref_op(op);
        }
    }

    fn open_stream(shared: &AudioShared, lib: &PulseLib, ctx: *mut c_void) {
        let already = {
            let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.stream != 0
        };
        if already {
            return;
        }
        let spec = PaSampleSpec {
            format: PA_SAMPLE_FLOAT32LE,
            rate: METER_RATE,
            channels: 1,
        };
        let stream = unsafe { (lib.stream_new)(ctx, STREAM_NAME.as_ptr(), &spec, ptr::null()) };
        if stream.is_null() {
            return;
        }
        let ud = (shared as *const AudioShared) as *mut c_void;
        unsafe { (lib.stream_set_read_callback)(stream, Some(on_stream_read_cb), ud) };
        let attr = PaBufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: (CHUNK_SAMPLES * size_of::<f32>()) as u32,
        };
        let rc = unsafe {
            (lib.stream_connect_record)(
                stream,
                DEFAULT_MONITOR.as_ptr(),
                &attr,
                PA_STREAM_ADJUST_LATENCY,
            )
        };
        if rc < 0 {
            unsafe { (lib.stream_unref)(stream) };
            return;
        }
        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.chunk_sum = 0.0;
        inner.chunk_count = 0;
        inner.stream = stream as usize;
    }

    fn close_stream(shared: &AudioShared, lib: &PulseLib) {
        let stream = {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            let s = inner.stream;
            inner.stream = 0;
            inner.meter_working = false;
            s as *mut c_void
        };
        if stream.is_null() {
            return;
        }
        unsafe {
            (lib.stream_set_read_callback)(stream, None, ptr::null_mut());
            (lib.stream_disconnect)(stream);
            (lib.stream_unref)(stream);
        }
    }
}

impl Drop for LinuxAudioPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

unsafe extern "C" fn on_state_cb(ctx: *mut c_void, userdata: *mut c_void) {
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
        return;
    };
    let (lib, is_current, meter_wanted, started) = {
        let inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        (
            inner.lib,
            inner.context == ctx as usize,
            inner.meter_wanted,
            inner.started,
        )
    };
    if !is_current {
        return;
    }
    let Some(lib) = lib else {
        return;
    };
    let state = unsafe { (lib.context_get_state)(ctx) };
    if state == PA_CONTEXT_READY {
        {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.failures = 0;
        }
        unsafe {
            (lib.context_set_subscribe_callback)(ctx, Some(on_event_cb), userdata);
            let sub_op = (lib.context_subscribe)(
                ctx,
                PA_SUBSCRIPTION_MASK_SINK | PA_SUBSCRIPTION_MASK_SERVER,
                ptr::null(),
                ptr::null_mut(),
            );
            lib.unref_op(sub_op);
            let srv_op = (lib.context_get_server_info)(ctx, on_server_cb, userdata);
            lib.unref_op(srv_op);
        }
        LinuxAudioPlatform::request_sink(shared, lib, ctx, false);
        if meter_wanted {
            LinuxAudioPlatform::open_stream(shared, lib, ctx);
        }
    } else if state == PA_CONTEXT_FAILED || state == PA_CONTEXT_TERMINATED {
        {
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.known = false;
            inner.meter_working = false;
            inner.stream = 0;
        }
        if started {
            // Reconnect scheduled using temporary Arc clone if strong count > 0.
            unsafe {
                Arc::increment_strong_count(shared as *const AudioShared);
                let arc = Arc::from_raw(shared as *const AudioShared);
                LinuxAudioPlatform::schedule_reconnect(&arc, ctx);
            }
        }
    }
}

unsafe extern "C" fn on_event_cb(
    ctx: *mut c_void,
    event_type: c_int,
    _idx: u32,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
        return;
    };
    let Some(lib) = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib else {
        return;
    };
    let facility = event_type & PA_SUBSCRIPTION_EVENT_FACILITY_MASK;
    if facility == PA_SUBSCRIPTION_EVENT_SINK {
        LinuxAudioPlatform::request_sink(shared, lib, ctx, true);
    } else if facility == PA_SUBSCRIPTION_EVENT_SERVER {
        unsafe {
            let op = (lib.context_get_server_info)(ctx, on_server_cb, userdata);
            lib.unref_op(op);
        }
    }
}

unsafe extern "C" fn on_server_cb(
    ctx: *mut c_void,
    info: *const PaServerInfo,
    userdata: *mut c_void,
) {
    if info.is_null() {
        return;
    }
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
        return;
    };
    let Some(lib) = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib else {
        return;
    };
    let name = unsafe { PulseLib::cstr_to_string((*info).default_sink_name) };
    let (changed_device, has_stream) = {
        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        let before = inner.default_sink_name.replace(name.clone());
        let changed = before.is_some_and(|b| b != name);
        (changed, inner.stream != 0)
    };
    if !changed_device {
        return;
    }
    LinuxAudioPlatform::request_sink(shared, lib, ctx, false);
    if has_stream {
        LinuxAudioPlatform::close_stream(shared, lib);
        LinuxAudioPlatform::open_stream(shared, lib, ctx);
    }
    shared.default_device_changed.emit(&());
}

unsafe extern "C" fn on_sink_cb(
    _ctx: *mut c_void,
    info: *const PaSinkInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    if eol != 0 || info.is_null() {
        return;
    }
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
        return;
    };
    let sink = unsafe { &*info };
    let channels = sink.volume.channels.clamp(1, 32) as usize;
    let mut sum = 0u64;
    for i in 0..channels {
        sum += sink.volume.values[i] as u64;
    }
    let raw = (sum / channels as u64) as u32;
    let muted = sink.mute != 0;

    let should_emit = {
        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        let was_known = inner.known;
        let changed = raw != inner.raw_volume || muted != inner.muted;
        inner.raw_volume = raw;
        inner.muted = muted;
        inner.channels = channels as u8;
        inner.known = true;
        was_known && changed
    };
    if should_emit {
        shared
            .volume_changed
            .emit(&(LinuxAudioPlatform::level_of(raw), muted));
    }
}

unsafe extern "C" fn on_output_list_cb(
    _ctx: *mut c_void,
    info: *const PaSinkInfo,
    eol: c_int,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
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
            inner.outputs_done = true;
        }
        unsafe { (lib.mainloop_signal)(mloop, 0) };
        return;
    }
    let sink = unsafe { &*info };
    let name = unsafe { PulseLib::cstr_to_string(sink.name) };
    let mut description = unsafe { PulseLib::cstr_to_string(sink.description) };
    if description.is_empty() {
        description = name.clone();
    }
    let form = unsafe { lib.proplist_get(sink.proplist, PROP_FORM_FACTOR) };
    let port_name = if !sink.active_port.is_null() {
        unsafe { PulseLib::cstr_to_string((*sink.active_port).name) }
    } else {
        String::new()
    };
    if !name.is_empty() {
        let glyph = LinuxAudioPlatform::glyph_of(&form, &port_name).to_string();
        let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut list) = inner.reading_outputs {
            list.push(AudioOutput {
                id: name,
                name: description,
                glyph,
            });
        }
    }
}

unsafe extern "C" fn on_stream_read_cb(
    stream: *mut c_void,
    _nbytes: usize,
    userdata: *mut c_void,
) {
    let Some(shared) = (unsafe { LinuxAudioPlatform::from_userdata(userdata) }) else {
        return;
    };
    let Some(lib) = shared.inner.lock().unwrap_or_else(|e| e.into_inner()).lib else {
        return;
    };
    loop {
        let mut data: *const c_void = ptr::null();
        let mut bytes: usize = 0;
        let rc = unsafe { (lib.stream_peek)(stream, &mut data, &mut bytes) };
        if rc < 0 || bytes == 0 {
            break;
        }
        if !data.is_null() {
            let count = bytes / size_of::<f32>();
            let samples = unsafe { std::slice::from_raw_parts(data as *const f32, count) };
            let mut inner = shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            for &sample in samples {
                let s = sample as f64;
                inner.chunk_sum += s * s;
                inner.chunk_count += 1;
                if inner.chunk_count >= CHUNK_SAMPLES {
                    let rms = (inner.chunk_sum / CHUNK_SAMPLES as f64).sqrt() as f32 * 4.0;
                    shared.levels.push(rms);
                    inner.chunk_sum = 0.0;
                    inner.chunk_count = 0;
                }
            }
            inner.meter_working = true;
        }
        unsafe { (lib.stream_drop)(stream) };
    }
}

impl AudioPlatform for LinuxAudioPlatform {
    fn subscribe_volume_changed(&self, cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription {
        self.shared
            .volume_changed
            .subscribe(Arc::new(move |&(lvl, muted)| cb(lvl, muted)))
    }

    fn subscribe_default_device_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.shared
            .default_device_changed
            .subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        if crate::pulse::pulse_disabled_by_env() {
            return;
        }
        let existing = {
            let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.unavailable {
                return;
            }
            inner.mloop != 0
        };

        if existing {
            Self::locked(&self.shared, |lib, _| {
                let (ctx, has_stream) = {
                    let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                    (inner.context as *mut c_void, inner.stream != 0)
                };
                if !ctx.is_null() && unsafe { (lib.context_get_state)(ctx) } == PA_CONTEXT_READY {
                    Self::request_sink(&self.shared, lib, ctx, false);
                    if has_stream {
                        Self::close_stream(&self.shared, lib);
                        Self::open_stream(&self.shared, lib, ctx);
                    }
                }
            });
            return;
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
        if mloop.is_null() || unsafe { (lib.mainloop_start)(mloop) } < 0 {
            if !mloop.is_null() {
                unsafe { (lib.mainloop_free)(mloop) };
            }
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
            inner.started = true;
        }

        let shared_ref = &self.shared;
        unsafe {
            lib.locked(mloop, || {
                Self::connect_ctx(shared_ref, lib, mloop);
            });
        }
    }

    fn stop(&self) {
        let (lib, mloop) = {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.mloop == 0 {
                return;
            }
            inner.started = false;
            (inner.lib, inner.mloop as *mut c_void)
        };
        if let Some(lib) = lib {
            unsafe {
                lib.locked(mloop, || {
                    Self::close_stream(&self.shared, lib);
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
                });
                (lib.mainloop_stop)(mloop);
                (lib.mainloop_free)(mloop);
            }
        }
        let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.mloop = 0;
        inner.known = false;
    }

    fn try_get_volume(&self) -> Option<(f32, bool)> {
        let inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.known {
            Some((Self::level_of(inner.raw_volume), inner.muted))
        } else {
            None
        }
    }

    fn set_volume(&self, level: f32) {
        let raw = (level.clamp(0.0, 1.0) * PA_VOLUME_NORM as f32).round() as u32;
        let channels = {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !inner.known {
                return;
            }
            inner.raw_volume = raw;
            inner.channels
        };
        Self::locked(&self.shared, |lib, _| {
            let ctx = self
                .shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .context as *mut c_void;
            if ctx.is_null() || unsafe { (lib.context_get_state)(ctx) } != PA_CONTEXT_READY {
                return;
            }
            let mut vol = PaCVolume {
                channels,
                values: [0; 32],
            };
            for i in 0..(channels as usize).min(32) {
                vol.values[i] = raw;
            }
            unsafe {
                let op = (lib.context_set_sink_volume_by_name)(
                    ctx,
                    DEFAULT_SINK.as_ptr(),
                    &vol,
                    ptr::null(),
                    ptr::null_mut(),
                );
                lib.unref_op(op);
            }
        });
    }

    fn set_mute(&self, mute: bool) {
        {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !inner.known {
                return;
            }
            inner.muted = mute;
        }
        Self::locked(&self.shared, |lib, _| {
            let ctx = self
                .shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .context as *mut c_void;
            if ctx.is_null() || unsafe { (lib.context_get_state)(ctx) } != PA_CONTEXT_READY {
                return;
            }
            unsafe {
                let op = (lib.context_set_sink_mute_by_name)(
                    ctx,
                    DEFAULT_SINK.as_ptr(),
                    i32::from(mute),
                    ptr::null(),
                    ptr::null_mut(),
                );
                lib.unref_op(op);
            }
        });
    }

    fn toggle_mute(&self) {
        let muted = self
            .shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .muted;
        self.set_mute(!muted);
    }

    fn start_meter(&self) {
        {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.meter_wanted {
                return;
            }
            inner.meter_wanted = true;
        }
        self.shared.levels.clear();
        Self::locked(&self.shared, |lib, _| {
            let ctx = self
                .shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .context as *mut c_void;
            if !ctx.is_null() && unsafe { (lib.context_get_state)(ctx) } == PA_CONTEXT_READY {
                Self::open_stream(&self.shared, lib, ctx);
            }
        });
    }

    fn stop_meter(&self) {
        {
            let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !inner.meter_wanted {
                return;
            }
            inner.meter_wanted = false;
        }
        Self::locked(&self.shared, |lib, _| {
            Self::close_stream(&self.shared, lib);
        });
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .meter_working = false;
    }

    fn meter_working(&self) -> bool {
        self.shared
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .meter_working
    }

    fn meter_bar(&self, bar: usize, bars: usize) -> f32 {
        self.shared.levels.bar(bar, bars)
    }

    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>) {
        let current = {
            self.shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .default_sink_name
                .clone()
        };
        let found = Self::locked(&self.shared, |lib, mloop| {
            let ctx = {
                let mut inner = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
                let c = inner.context as *mut c_void;
                if c.is_null() || unsafe { (lib.context_get_state)(c) } != PA_CONTEXT_READY {
                    return Vec::new();
                }
                inner.reading_outputs = Some(Vec::new());
                inner.outputs_done = false;
                c
            };
            let ud = Self::userdata_ptr(&self.shared);
            let op = unsafe { (lib.context_get_sink_info_list)(ctx, on_output_list_cb, ud) };
            if op.is_null() {
                self.shared
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .reading_outputs = None;
                return Vec::new();
            }
            loop {
                let done = {
                    self.shared
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .outputs_done
                };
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
                .reading_outputs
                .take()
                .unwrap_or_default()
        })
        .unwrap_or_default();
        (found, current)
    }

    fn set_default_output(&self, id: &str) -> bool {
        let Ok(c_id) = CString::new(id) else {
            return false;
        };
        Self::locked(&self.shared, |lib, _| {
            let ctx = self
                .shared
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .context as *mut c_void;
            if ctx.is_null() || unsafe { (lib.context_get_state)(ctx) } != PA_CONTEXT_READY {
                return false;
            }
            let op = unsafe {
                (lib.context_set_default_sink)(ctx, c_id.as_ptr(), ptr::null(), ptr::null_mut())
            };
            let ok = !op.is_null();
            unsafe { lib.unref_op(op) };
            ok
        })
        .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_of_maps_form_factors_and_ports() {
        assert_eq!(
            LinuxAudioPlatform::glyph_of("headphone", ""),
            AudioOutput::HEADPHONES
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("headset", ""),
            AudioOutput::HEADSET
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("handset", ""),
            AudioOutput::HEADSET
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("hands-free", ""),
            AudioOutput::HEADSET
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("tv", ""),
            AudioOutput::DISPLAY
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("", "analog-output-headphones"),
            AudioOutput::HEADPHONES
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("", "hdmi-output-0"),
            AudioOutput::DISPLAY
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("", "DisplayPort-1"),
            AudioOutput::DISPLAY
        );
        assert_eq!(
            LinuxAudioPlatform::glyph_of("internal", "analog-output-speaker"),
            AudioOutput::SPEAKERS
        );
    }
}

//! WASAPI shared-mode loopback audio level meter (`AudioMeter.cs`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_core::imp::{define_interface, interface_hierarchy};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
};
use windows_sys::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

use crate::logic::audio::{
    LevelEnvelope, compute_pcm_chunk_rms, describe_wave_format, is_supported_mix_format,
};
use crate::win32::async_bridge::ComGuard;
use crate::win32::volume_service::{E_FLOW_RENDER, E_ROLE_CONSOLE, create_device_enumerator};

const BUFFER_DURATION_100NS: i64 = 2_000_000; // 200 ms

define_interface!(
    IAudioClient,
    IAudioClient_Vtbl,
    0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2
);
interface_hierarchy!(IAudioClient, IUnknown);
#[repr(C)]
pub struct IAudioClient_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub Initialize: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        i64,
        i64,
        *const u8,
        *const GUID,
    ) -> HRESULT,
    pub GetBufferSize: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetStreamLatency: unsafe extern "system" fn(*mut c_void, *mut i64) -> HRESULT,
    pub GetCurrentPadding: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub IsFormatSupported:
        unsafe extern "system" fn(*mut c_void, i32, *const u8, *mut *mut u8) -> HRESULT,
    pub GetMixFormat: unsafe extern "system" fn(*mut c_void, *mut *mut u8) -> HRESULT,
    pub GetDevicePeriod: unsafe extern "system" fn(*mut c_void, *mut i64, *mut i64) -> HRESULT,
    pub Start: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub Stop: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub Reset: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub SetEventHandle: unsafe extern "system" fn(*mut c_void, HANDLE) -> HRESULT,
    pub GetService:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

impl IAudioClient {
    fn get_mix_format(&self) -> Result<CoTaskFormatGuard, HRESULT> {
        let mut raw: *mut u8 = ptr::null_mut();
        let hr =
            unsafe { (Interface::vtable(self).GetMixFormat)(Interface::as_raw(self), &mut raw) };
        if hr.is_ok() && !raw.is_null() {
            Ok(CoTaskFormatGuard(raw))
        } else {
            Err(hr)
        }
    }

    fn initialize(&self, share_mode: i32, flags: u32, duration: i64, format: *const u8) -> HRESULT {
        unsafe {
            (Interface::vtable(self).Initialize)(
                Interface::as_raw(self),
                share_mode,
                flags,
                duration,
                0,
                format,
                ptr::null(),
            )
        }
    }

    fn get_service<T: Interface>(&self) -> Result<T, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetService)(Interface::as_raw(self), &T::IID, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { T::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    fn start(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Start)(Interface::as_raw(self)) }
    }

    fn stop(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Stop)(Interface::as_raw(self)) }
    }
}

define_interface!(
    IAudioCaptureClient,
    IAudioCaptureClient_Vtbl,
    0xc8adbd64_e71e_48a0_a4de_185c395cd317
);
interface_hierarchy!(IAudioCaptureClient, IUnknown);
#[repr(C)]
pub struct IAudioCaptureClient_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetBuffer: unsafe extern "system" fn(
        *mut c_void,
        *mut *mut u8,
        *mut u32,
        *mut u32,
        *mut u64,
        *mut u64,
    ) -> HRESULT,
    pub ReleaseBuffer: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    pub GetNextPacketSize: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

impl IAudioCaptureClient {
    fn get_next_packet_size(&self) -> Result<u32, HRESULT> {
        let mut frames = 0u32;
        let hr = unsafe {
            (Interface::vtable(self).GetNextPacketSize)(Interface::as_raw(self), &mut frames)
        };
        if hr.is_ok() { Ok(frames) } else { Err(hr) }
    }

    fn get_buffer(&self) -> Result<(*const u8, u32, u32), HRESULT> {
        let mut data: *mut u8 = ptr::null_mut();
        let mut frames = 0u32;
        let mut flags = 0u32;
        let mut dev_pos = 0u64;
        let mut qpc_pos = 0u64;
        let hr = unsafe {
            (Interface::vtable(self).GetBuffer)(
                Interface::as_raw(self),
                &mut data,
                &mut frames,
                &mut flags,
                &mut dev_pos,
                &mut qpc_pos,
            )
        };
        if hr.is_ok() {
            Ok((data, frames, flags))
        } else {
            Err(hr)
        }
    }

    fn release_buffer(&self, frames: u32) -> HRESULT {
        unsafe { (Interface::vtable(self).ReleaseBuffer)(Interface::as_raw(self), frames) }
    }
}

struct CoTaskFormatGuard(*mut u8);
impl Drop for CoTaskFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(self.0.cast()) };
        }
    }
}

struct StopEvent(HANDLE);
unsafe impl Send for StopEvent {}
unsafe impl Sync for StopEvent {}

impl StopEvent {
    fn new() -> Option<Self> {
        let h = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if h.is_null() { None } else { Some(Self(h)) }
    }

    fn signal(&self) {
        unsafe {
            SetEvent(self.0);
        }
    }

    fn wait_ms(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}

impl Drop for StopEvent {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct MeterWorker {
    stop_event: Arc<StopEvent>,
    thread: JoinHandle<()>,
}

pub struct AudioMeter {
    levels: Arc<LevelEnvelope>,
    working: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    worker: Mutex<Option<MeterWorker>>,
}

impl Default for AudioMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioMeter {
    pub fn new() -> Self {
        Self {
            levels: Arc::new(LevelEnvelope::new()),
            working: Arc::new(AtomicBool::new(false)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
        }
    }

    pub fn working(&self) -> bool {
        self.working.load(Ordering::Relaxed)
    }

    pub fn bar(&self, bar: usize, bars: usize) -> f32 {
        self.levels.bar(bar, bars)
    }

    pub fn start(&self) {
        let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let Some(stop_event) = StopEvent::new() else {
            return;
        };
        let stop_event = Arc::new(stop_event);
        self.stop_flag.store(false, Ordering::SeqCst);

        let levels = Arc::clone(&self.levels);
        let working = Arc::clone(&self.working);
        let stop_flag = Arc::clone(&self.stop_flag);
        let ev = Arc::clone(&stop_event);

        if let Ok(thread) = thread::Builder::new()
            .name("Holm audio meter".to_string())
            .spawn(move || {
                let _com = ComGuard::enter_mta();
                run_loop(&levels, &working, &stop_flag, &ev);
            })
        {
            *guard = Some(MeterWorker { stop_event, thread });
        }
    }

    pub fn stop(&self) {
        let worker = {
            let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(w) = worker {
            self.stop_flag.store(true, Ordering::SeqCst);
            w.stop_event.signal();
            let _ = w.thread.join();
        }
        self.working.store(false, Ordering::Relaxed);
        self.levels.clear();
    }
}

impl Drop for AudioMeter {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_loop(
    levels: &LevelEnvelope,
    working: &AtomicBool,
    stop_flag: &AtomicBool,
    stop_event: &StopEvent,
) {
    let mut failures = 0u32;
    while !stop_flag.load(Ordering::SeqCst) {
        match capture_session(levels, working, stop_flag, stop_event) {
            Ok(()) => failures = 0,
            Err(hr) => {
                working.store(false, Ordering::Relaxed);
                if failures == 0 {
                    tracing::debug!("Audio meter capture error: 0x{:08X}", hr.0);
                }
                failures = failures.saturating_add(1);
            }
        }
        let backoff_ms = 500u32.saturating_mul(failures.max(1)).min(5000);
        if stop_event.wait_ms(backoff_ms) {
            break;
        }
    }
}

fn capture_session(
    levels: &LevelEnvelope,
    working: &AtomicBool,
    stop_flag: &AtomicBool,
    stop_event: &StopEvent,
) -> Result<(), HRESULT> {
    let enumerator = create_device_enumerator()?;
    let device = enumerator.get_default_audio_endpoint(E_FLOW_RENDER, E_ROLE_CONSOLE)?;
    let device_id = device.get_id().ok_or(HRESULT(-2147467259))?;
    let client: IAudioClient = device.activate(CLSCTX_ALL)?;
    let format_guard = client.get_mix_format()?;

    let format_slice = unsafe {
        let header = std::slice::from_raw_parts(format_guard.0, 18);
        let tag = u16::from_le_bytes([header[0], header[1]]);
        let cb_size = u16::from_le_bytes([header[16], header[17]]);
        if tag == 0xFFFE && cb_size >= 22 {
            std::slice::from_raw_parts(format_guard.0, 40)
        } else {
            header
        }
    };
    let desc = describe_wave_format(format_slice).ok_or(HRESULT(-2147024809))?;
    if !is_supported_mix_format(&desc) {
        return Err(HRESULT(-2147024809));
    }

    let hr = client.initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        BUFFER_DURATION_100NS,
        format_guard.0,
    );
    if !hr.is_ok() {
        return Err(hr);
    }

    let capture: IAudioCaptureClient = client.get_service()?;
    let hr = client.start();
    if !hr.is_ok() {
        return Err(hr);
    }

    if stop_flag.load(Ordering::SeqCst) {
        let _ = client.stop();
        return Ok(());
    }

    working.store(true, Ordering::Relaxed);
    let channels = desc.channels as usize;
    let sample_bytes = if desc.is_float { 4 } else { 2 };
    let frame_bytes = channels * sample_bytes;
    let chunk_frames = (desc.sample_rate as usize / 100).max(64);
    let chunk_bytes = chunk_frames * frame_bytes;
    let mut pending: Vec<u8> = Vec::with_capacity(chunk_bytes * 2);
    let mut last_check = Instant::now();

    let result = loop {
        // 25 polls a second, as often as the equalizer draws; the 200 ms buffer holds the rest.
        if stop_flag.load(Ordering::SeqCst) || stop_event.wait_ms(40) {
            break Ok(());
        }
        if last_check.elapsed() >= Duration::from_secs(1) {
            last_check = Instant::now();
            let same = enumerator
                .get_default_audio_endpoint(E_FLOW_RENDER, E_ROLE_CONSOLE)
                .ok()
                .and_then(|d| d.get_id())
                .is_some_and(|id| id == device_id);
            if !same {
                break Ok(());
            }
        }

        let mut packet = match capture.get_next_packet_size() {
            Ok(p) => p,
            Err(hr) => break Err(hr),
        };
        let mut any = false;
        while packet > 0 && !stop_flag.load(Ordering::SeqCst) {
            let (data_ptr, count, flags) = match capture.get_buffer() {
                Ok(b) => b,
                Err(hr) => {
                    let _ = client.stop();
                    if !stop_flag.load(Ordering::SeqCst) {
                        working.store(false, Ordering::Relaxed);
                    }
                    return Err(hr);
                }
            };
            any = true;
            let silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT as u32)) != 0;
            let byte_len = (count as usize).saturating_mul(frame_bytes);
            if silent {
                if pending.is_empty() {
                    let full_chunks = count as usize / chunk_frames;
                    for _ in 0..full_chunks {
                        levels.push(0.0);
                    }
                    let rem_frames = count as usize % chunk_frames;
                    if rem_frames > 0 {
                        pending.resize(rem_frames * frame_bytes, 0);
                    }
                } else {
                    pending.resize(pending.len() + byte_len, 0);
                }
            } else if !data_ptr.is_null() && byte_len > 0 {
                let slice = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                pending.extend_from_slice(slice);
            }

            while pending.len() >= chunk_bytes {
                let rms = compute_pcm_chunk_rms(&pending[..chunk_bytes], channels, desc.is_float);
                levels.push(rms);
                pending.drain(..chunk_bytes);
            }

            let hr = capture.release_buffer(count);
            if !hr.is_ok() {
                let _ = client.stop();
                if !stop_flag.load(Ordering::SeqCst) {
                    working.store(false, Ordering::Relaxed);
                }
                return Err(hr);
            }
            packet = match capture.get_next_packet_size() {
                Ok(p) => p,
                Err(hr) => {
                    let _ = client.stop();
                    if !stop_flag.load(Ordering::SeqCst) {
                        working.store(false, Ordering::Relaxed);
                    }
                    return Err(hr);
                }
            };
        }

        if !any {
            // One quiet 10 ms chunk per 10 ms waited, as when this polled every 10 ms.
            for _ in 0..4 {
                levels.push(0.0);
            }
        }
    };

    let _ = client.stop();
    if !stop_flag.load(Ordering::SeqCst) {
        working.store(false, Ordering::Relaxed);
    }
    result
}

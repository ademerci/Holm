//! Shared-mode WASAPI communications microphone and speaker streams (`CallAudio.cs`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::mem::{align_of, size_of};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use holm_platform::{
    BoxFuture, CallDevice, CallDeviceProblem, CallSamples, MicrophoneCapture, SpeakerOutput,
};
use windows_core::imp::{define_interface, interface_hierarchy};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Media::Audio::AUDCLNT_SHAREMODE_SHARED;
use windows_sys::Win32::System::Com::CLSCTX_ALL;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};

use crate::logic::call_media::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIO_CATEGORY_COMMUNICATIONS, MIC_BUFFER_HNS,
    SPEAKER_BUFFER_HNS, pcm16_mono_waveformat, problem_from_audio_hr, speaker_buffered_ms,
    speaker_room_frames,
};
use crate::win32::async_bridge::{ComGuard, spawn_mta_future};
use crate::win32::volume_service::{
    E_FLOW_CAPTURE, E_FLOW_RENDER, E_ROLE_COMMUNICATIONS, create_device_enumerator,
};

#[repr(C)]
struct AudioClientProperties {
    size: u32,
    is_offload: i32,
    category: i32,
    options: i32,
}

define_interface!(
    IAudioClient2,
    IAudioClient2_Vtbl,
    0x726778cd_f60a_4eda_82de_e47610cd78aa
);
interface_hierarchy!(IAudioClient2, IUnknown);
#[repr(C)]
pub struct IAudioClient2_Vtbl {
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
    pub SetEventHandle: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetService:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub IsOffloadCapable: unsafe extern "system" fn(*mut c_void, i32, *mut i32) -> HRESULT,
    pub SetClientProperties:
        unsafe extern "system" fn(*mut c_void, *const AudioClientProperties) -> HRESULT,
    pub GetBufferSizeLimits:
        unsafe extern "system" fn(*mut c_void, *const u8, i32, *mut i64, *mut i64) -> HRESULT,
}
unsafe impl Send for IAudioClient2 {}
unsafe impl Sync for IAudioClient2 {}

impl IAudioClient2 {
    fn set_communications_category(&self) {
        let props = AudioClientProperties {
            size: size_of::<AudioClientProperties>() as u32,
            is_offload: 0,
            category: AUDIO_CATEGORY_COMMUNICATIONS,
            options: 0,
        };
        let _ = unsafe {
            (Interface::vtable(self).SetClientProperties)(Interface::as_raw(self), &props)
        };
    }

    fn initialize(&self, buffer_hns: i64, format: &[u8; 18]) -> HRESULT {
        unsafe {
            (Interface::vtable(self).Initialize)(
                Interface::as_raw(self),
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                buffer_hns,
                0,
                format.as_ptr(),
                ptr::null(),
            )
        }
    }

    fn get_buffer_size(&self) -> Result<u32, HRESULT> {
        let mut frames = 0u32;
        let hr = unsafe {
            (Interface::vtable(self).GetBufferSize)(Interface::as_raw(self), &mut frames)
        };
        if hr.is_ok() { Ok(frames) } else { Err(hr) }
    }

    fn get_current_padding(&self) -> Result<u32, HRESULT> {
        let mut padding = 0u32;
        let hr = unsafe {
            (Interface::vtable(self).GetCurrentPadding)(Interface::as_raw(self), &mut padding)
        };
        if hr.is_ok() { Ok(padding) } else { Err(hr) }
    }

    fn start(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Start)(Interface::as_raw(self)) }
    }

    fn stop(&self) -> HRESULT {
        unsafe { (Interface::vtable(self).Stop)(Interface::as_raw(self)) }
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

define_interface!(
    IAudioRenderClient,
    IAudioRenderClient_Vtbl,
    0xf294acfc_3146_4483_a7bf_addca7c260e2
);
interface_hierarchy!(IAudioRenderClient, IUnknown);
#[repr(C)]
pub struct IAudioRenderClient_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetBuffer: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> HRESULT,
    pub ReleaseBuffer: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT,
}
unsafe impl Send for IAudioRenderClient {}
unsafe impl Sync for IAudioRenderClient {}

impl IAudioRenderClient {
    fn get_buffer(&self, frames: u32) -> Result<*mut u8, HRESULT> {
        let mut data: *mut u8 = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetBuffer)(Interface::as_raw(self), frames, &mut data)
        };
        if hr.is_ok() && !data.is_null() {
            Ok(data)
        } else {
            Err(hr)
        }
    }

    fn release_buffer(&self, frames: u32, flags: u32) -> HRESULT {
        unsafe { (Interface::vtable(self).ReleaseBuffer)(Interface::as_raw(self), frames, flags) }
    }
}

fn check(hr: HRESULT) -> Result<(), HRESULT> {
    if hr.is_ok() { Ok(()) } else { Err(hr) }
}

fn open_client(flow: i32, sample_rate: i32, buffer_hns: i64) -> Result<IAudioClient2, HRESULT> {
    if sample_rate <= 0 {
        return Err(HRESULT(-2147024809)); // E_INVALIDARG
    }
    let enumerator = create_device_enumerator()?;
    let device = enumerator.get_default_audio_endpoint(flow, E_ROLE_COMMUNICATIONS)?;
    let client: IAudioClient2 = device.activate(CLSCTX_ALL)?;
    client.set_communications_category();
    let format = pcm16_mono_waveformat(sample_rate as u32);
    check(client.initialize(buffer_hns, &format))?;
    Ok(client)
}

struct StopSignal {
    stopped: AtomicBool,
    lock: Mutex<()>,
    cvar: Condvar,
}

impl StopSignal {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            lock: Mutex::new(()),
            cvar: Condvar::new(),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn wait(&self, dur: Duration) -> bool {
        if self.is_stopped() {
            return true;
        }
        let guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let (_guard, _) = self
            .cvar
            .wait_timeout_while(guard, dur, |_| !self.is_stopped())
            .unwrap_or_else(|e| e.into_inner());
        self.is_stopped()
    }

    fn signal(&self) {
        self.stopped.store(true, Ordering::Release);
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.cvar.notify_all();
    }
}

pub struct WindowsCallMicrophone {
    stop: Arc<StopSignal>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl WindowsCallMicrophone {
    pub fn open_async(
        sample_rate: i32,
        samples: CallSamples,
    ) -> BoxFuture<'static, CallDevice<Box<dyn MicrophoneCapture>>> {
        let stop = Arc::new(StopSignal::new());
        let (tx, rx) = tokio::sync::oneshot::channel();
        let stop_bg = Arc::clone(&stop);

        match thread::Builder::new()
            .name("Holm call microphone".to_string())
            .spawn(move || {
                let _com = ComGuard::enter_mta();
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                }
                let mut open_tx = Some(tx);
                let mut failures = 0u32;

                while !stop_bg.is_stopped() {
                    let result = (|| -> Result<(), HRESULT> {
                        let client = open_client(E_FLOW_CAPTURE, sample_rate, MIC_BUFFER_HNS)?;
                        let capture: IAudioCaptureClient = client.get_service()?;
                        check(client.start())?;
                        if let Some(sender) = open_tx.take() {
                            let _ = sender.send(Ok(()));
                        }
                        failures = 0;
                        let read_res = read_capture_loop(&capture, &samples, &stop_bg);
                        let _ = client.stop();
                        read_res
                    })();

                    if let Err(hr) = result {
                        if let Some(sender) = open_tx.take() {
                            let _ = sender.send(Err(problem_from_audio_hr(hr.0)));
                            return;
                        }
                        if failures == 0 {
                            tracing::debug!(hr = format_args!("0x{:08X}", hr.0), "call microphone lost");
                        }
                        failures = failures.saturating_add(1);
                    }

                    let backoff_ms = 300u64.saturating_mul(u64::from(failures.max(1))).min(3000);
                    if stop_bg.wait(Duration::from_millis(backoff_ms)) {
                        break;
                    }
                }
            }) {
            Ok(handle) => {
                let mic = Self {
                    stop,
                    thread: Mutex::new(Some(handle)),
                };
                Box::pin(async move {
                    match rx.await {
                        Ok(Ok(())) => CallDevice::ok(Box::new(mic) as Box<dyn MicrophoneCapture>),
                        Ok(Err(problem)) => CallDevice::fail(problem),
                        Err(_) => CallDevice::fail(CallDeviceProblem::Failed),
                    }
                })
            }
            Err(_) => Box::pin(std::future::ready(CallDevice::fail(CallDeviceProblem::Failed))),
        }
    }
}

fn read_capture_loop(
    capture: &IAudioCaptureClient,
    samples: &CallSamples,
    stop: &StopSignal,
) -> Result<(), HRESULT> {
    let mut silence: Vec<i16> = Vec::new();
    let mut scratch: Vec<i16> = Vec::new();
    while !stop.wait(Duration::from_millis(10)) {
        let mut packet = capture.get_next_packet_size()?;
        while packet > 0 && !stop.is_stopped() {
            let (data, frames, flags) = capture.get_buffer()?;
            let release_hr = (|| {
                let count = frames as usize;
                if count > 0 {
                    if (flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0 || data.is_null() {
                        if silence.len() < count {
                            silence.resize(count, 0);
                        }
                        samples(&silence[..count]);
                    } else if (data as usize).is_multiple_of(align_of::<i16>()) {
                        let slice = unsafe { std::slice::from_raw_parts(data.cast::<i16>(), count) };
                        samples(slice);
                    } else {
                        scratch.clear();
                        scratch.resize(count, 0);
                        unsafe {
                            ptr::copy_nonoverlapping(
                                data,
                                scratch.as_mut_ptr().cast::<u8>(),
                                count * size_of::<i16>(),
                            );
                        }
                        samples(&scratch[..count]);
                    }
                }
                capture.release_buffer(frames)
            })();
            check(release_hr)?;
            packet = capture.get_next_packet_size()?;
        }
    }
    Ok(())
}

impl MicrophoneCapture for WindowsCallMicrophone {}

impl Drop for WindowsCallMicrophone {
    fn drop(&mut self) {
        self.stop.signal();
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = handle
            && handle.thread().id() != thread::current().id()
        {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
struct SpeakerState {
    client: Option<IAudioClient2>,
    render: Option<IAudioRenderClient>,
    buffer_frames: u32,
    retry_at: Option<Instant>,
    disposed: bool,
}

pub struct WindowsCallSpeaker {
    sample_rate: i32,
    state: Mutex<SpeakerState>,
}

impl WindowsCallSpeaker {
    pub fn open_async(
        sample_rate: i32,
    ) -> BoxFuture<'static, CallDevice<Box<dyn SpeakerOutput>>> {
        spawn_mta_future(move || {
            let speaker = Self {
                sample_rate,
                state: Mutex::new(SpeakerState::default()),
            };
            let res = {
                let mut guard = speaker.state.lock().unwrap_or_else(|e| e.into_inner());
                speaker.open_device(&mut guard)
            };
            match res {
                Ok(()) => CallDevice::ok(Box::new(speaker) as Box<dyn SpeakerOutput>),
                Err(hr) => CallDevice::fail(problem_from_audio_hr(hr.0)),
            }
        })
    }

    fn open_device(&self, state: &mut SpeakerState) -> Result<(), HRESULT> {
        let client = open_client(E_FLOW_RENDER, self.sample_rate, SPEAKER_BUFFER_HNS)?;
        let render: IAudioRenderClient = client.get_service()?;
        let buffer_frames = client.get_buffer_size()?;
        check(client.start())?;
        state.render = Some(render);
        state.buffer_frames = buffer_frames;
        state.client = Some(client);
        state.retry_at = None;
        Ok(())
    }

    fn close_device(state: &mut SpeakerState) {
        if let Some(client) = state.client.take() {
            let _ = client.stop();
        }
        state.render = None;
        state.buffer_frames = 0;
    }

    fn ready(&self, state: &mut SpeakerState) -> bool {
        if state.disposed {
            return false;
        }
        if state.client.is_some() {
            return true;
        }
        if let Some(retry_at) = state.retry_at
            && Instant::now() < retry_at
        {
            return false;
        }
        match self.open_device(state) {
            Ok(()) => true,
            Err(hr) => {
                state.retry_at = Some(Instant::now() + Duration::from_secs(1));
                tracing::debug!(hr = format_args!("0x{:08X}", hr.0), "call speaker open failed");
                false
            }
        }
    }
}

impl SpeakerOutput for WindowsCallSpeaker {
    fn write(&self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        let _com = ComGuard::enter_mta();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !self.ready(&mut guard) {
            return;
        }
        let Some(client) = guard.client.as_ref() else {
            return;
        };
        let Some(render) = guard.render.as_ref() else {
            return;
        };
        let write_res = (|| -> Result<(), HRESULT> {
            let padding = client.get_current_padding()?;
            let room = speaker_room_frames(guard.buffer_frames, padding, samples.len());
            if room == 0 {
                return Ok(());
            }
            let data = render.get_buffer(room as u32)?;
            unsafe {
                ptr::copy_nonoverlapping(
                    samples.as_ptr().cast::<u8>(),
                    data,
                    room * size_of::<i16>(),
                );
            }
            check(render.release_buffer(room as u32, 0))
        })();
        if let Err(hr) = write_res {
            tracing::debug!(hr = format_args!("0x{:08X}", hr.0), "call speaker lost");
            Self::close_device(&mut guard);
        }
    }

    fn buffered_ms(&self) -> i32 {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(client) = guard.client.as_ref() else {
            return 0;
        };
        client
            .get_current_padding()
            .map(|padding| speaker_buffered_ms(padding, self.sample_rate))
            .unwrap_or(0)
    }
}

impl Drop for WindowsCallSpeaker {
    fn drop(&mut self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.disposed {
            return;
        }
        guard.disposed = true;
        Self::close_device(&mut guard);
    }
}

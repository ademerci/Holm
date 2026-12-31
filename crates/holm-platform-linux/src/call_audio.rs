//! PulseAudio / PipeWire call microphone and speaker streams (`LinuxCallAudio.cs`).

use std::ffi::{CStr, c_int, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use holm_core::diag::Diag;
use holm_platform::{
    BoxFuture, CallDevice, CallDeviceProblem, CallSamples, MicrophoneCapture, SpeakerOutput,
};

use crate::pulse::abi::*;
use crate::pulse::{PulseLib, pulse_disabled_by_env};

const APP_NAME: &CStr = c"Holm";
const MIC_STREAM_NAME: &CStr = c"Holm call microphone";
const SPK_STREAM_NAME: &CStr = c"Holm call";
const KEY_MEDIA_ROLE: &CStr = c"media.role";
const VAL_PHONE: &CStr = c"phone";
const KEY_FILTER_WANT: &CStr = c"filter.want";
const VAL_ECHO_CANCEL: &CStr = c"echo-cancel";
const KEY_APP_NAME: &CStr = c"application.name";

struct PulseCallInner {
    lib: &'static PulseLib,
    record: bool,
    sample_rate: i32,
    samples: Option<CallSamples>,
    mloop: *mut c_void,
    context: *mut c_void,
    stream: *mut c_void,
    disposed: AtomicBool,
}

unsafe impl Send for PulseCallInner {}
unsafe impl Sync for PulseCallInner {}

impl PulseCallInner {
    unsafe extern "C" fn on_context_state(_context: *mut c_void, userdata: *mut c_void) {
        if userdata.is_null() {
            return;
        }
        let inner = unsafe { &*(userdata as *const PulseCallInner) };
        if !inner.mloop.is_null() {
            unsafe { (inner.lib.mainloop_signal)(inner.mloop, 0) };
        }
    }

    unsafe extern "C" fn on_stream_state(_stream: *mut c_void, userdata: *mut c_void) {
        if userdata.is_null() {
            return;
        }
        let inner = unsafe { &*(userdata as *const PulseCallInner) };
        if !inner.mloop.is_null() {
            unsafe { (inner.lib.mainloop_signal)(inner.mloop, 0) };
        }
    }

    unsafe extern "C" fn on_read(stream: *mut c_void, _available: usize, userdata: *mut c_void) {
        if userdata.is_null() || stream.is_null() {
            return;
        }
        let inner = unsafe { &*(userdata as *const PulseCallInner) };
        let mut buf: Vec<i16> = Vec::new();
        loop {
            let mut data: *const c_void = ptr::null();
            let mut bytes: usize = 0;
            let rc = unsafe { (inner.lib.stream_peek)(stream, &mut data, &mut bytes) };
            if rc < 0 || bytes == 0 {
                break;
            }
            if !data.is_null() && !inner.disposed.load(Ordering::Acquire)
                && let Some(ref handler) = inner.samples
            {
                let raw = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), bytes) };
                buf.clear();
                buf.extend(
                    raw.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&pair| i16::from_le_bytes(pair)),
                );
                if !buf.is_empty() {
                    handler(&buf);
                }
            }
            unsafe {
                (inner.lib.stream_drop)(stream);
            }
        }
    }

    fn problem_of(&self) -> CallDeviceProblem {
        let error = if self.context.is_null() {
            0
        } else {
            unsafe { (self.lib.context_errno)(self.context) }
        };
        Diag::log(&format!("Call audio: PulseAudio error {error}"));
        match error {
            PA_ERR_ACCESS => CallDeviceProblem::Blocked,
            PA_ERR_NOENTITY => CallDeviceProblem::Missing,
            _ => CallDeviceProblem::Failed,
        }
    }

    unsafe fn connect(&mut self, userdata: *mut c_void) -> CallDeviceProblem {
        let props = unsafe { (self.lib.proplist_new)() };
        if props.is_null() {
            return CallDeviceProblem::Failed;
        }

        let res = (|| unsafe {
            (self.lib.proplist_sets)(props, KEY_MEDIA_ROLE.as_ptr(), VAL_PHONE.as_ptr());
            (self.lib.proplist_sets)(props, KEY_FILTER_WANT.as_ptr(), VAL_ECHO_CANCEL.as_ptr());
            (self.lib.proplist_sets)(props, KEY_APP_NAME.as_ptr(), APP_NAME.as_ptr());

            let api = (self.lib.mainloop_get_api)(self.mloop);
            self.context =
                (self.lib.context_new_with_proplist)(api, APP_NAME.as_ptr(), props);
            if self.context.is_null() {
                return CallDeviceProblem::Failed;
            }
            (self.lib.context_set_state_callback)(
                self.context,
                Some(Self::on_context_state),
                userdata,
            );
            if (self.lib.context_connect)(self.context, ptr::null(), 0, ptr::null()) < 0 {
                return self.problem_of();
            }

            loop {
                let state = (self.lib.context_get_state)(self.context);
                if state == PA_CONTEXT_READY {
                    break;
                }
                if state == PA_CONTEXT_FAILED || state == PA_CONTEXT_TERMINATED {
                    return self.problem_of();
                }
                (self.lib.mainloop_wait)(self.mloop);
            }

            let spec = PaSampleSpec {
                format: PA_SAMPLE_S16LE,
                rate: self.sample_rate as u32,
                channels: 1,
            };
            let stream_name = if self.record {
                MIC_STREAM_NAME
            } else {
                SPK_STREAM_NAME
            };
            self.stream = (self.lib.stream_new_with_proplist)(
                self.context,
                stream_name.as_ptr(),
                &spec,
                ptr::null(),
                props,
            );
            if self.stream.is_null() {
                return self.problem_of();
            }

            (self.lib.stream_set_state_callback)(
                self.stream,
                Some(Self::on_stream_state),
                userdata,
            );

            let bytes_per_ms = ((self.sample_rate as u32) / 1000).saturating_mul(2).max(2);
            let connected = if self.record {
                (self.lib.stream_set_read_callback)(
                    self.stream,
                    Some(Self::on_read),
                    userdata,
                );
                let attr = PaBufferAttr {
                    maxlength: u32::MAX,
                    tlength: u32::MAX,
                    prebuf: u32::MAX,
                    minreq: u32::MAX,
                    fragsize: 20 * bytes_per_ms,
                };
                (self.lib.stream_connect_record)(
                    self.stream,
                    ptr::null(),
                    &attr,
                    PA_STREAM_ADJUST_LATENCY,
                )
            } else {
                let attr = PaBufferAttr {
                    maxlength: 500 * bytes_per_ms,
                    tlength: 80 * bytes_per_ms,
                    prebuf: 40 * bytes_per_ms,
                    minreq: u32::MAX,
                    fragsize: u32::MAX,
                };
                (self.lib.stream_connect_playback)(
                    self.stream,
                    ptr::null(),
                    &attr,
                    PA_STREAM_ADJUST_LATENCY
                        | PA_STREAM_AUTO_TIMING_UPDATE
                        | PA_STREAM_INTERPOLATE_TIMING,
                    ptr::null(),
                    ptr::null_mut(),
                )
            };

            if connected < 0 {
                return self.problem_of();
            }

            loop {
                let state = (self.lib.stream_get_state)(self.stream);
                if state == PA_STREAM_READY {
                    return CallDeviceProblem::None;
                }
                if state == PA_STREAM_FAILED || state == PA_STREAM_TERMINATED {
                    return self.problem_of();
                }
                (self.lib.mainloop_wait)(self.mloop);
            }
        })();

        unsafe { (self.lib.proplist_free)(props) };
        res
    }
}

impl Drop for PulseCallInner {
    fn drop(&mut self) {
        if self.mloop.is_null() {
            return;
        }
        unsafe {
            let in_thread = (self.lib.mainloop_in_thread)(self.mloop) != 0;
            if !in_thread {
                (self.lib.mainloop_lock)(self.mloop);
            }
            if !self.disposed.swap(true, Ordering::AcqRel) {
                if !self.stream.is_null() {
                    (self.lib.stream_set_state_callback)(self.stream, None, ptr::null_mut());
                    if self.record {
                        (self.lib.stream_set_read_callback)(self.stream, None, ptr::null_mut());
                    }
                    (self.lib.stream_disconnect)(self.stream);
                    (self.lib.stream_unref)(self.stream);
                    self.stream = ptr::null_mut();
                }
                if !self.context.is_null() {
                    (self.lib.context_set_state_callback)(self.context, None, ptr::null_mut());
                    (self.lib.context_disconnect)(self.context);
                    (self.lib.context_unref)(self.context);
                    self.context = ptr::null_mut();
                }
            }
            if !in_thread {
                (self.lib.mainloop_unlock)(self.mloop);
                (self.lib.mainloop_stop)(self.mloop);
                (self.lib.mainloop_free)(self.mloop);
            }
            self.mloop = ptr::null_mut();
        }
    }
}

pub struct PulseCallStream {
    inner: Box<PulseCallInner>,
}

impl PulseCallStream {
    fn open_sync(
        record: bool,
        sample_rate: i32,
        samples: Option<CallSamples>,
    ) -> Result<Self, CallDeviceProblem> {
        if sample_rate <= 0 {
            return Err(CallDeviceProblem::Failed);
        }
        if pulse_disabled_by_env() {
            return Err(CallDeviceProblem::Missing);
        }
        let Some(lib) = PulseLib::get() else {
            Diag::log("Call audio: no PulseAudio client library");
            return Err(CallDeviceProblem::Missing);
        };

        let mloop = unsafe { (lib.mainloop_new)() };
        if mloop.is_null() {
            return Err(CallDeviceProblem::Failed);
        }
        if unsafe { (lib.mainloop_start)(mloop) } < 0 {
            unsafe { (lib.mainloop_free)(mloop) };
            return Err(CallDeviceProblem::Failed);
        }

        let mut inner = Box::new(PulseCallInner {
            lib,
            record,
            sample_rate,
            samples,
            mloop,
            context: ptr::null_mut(),
            stream: ptr::null_mut(),
            disposed: AtomicBool::new(false),
        });

        let userdata: *mut c_void = (&mut *inner as *mut PulseCallInner).cast();
        let problem = unsafe {
            (lib.mainloop_lock)(mloop);
            let res = inner.connect(userdata);
            (lib.mainloop_unlock)(mloop);
            res
        };

        if problem == CallDeviceProblem::None {
            Ok(Self { inner })
        } else {
            drop(inner);
            Err(problem)
        }
    }

    pub fn open_microphone_async(
        sample_rate: i32,
        samples: CallSamples,
    ) -> BoxFuture<'static, CallDevice<Box<dyn MicrophoneCapture>>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("holm-call-mic-open".to_string())
            .spawn(move || {
                let res = match Self::open_sync(true, sample_rate, Some(samples)) {
                    Ok(stream) => CallDevice::ok(Box::new(stream) as Box<dyn MicrophoneCapture>),
                    Err(problem) => CallDevice::fail(problem),
                };
                let _ = tx.send(res);
            });
        if spawned.is_err() {
            return Box::pin(std::future::ready(CallDevice::fail(
                CallDeviceProblem::Failed,
            )));
        }
        Box::pin(async move {
            rx.await
                .unwrap_or_else(|_| CallDevice::fail(CallDeviceProblem::Failed))
        })
    }

    pub fn open_speaker_async(
        sample_rate: i32,
    ) -> BoxFuture<'static, CallDevice<Box<dyn SpeakerOutput>>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("holm-call-spk-open".to_string())
            .spawn(move || {
                let res = match Self::open_sync(false, sample_rate, None) {
                    Ok(stream) => CallDevice::ok(Box::new(stream) as Box<dyn SpeakerOutput>),
                    Err(problem) => CallDevice::fail(problem),
                };
                let _ = tx.send(res);
            });
        if spawned.is_err() {
            return Box::pin(std::future::ready(CallDevice::fail(
                CallDeviceProblem::Failed,
            )));
        }
        Box::pin(async move {
            rx.await
                .unwrap_or_else(|_| CallDevice::fail(CallDeviceProblem::Failed))
        })
    }
}

impl MicrophoneCapture for PulseCallStream {}

impl SpeakerOutput for PulseCallStream {
    fn write(&self, samples: &[i16]) {
        if self.inner.record || samples.is_empty() || self.inner.mloop.is_null() {
            return;
        }
        unsafe {
            self.inner.lib.locked(self.inner.mloop, || {
                if self.inner.disposed.load(Ordering::Acquire)
                    || self.inner.stream.is_null()
                    || (self.inner.lib.stream_get_state)(self.inner.stream) != PA_STREAM_READY
                {
                    return;
                }
                let rc = (self.inner.lib.stream_write)(
                    self.inner.stream,
                    samples.as_ptr().cast(),
                    std::mem::size_of_val(samples),
                    ptr::null(),
                    0,
                    0,
                );
                if rc < 0 {
                    let err = (self.inner.lib.context_errno)(self.inner.context);
                    Diag::log(&format!("Call speakers: PulseAudio error {err}"));
                }
            });
        }
    }

    fn buffered_ms(&self) -> i32 {
        if self.inner.record || self.inner.mloop.is_null() {
            return 0;
        }
        unsafe {
            self.inner.lib.locked(self.inner.mloop, || {
                if self.inner.disposed.load(Ordering::Acquire)
                    || self.inner.stream.is_null()
                    || (self.inner.lib.stream_get_state)(self.inner.stream) != PA_STREAM_READY
                {
                    return 0;
                }
                let mut usec: u64 = 0;
                let mut negative: c_int = 0;
                if (self.inner.lib.stream_get_latency)(
                    self.inner.stream,
                    &mut usec,
                    &mut negative,
                ) < 0
                    || negative != 0
                {
                    return 0;
                }
                (usec / 1000).min(i32::MAX as u64) as i32
            })
        }
    }
}

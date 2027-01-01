//! Runtime loader (`libloading`) for `libpulse.so.0` without `libpulse-dev` headers.

pub mod abi;

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

use libloading::Library;

use abi::*;

macro_rules! load_sym {
    ($lib:expr, $name:literal, $ty:ty) => {{
        let sym: libloading::Symbol<'_, $ty> = $lib.get($name).ok()?;
        *sym
    }};
}

/// Dynamically loaded `libpulse.so.0` function pointers.
pub struct PulseLib {
    _lib: Library,

    pub mainloop_new: unsafe extern "C" fn() -> *mut c_void,
    pub mainloop_start: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub mainloop_stop: unsafe extern "C" fn(*mut c_void),
    pub mainloop_free: unsafe extern "C" fn(*mut c_void),
    pub mainloop_lock: unsafe extern "C" fn(*mut c_void),
    pub mainloop_unlock: unsafe extern "C" fn(*mut c_void),
    pub mainloop_wait: unsafe extern "C" fn(*mut c_void),
    pub mainloop_signal: unsafe extern "C" fn(*mut c_void, c_int),
    pub mainloop_in_thread: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub mainloop_get_api: unsafe extern "C" fn(*mut c_void) -> *mut c_void,

    pub context_new: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub context_new_with_proplist:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void) -> *mut c_void,
    pub context_unref: unsafe extern "C" fn(*mut c_void),
    pub context_connect:
        unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *const c_void) -> c_int,
    pub context_disconnect: unsafe extern "C" fn(*mut c_void),
    pub context_get_state: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub context_errno: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub context_set_state_callback:
        unsafe extern "C" fn(*mut c_void, Option<ContextNotifyCb>, *mut c_void),
    pub context_set_subscribe_callback:
        unsafe extern "C" fn(*mut c_void, Option<ContextSubscribeCb>, *mut c_void),
    pub context_subscribe:
        unsafe extern "C" fn(*mut c_void, u32, *const c_void, *mut c_void) -> *mut c_void,
    pub context_get_server_info:
        unsafe extern "C" fn(*mut c_void, ServerInfoCb, *mut c_void) -> *mut c_void,
    pub context_get_sink_info_by_name:
        unsafe extern "C" fn(*mut c_void, *const c_char, SinkInfoCb, *mut c_void) -> *mut c_void,
    pub context_get_sink_info_list:
        unsafe extern "C" fn(*mut c_void, SinkInfoCb, *mut c_void) -> *mut c_void,
    pub context_set_default_sink:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, *mut c_void) -> *mut c_void,
    pub context_set_sink_volume_by_name: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const PaCVolume,
        *const c_void,
        *mut c_void,
    ) -> *mut c_void,
    pub context_set_sink_mute_by_name: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        c_int,
        *const c_void,
        *mut c_void,
    ) -> *mut c_void,
    pub context_get_sink_input_info_list:
        unsafe extern "C" fn(*mut c_void, SinkInputInfoCb, *mut c_void) -> *mut c_void,
    pub context_set_sink_input_volume: unsafe extern "C" fn(
        *mut c_void,
        u32,
        *const PaCVolume,
        Option<ContextSuccessCb>,
        *mut c_void,
    ) -> *mut c_void,
    pub context_set_sink_input_mute: unsafe extern "C" fn(
        *mut c_void,
        u32,
        c_int,
        Option<ContextSuccessCb>,
        *mut c_void,
    ) -> *mut c_void,
    pub context_get_source_info_list:
        unsafe extern "C" fn(*mut c_void, SourceInfoCb, *mut c_void) -> *mut c_void,
    pub context_get_source_output_info_list:
        unsafe extern "C" fn(*mut c_void, SourceOutputInfoCb, *mut c_void) -> *mut c_void,
    pub context_set_source_mute_by_name: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        c_int,
        *const c_void,
        *mut c_void,
    ) -> *mut c_void,

    pub stream_new: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const PaSampleSpec,
        *const c_void,
    ) -> *mut c_void,
    pub stream_new_with_proplist: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const PaSampleSpec,
        *const c_void,
        *mut c_void,
    ) -> *mut c_void,
    pub stream_unref: unsafe extern "C" fn(*mut c_void),
    pub stream_get_state: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub stream_set_state_callback:
        unsafe extern "C" fn(*mut c_void, Option<StreamNotifyCb>, *mut c_void),
    pub stream_connect_record:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const PaBufferAttr, u32) -> c_int,
    pub stream_connect_playback: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const PaBufferAttr,
        u32,
        *const c_void,
        *mut c_void,
    ) -> c_int,
    pub stream_disconnect: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub stream_set_read_callback:
        unsafe extern "C" fn(*mut c_void, Option<StreamRequestCb>, *mut c_void),
    pub stream_peek:
        unsafe extern "C" fn(*mut c_void, *mut *const c_void, *mut usize) -> c_int,
    pub stream_drop: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub stream_write: unsafe extern "C" fn(
        *mut c_void,
        *const c_void,
        usize,
        *const c_void,
        i64,
        c_int,
    ) -> c_int,
    pub stream_get_latency: unsafe extern "C" fn(*mut c_void, *mut u64, *mut c_int) -> c_int,

    pub operation_unref: unsafe extern "C" fn(*mut c_void),
    pub operation_get_state: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub proplist_new: unsafe extern "C" fn() -> *mut c_void,
    pub proplist_free: unsafe extern "C" fn(*mut c_void),
    pub proplist_sets:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub proplist_gets: unsafe extern "C" fn(*const c_void, *const c_char) -> *const c_char,
}

unsafe impl Send for PulseLib {}
unsafe impl Sync for PulseLib {}

impl PulseLib {
    pub fn get() -> Option<&'static Self> {
        static LIB: OnceLock<Option<PulseLib>> = OnceLock::new();
        LIB.get_or_init(Self::load).as_ref()
    }

    fn load() -> Option<Self> {
        let lib = unsafe { Library::new("libpulse.so.0") }.ok()?;
        unsafe {
            Some(Self {
                mainloop_new: load_sym!(lib, b"pa_threaded_mainloop_new\0", _),
                mainloop_start: load_sym!(lib, b"pa_threaded_mainloop_start\0", _),
                mainloop_stop: load_sym!(lib, b"pa_threaded_mainloop_stop\0", _),
                mainloop_free: load_sym!(lib, b"pa_threaded_mainloop_free\0", _),
                mainloop_lock: load_sym!(lib, b"pa_threaded_mainloop_lock\0", _),
                mainloop_unlock: load_sym!(lib, b"pa_threaded_mainloop_unlock\0", _),
                mainloop_wait: load_sym!(lib, b"pa_threaded_mainloop_wait\0", _),
                mainloop_signal: load_sym!(lib, b"pa_threaded_mainloop_signal\0", _),
                mainloop_in_thread: load_sym!(lib, b"pa_threaded_mainloop_in_thread\0", _),
                mainloop_get_api: load_sym!(lib, b"pa_threaded_mainloop_get_api\0", _),

                context_new: load_sym!(lib, b"pa_context_new\0", _),
                context_new_with_proplist: load_sym!(lib, b"pa_context_new_with_proplist\0", _),
                context_unref: load_sym!(lib, b"pa_context_unref\0", _),
                context_connect: load_sym!(lib, b"pa_context_connect\0", _),
                context_disconnect: load_sym!(lib, b"pa_context_disconnect\0", _),
                context_get_state: load_sym!(lib, b"pa_context_get_state\0", _),
                context_errno: load_sym!(lib, b"pa_context_errno\0", _),
                context_set_state_callback: load_sym!(lib, b"pa_context_set_state_callback\0", _),
                context_set_subscribe_callback: load_sym!(
                    lib,
                    b"pa_context_set_subscribe_callback\0",
                    _
                ),
                context_subscribe: load_sym!(lib, b"pa_context_subscribe\0", _),
                context_get_server_info: load_sym!(lib, b"pa_context_get_server_info\0", _),
                context_get_sink_info_by_name: load_sym!(
                    lib,
                    b"pa_context_get_sink_info_by_name\0",
                    _
                ),
                context_get_sink_info_list: load_sym!(lib, b"pa_context_get_sink_info_list\0", _),
                context_set_default_sink: load_sym!(lib, b"pa_context_set_default_sink\0", _),
                context_set_sink_volume_by_name: load_sym!(
                    lib,
                    b"pa_context_set_sink_volume_by_name\0",
                    _
                ),
                context_set_sink_mute_by_name: load_sym!(
                    lib,
                    b"pa_context_set_sink_mute_by_name\0",
                    _
                ),
                context_get_sink_input_info_list: load_sym!(
                    lib,
                    b"pa_context_get_sink_input_info_list\0",
                    _
                ),
                context_set_sink_input_volume: load_sym!(
                    lib,
                    b"pa_context_set_sink_input_volume\0",
                    _
                ),
                context_set_sink_input_mute: load_sym!(
                    lib,
                    b"pa_context_set_sink_input_mute\0",
                    _
                ),
                context_get_source_info_list: load_sym!(
                    lib,
                    b"pa_context_get_source_info_list\0",
                    _
                ),
                context_get_source_output_info_list: load_sym!(
                    lib,
                    b"pa_context_get_source_output_info_list\0",
                    _
                ),
                context_set_source_mute_by_name: load_sym!(
                    lib,
                    b"pa_context_set_source_mute_by_name\0",
                    _
                ),

                stream_new: load_sym!(lib, b"pa_stream_new\0", _),
                stream_new_with_proplist: load_sym!(lib, b"pa_stream_new_with_proplist\0", _),
                stream_unref: load_sym!(lib, b"pa_stream_unref\0", _),
                stream_get_state: load_sym!(lib, b"pa_stream_get_state\0", _),
                stream_set_state_callback: load_sym!(lib, b"pa_stream_set_state_callback\0", _),
                stream_connect_record: load_sym!(lib, b"pa_stream_connect_record\0", _),
                stream_connect_playback: load_sym!(lib, b"pa_stream_connect_playback\0", _),
                stream_disconnect: load_sym!(lib, b"pa_stream_disconnect\0", _),
                stream_set_read_callback: load_sym!(lib, b"pa_stream_set_read_callback\0", _),
                stream_peek: load_sym!(lib, b"pa_stream_peek\0", _),
                stream_drop: load_sym!(lib, b"pa_stream_drop\0", _),
                stream_write: load_sym!(lib, b"pa_stream_write\0", _),
                stream_get_latency: load_sym!(lib, b"pa_stream_get_latency\0", _),

                operation_unref: load_sym!(lib, b"pa_operation_unref\0", _),
                operation_get_state: load_sym!(lib, b"pa_operation_get_state\0", _),
                proplist_new: load_sym!(lib, b"pa_proplist_new\0", _),
                proplist_free: load_sym!(lib, b"pa_proplist_free\0", _),
                proplist_sets: load_sym!(lib, b"pa_proplist_sets\0", _),
                proplist_gets: load_sym!(lib, b"pa_proplist_gets\0", _),

                _lib: lib,
            })
        }
    }

    /// Runs `f` with the PulseAudio threaded mainloop lock held (unless already on its thread).
    ///
    /// # Safety
    /// `mloop` must be a valid `pa_threaded_mainloop*`.
    pub unsafe fn locked<R>(&self, mloop: *mut c_void, f: impl FnOnce() -> R) -> R {
        unsafe {
            if (self.mainloop_in_thread)(mloop) != 0 {
                f()
            } else {
                (self.mainloop_lock)(mloop);
                let res = f();
                (self.mainloop_unlock)(mloop);
                res
            }
        }
    }

    /// Safely reads a nullable UTF-8 C string pointer.
    ///
    /// # Safety
    /// `ptr` must either be null or point to a valid NUL-terminated C string.
    pub unsafe fn cstr_to_string(ptr: *const c_char) -> String {
        if ptr.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
        }
    }

    /// Reads a proplist entry by key.
    ///
    /// # Safety
    /// `proplist` must be null or a valid `pa_proplist*`.
    pub unsafe fn proplist_get(&self, proplist: *const c_void, key: &CStr) -> String {
        if proplist.is_null() {
            return String::new();
        }
        unsafe {
            let ptr = (self.proplist_gets)(proplist, key.as_ptr());
            Self::cstr_to_string(ptr)
        }
    }

    /// Unrefs an operation pointer if non-null.
    ///
    /// # Safety
    /// `op` must be null or a valid `pa_operation*`.
    pub unsafe fn unref_op(&self, op: *mut c_void) {
        if !op.is_null() {
            unsafe { (self.operation_unref)(op) };
        }
    }
}

/// Checks if a PulseAudio server is likely disabled in headless CI tests
/// (e.g. when `PULSE_SERVER=""` is explicitly set to empty).
pub fn pulse_disabled_by_env() -> bool {
    matches!(std::env::var_os("PULSE_SERVER"), Some(v) if v.is_empty())
}

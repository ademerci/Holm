//! Verified 64-bit LP64 C ABI structs and constants for `libpulse.so.0`.

use std::ffi::{c_char, c_int, c_void};

pub const PA_CONTEXT_READY: i32 = 4;
pub const PA_CONTEXT_FAILED: i32 = 5;
pub const PA_CONTEXT_TERMINATED: i32 = 6;
pub const PA_CONTEXT_NOFAIL: i32 = 2;

pub const PA_SUBSCRIPTION_MASK_SINK: u32 = 0x0001;
pub const PA_SUBSCRIPTION_MASK_SOURCE: u32 = 0x0002;
pub const PA_SUBSCRIPTION_MASK_SINK_INPUT: u32 = 0x0004;
pub const PA_SUBSCRIPTION_MASK_SOURCE_OUTPUT: u32 = 0x0008;
pub const PA_SUBSCRIPTION_MASK_SERVER: u32 = 0x0080;

pub const PA_SUBSCRIPTION_EVENT_FACILITY_MASK: i32 = 0x000F;
pub const PA_SUBSCRIPTION_EVENT_SINK: i32 = 0;
pub const PA_SUBSCRIPTION_EVENT_SERVER: i32 = 7;

pub const PA_VOLUME_NORM: u32 = 0x10000;
pub const PA_SAMPLE_S16LE: i32 = 3;
pub const PA_SAMPLE_FLOAT32LE: i32 = 5;
pub const PA_STREAM_READY: i32 = 2;
pub const PA_STREAM_FAILED: i32 = 3;
pub const PA_STREAM_TERMINATED: i32 = 4;
pub const PA_STREAM_INTERPOLATE_TIMING: u32 = 0x0002;
pub const PA_STREAM_AUTO_TIMING_UPDATE: u32 = 0x0008;
pub const PA_STREAM_ADJUST_LATENCY: u32 = 0x2000;
pub const PA_ERR_ACCESS: i32 = 1;
pub const PA_ERR_NOENTITY: i32 = 5;
pub const PA_OPERATION_RUNNING: i32 = 0;
pub const PA_INVALID_INDEX: u32 = u32::MAX;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct PaSampleSpec {
    pub format: i32,
    pub rate: u32,
    pub channels: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct PaChannelMap {
    pub channels: u8,
    pub map: [i32; 32],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct PaCVolume {
    pub channels: u8,
    pub values: [u32; 32],
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct PaBufferAttr {
    pub maxlength: u32,
    pub tlength: u32,
    pub prebuf: u32,
    pub minreq: u32,
    pub fragsize: u32,
}

#[repr(C)]
pub struct PaServerInfo {
    pub user_name: *const c_char,
    pub host_name: *const c_char,
    pub server_version: *const c_char,
    pub server_name: *const c_char,
    pub sample_spec: PaSampleSpec,
    pub default_sink_name: *const c_char,
    pub default_source_name: *const c_char,
}

#[repr(C)]
pub struct PaSinkPortInfo {
    pub name: *const c_char,
}

#[repr(C)]
pub struct PaSinkInfo {
    pub name: *const c_char,
    pub index: u32,
    pub description: *const c_char,
    pub sample_spec: PaSampleSpec,
    pub channel_map: PaChannelMap,
    pub owner_module: u32,
    pub volume: PaCVolume,
    pub mute: i32,
    pub monitor_source: u32,
    pub monitor_source_name: *const c_char,
    pub latency: u64,
    pub driver: *const c_char,
    pub flags: i32,
    pub proplist: *const c_void,
    pub configured_latency: u64,
    pub base_volume: u32,
    pub state: i32,
    pub n_volume_steps: u32,
    pub card: u32,
    pub n_ports: u32,
    pub ports: *const *const PaSinkPortInfo,
    pub active_port: *const PaSinkPortInfo,
}

#[repr(C)]
pub struct PaSourceInfo {
    pub name: *const c_char,
    pub index: u32,
    pub description: *const c_char,
    pub sample_spec: PaSampleSpec,
    pub channel_map: PaChannelMap,
    pub owner_module: u32,
    pub volume: PaCVolume,
    pub mute: i32,
    pub monitor_of_sink: u32,
}

#[repr(C)]
pub struct PaSinkInputInfo {
    pub index: u32,
    pub name: *const c_char,
    pub owner_module: u32,
    pub client: u32,
    pub sink: u32,
    pub sample_spec: PaSampleSpec,
    pub channel_map: PaChannelMap,
    pub volume: PaCVolume,
    pub buffer_usec: u64,
    pub sink_usec: u64,
    pub resample_method: *const c_char,
    pub driver: *const c_char,
    pub mute: i32,
    pub proplist: *const c_void,
    pub corked: i32,
}

#[repr(C)]
pub struct PaSourceOutputInfo {
    pub index: u32,
    pub name: *const c_char,
    pub owner_module: u32,
    pub client: u32,
    pub source: u32,
    pub sample_spec: PaSampleSpec,
    pub channel_map: PaChannelMap,
    pub buffer_usec: u64,
    pub source_usec: u64,
    pub resample_method: *const c_char,
    pub driver: *const c_char,
    pub proplist: *const c_void,
    pub corked: i32,
}

pub type ContextNotifyCb = unsafe extern "C" fn(context: *mut c_void, userdata: *mut c_void);
pub type ContextSuccessCb =
    unsafe extern "C" fn(context: *mut c_void, success: c_int, userdata: *mut c_void);
pub type ContextSubscribeCb =
    unsafe extern "C" fn(context: *mut c_void, event_type: c_int, idx: u32, userdata: *mut c_void);
pub type ServerInfoCb =
    unsafe extern "C" fn(context: *mut c_void, info: *const PaServerInfo, userdata: *mut c_void);
pub type SinkInfoCb = unsafe extern "C" fn(
    context: *mut c_void,
    info: *const PaSinkInfo,
    eol: c_int,
    userdata: *mut c_void,
);
pub type SourceInfoCb = unsafe extern "C" fn(
    context: *mut c_void,
    info: *const PaSourceInfo,
    eol: c_int,
    userdata: *mut c_void,
);
pub type SinkInputInfoCb = unsafe extern "C" fn(
    context: *mut c_void,
    info: *const PaSinkInputInfo,
    eol: c_int,
    userdata: *mut c_void,
);
pub type SourceOutputInfoCb = unsafe extern "C" fn(
    context: *mut c_void,
    info: *const PaSourceOutputInfo,
    eol: c_int,
    userdata: *mut c_void,
);
pub type StreamNotifyCb = unsafe extern "C" fn(stream: *mut c_void, userdata: *mut c_void);
pub type StreamRequestCb =
    unsafe extern "C" fn(stream: *mut c_void, nbytes: usize, userdata: *mut c_void);

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn pulse_lp64_abi_offsets_match_verified_c_layout() {
        assert_eq!(size_of::<PaSampleSpec>(), 12);
        assert_eq!(size_of::<PaChannelMap>(), 132);
        assert_eq!(size_of::<PaCVolume>(), 132);

        // PaServerInfo
        assert_eq!(offset_of!(PaServerInfo, default_sink_name), 48);
        assert_eq!(offset_of!(PaServerInfo, default_source_name), 56);

        // PaSinkPortInfo
        assert_eq!(offset_of!(PaSinkPortInfo, name), 0);

        // PaSinkInfo
        assert_eq!(offset_of!(PaSinkInfo, name), 0);
        assert_eq!(offset_of!(PaSinkInfo, description), 16);
        assert_eq!(offset_of!(PaSinkInfo, volume) + offset_of!(PaCVolume, channels), 172);
        assert_eq!(offset_of!(PaSinkInfo, volume) + offset_of!(PaCVolume, values), 176);
        assert_eq!(offset_of!(PaSinkInfo, mute), 304);
        assert_eq!(offset_of!(PaSinkInfo, proplist), 344);
        assert_eq!(offset_of!(PaSinkInfo, active_port), 392);

        // PaSourceInfo
        assert_eq!(offset_of!(PaSourceInfo, name), 0);
        assert_eq!(offset_of!(PaSourceInfo, index), 8);
        assert_eq!(offset_of!(PaSourceInfo, mute), 304);
        assert_eq!(offset_of!(PaSourceInfo, monitor_of_sink), 308);

        // PaSinkInputInfo
        assert_eq!(offset_of!(PaSinkInputInfo, index), 0);
        assert_eq!(
            offset_of!(PaSinkInputInfo, volume) + offset_of!(PaCVolume, channels),
            172
        );
        assert_eq!(
            offset_of!(PaSinkInputInfo, volume) + offset_of!(PaCVolume, values),
            176
        );
        assert_eq!(offset_of!(PaSinkInputInfo, mute), 336);
        assert_eq!(offset_of!(PaSinkInputInfo, proplist), 344);
        assert_eq!(offset_of!(PaSinkInputInfo, corked), 352);

        // PaSourceOutputInfo
        assert_eq!(offset_of!(PaSourceOutputInfo, source), 24);
        assert_eq!(offset_of!(PaSourceOutputInfo, proplist), 208);
        assert_eq!(offset_of!(PaSourceOutputInfo, corked), 216);
    }
}

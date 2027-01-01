//! Core Audio calls of C.6: default render volume, outputs, microphone mute. Each returns raw values or `None`.
//! shortcut: called on the job pool, one COM listing per call, no `IMMNotificationClient` or
//! `RegisterControlChangeNotify` yet (docs/findings-pkg-1-2-g1.md 3), upgrade when the system events thread waits on handles.

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, eCapture, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::GUID;

use crate::pure::audio::RawOutput;

/// The event context of Holm's own changes (*proposal*: one constant of this crate); a notice with it is not reported.
pub const CONTEXT: GUID = GUID::from_u128(0x7b0e_4a1c_9d4f_4c2e_8a61_5f3d_2c71_9e04);

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe {
        // The pool's threads join the multi-threaded apartment once; a second call only answers S_FALSE.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
    }
}

fn default(flow: EDataFlow, role: ERole) -> Option<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(flow, role).ok() }
}

fn volume_of(flow: EDataFlow, role: ERole) -> Option<IAudioEndpointVolume> {
    unsafe { default(flow, role)?.Activate(CLSCTX_ALL, None).ok() }
}

fn id(d: &IMMDevice) -> Option<String> {
    unsafe {
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn prop_string(d: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let store = d.OpenPropertyStore(STGM_READ).ok()?;
        let mut v = store.GetValue(key).ok()?;
        let s = PropVariantToStringAlloc(&v).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        });
        let _ = PropVariantClear(&mut v);
        s
    }
}

fn prop_u32(d: &IMMDevice, key: &PROPERTYKEY) -> Option<u32> {
    unsafe {
        let store = d.OpenPropertyStore(STGM_READ).ok()?;
        let mut v = store.GetValue(key).ok()?;
        let n = PropVariantToUInt32(&v).ok();
        let _ = PropVariantClear(&mut v);
        n
    }
}

/// Level and mute of the default render device for *multimedia*; `None` without a device.
pub fn volume() -> Option<(f32, bool)> {
    let v = volume_of(eRender, eMultimedia)?;
    unsafe {
        Some((
            v.GetMasterVolumeLevelScalar().ok()?,
            v.GetMute().ok()?.as_bool(),
        ))
    }
}

/// `SetVolume`: a level above 0 also unmutes.
pub fn set_volume(level: f32) -> bool {
    let Some(v) = volume_of(eRender, eMultimedia) else {
        return false;
    };
    unsafe {
        v.SetMasterVolumeLevelScalar(level, &CONTEXT).is_ok()
            && (level <= 0.0 || v.SetMute(false, &CONTEXT).is_ok())
    }
}

pub fn set_mute(on: bool) -> bool {
    volume_of(eRender, eMultimedia).is_some_and(|v| unsafe { v.SetMute(on, &CONTEXT).is_ok() })
}

/// Active render endpoints and the id of the default for *multimedia*.
pub fn outputs() -> (Vec<RawOutput>, Option<String>) {
    let Some(e) = enumerator() else {
        return (Vec::new(), None);
    };
    let mut list = Vec::new();
    unsafe {
        if let Ok(c) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            for i in 0..c.GetCount().unwrap_or(0) {
                let Ok(d) = c.Item(i) else { continue };
                let Some(id) = id(&d) else { continue };
                list.push(RawOutput {
                    id,
                    name: prop_string(&d, &PKEY_Device_FriendlyName),
                    form_factor: prop_u32(&d, &PKEY_AudioEndpoint_FormFactor),
                });
            }
        }
        let current = e
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .and_then(|d| id(&d));
        (list, current)
    }
}

/// Sets mute on one default capture device; `Err` carries the HRESULT, 1168 (not found) without a device.
fn mic_set(role: ERole, on: bool) -> Result<(), i32> {
    let v = volume_of(eCapture, role).ok_or(1168)?;
    unsafe { v.SetMute(on, &CONTEXT) }.map_err(|e| e.code().0)
}

/// `MuteMic`: *console* and *communications*, both always tried.
pub fn mic_mute(on: bool) -> (Result<(), i32>, Result<(), i32>) {
    (mic_set(eConsole, on), mic_set(eCommunications, on))
}

/// The state reported: that of *console*; `None` without a capture device.
pub fn mic_muted() -> Option<bool> {
    let v = volume_of(eCapture, eConsole)?;
    unsafe { v.GetMute().ok().map(|b| b.as_bool()) }
}

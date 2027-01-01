//! Core Audio calls of C.6: default render volume, outputs, microphone mute. Each returns raw values or `None`.
//! Reads and writes run on the job pool; the notices (`Watch`) live on the system events thread.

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

// --- Notices (C.6): static COM objects, no reference count, that post to window *H* ---

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{E_NOINTERFACE, HWND, LPARAM, PROPERTYKEY as Key, S_OK, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Vtbl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, IMMNotificationClient, IMMNotificationClient_Vtbl,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR};

/// Posted to *H*: `wParam` is the kind, `lParam` of `OUTSIDE` the level's bits and the mute flag (bit 32).
pub const NOTICE: u32 = WM_APP + 5;
pub const OUTSIDE: usize = 1;
pub const NEW_DEFAULT: usize = 2;
pub const LIST: usize = 3;

static H: AtomicIsize = AtomicIsize::new(0);

fn post(kind: usize, lp: isize) {
    let h = H.load(Ordering::Acquire);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), NOTICE, WPARAM(kind), LPARAM(lp)) };
    }
}

#[repr(C)]
struct Obj<V: 'static> {
    vtbl: &'static V,
}

unsafe extern "system" fn add_ref(_: *mut c_void) -> u32 {
    1
}
unsafe extern "system" fn release(_: *mut c_void) -> u32 {
    1
}
unsafe fn qi(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void, mine: GUID) -> HRESULT {
    let iid = unsafe { *iid };
    if iid == mine || iid == IUnknown::IID {
        unsafe { *out = this };
        S_OK
    } else {
        unsafe { *out = std::ptr::null_mut() };
        E_NOINTERFACE
    }
}

unsafe extern "system" fn qi_client(
    t: *mut c_void,
    i: *const GUID,
    o: *mut *mut c_void,
) -> HRESULT {
    unsafe { qi(t, i, o, IMMNotificationClient::IID) }
}
unsafe extern "system" fn state_changed(_: *mut c_void, _: PCWSTR, _: DEVICE_STATE) -> HRESULT {
    post(LIST, 0);
    S_OK
}
unsafe extern "system" fn added_or_removed(_: *mut c_void, _: PCWSTR) -> HRESULT {
    post(LIST, 0);
    S_OK
}
unsafe extern "system" fn default_changed(
    _: *mut c_void,
    flow: EDataFlow,
    role: ERole,
    _: PCWSTR,
) -> HRESULT {
    if flow == eRender && role == eMultimedia {
        post(NEW_DEFAULT, 0);
    }
    S_OK
}
unsafe extern "system" fn property_changed(_: *mut c_void, _: PCWSTR, _: Key) -> HRESULT {
    S_OK
}

unsafe extern "system" fn qi_volume(
    t: *mut c_void,
    i: *const GUID,
    o: *mut *mut c_void,
) -> HRESULT {
    unsafe { qi(t, i, o, IAudioEndpointVolumeCallback::IID) }
}
/// Holm's own changes carry `CONTEXT` and are not reported.
unsafe extern "system" fn on_notify(
    _: *mut c_void,
    d: *mut AUDIO_VOLUME_NOTIFICATION_DATA,
) -> HRESULT {
    if let Some(d) = unsafe { d.as_ref() }
        && d.guidEventContext != CONTEXT
    {
        post(OUTSIDE, pack(d.fMasterVolume, d.bMuted.as_bool()));
    }
    S_OK
}

pub fn pack(level: f32, muted: bool) -> isize {
    (level.to_bits() as u64 | (muted as u64) << 32) as isize
}
pub fn unpack(lp: isize) -> (f32, bool) {
    (f32::from_bits(lp as u64 as u32), (lp as u64 >> 32) & 1 != 0)
}

static CLIENT_VTBL: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: qi_client,
        AddRef: add_ref,
        Release: release,
    },
    OnDeviceStateChanged: state_changed,
    OnDeviceAdded: added_or_removed,
    OnDeviceRemoved: added_or_removed,
    OnDefaultDeviceChanged: default_changed,
    OnPropertyValueChanged: property_changed,
};
static CLIENT: Obj<IMMNotificationClient_Vtbl> = Obj { vtbl: &CLIENT_VTBL };
static VOLUME_VTBL: IAudioEndpointVolumeCallback_Vtbl = IAudioEndpointVolumeCallback_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: qi_volume,
        AddRef: add_ref,
        Release: release,
    },
    OnNotify: on_notify,
};
static VOLUME: Obj<IAudioEndpointVolumeCallback_Vtbl> = Obj { vtbl: &VOLUME_VTBL };

fn client() -> IMMNotificationClient {
    // SAFETY: a static object with a valid vtable; its `Release` does nothing.
    unsafe { IMMNotificationClient::from_raw(&CLIENT as *const _ as *mut c_void) }
}
fn volume_callback() -> IAudioEndpointVolumeCallback {
    // SAFETY: as `client`.
    unsafe { IAudioEndpointVolumeCallback::from_raw(&VOLUME as *const _ as *mut c_void) }
}

/// The registrations of the `Volume` topic, held by the system events thread.
pub struct Watch {
    e: IMMDeviceEnumerator,
    v: Option<IAudioEndpointVolume>,
}

impl Watch {
    /// `IMMNotificationClient` and `RegisterControlChangeNotify` on the default render device for *multimedia*.
    pub fn start(h: HWND) -> Option<Watch> {
        H.store(h.0 as isize, Ordering::Release);
        let e = enumerator()?;
        unsafe { e.RegisterEndpointNotificationCallback(&client()) }.ok()?;
        let mut w = Watch { e, v: None };
        w.follow_default();
        Some(w)
    }

    /// After `OnDefaultDeviceChanged`: the volume notice moves to the new device; none without a device.
    pub fn follow_default(&mut self) {
        if let Some(v) = self.v.take() {
            let _ = unsafe { v.UnregisterControlChangeNotify(&volume_callback()) };
        }
        self.v = unsafe {
            self.e
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()
                .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok())
                .filter(|v| v.RegisterControlChangeNotify(&volume_callback()).is_ok())
        };
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            if let Some(v) = self.v.take() {
                let _ = v.UnregisterControlChangeNotify(&volume_callback());
            }
            let _ = self.e.UnregisterEndpointNotificationCallback(&client());
        }
    }
}

#[cfg(test)]
pub fn notify_as_outside(level: f32, muted: bool) {
    let mut d = AUDIO_VOLUME_NOTIFICATION_DATA {
        fMasterVolume: level,
        bMuted: muted.into(),
        ..Default::default()
    };
    let _ = unsafe { on_notify(std::ptr::null_mut(), &mut d) };
    d.guidEventContext = CONTEXT;
    let _ = unsafe { on_notify(std::ptr::null_mut(), &mut d) };
}

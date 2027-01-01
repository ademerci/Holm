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

// --- ChooseOutput (WIN-017): the undocumented policy configuration interface, declared here ---

const POLICY_CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const POLICY_IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

/// `SetDefaultEndpoint(PCWSTR id, ERole role)`: the eleventh method after the three of `IUnknown`.
type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;

struct Policy(*mut c_void);
impl Drop for Policy {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `query` with one reference, given back here.
        drop(unsafe { IUnknown::from_raw(self.0) });
    }
}

fn policy() -> Option<Policy> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let u: IUnknown = CoCreateInstance(&POLICY_CLASS, None, CLSCTX_ALL).ok()?;
        let mut p = std::ptr::null_mut();
        u.query(&POLICY_IID, &mut p).ok().ok()?;
        (!p.is_null()).then_some(Policy(p))
    }
}

impl Policy {
    fn set(&self, id: &str, role: ERole) -> bool {
        let w: Vec<u16> = id.encode_utf16().chain([0]).collect();
        unsafe {
            let table = *(self.0 as *const *const usize);
            let f: SetDefault = std::mem::transmute(*table.add(3 + 10));
            f(self.0, PCWSTR(w.as_ptr()), role).is_ok()
        }
    }
}

/// `ChooseOutput`: `None` when the interface cannot be created (capability `Missing`), else whether all three took.
pub fn choose_output(id: &str) -> Option<bool> {
    let p = policy()?;
    let roles = [eConsole, eMultimedia, eCommunications];
    let old = roles.map(|r| default(eRender, r).and_then(|d| self::id(&d)));
    Some(crate::pure::audio::choose(id, old, |i, id| {
        p.set(id, roles[i as usize])
    }))
}

// --- Per-app volume (WIN-019) ---

use crate::pure::apps::{RawSession, SessionState};
use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive,
    AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Vtbl, IAudioSessionManager2, IAudioSessionNotification,
    IAudioSessionNotification_Vtbl, ISimpleAudioVolume,
};

/// Posted to *H* as the kind of `NOTICE`: a session was made or changed; the default render device moved.
pub const APPS: usize = 4;
pub const APPS_DEFAULT: usize = 5;

fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe {
        let n = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, n, buf.as_mut_ptr().cast()).ok()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
        let t: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain([0])
            .collect();
        if !VerQueryValueW(buf.as_ptr().cast(), PCWSTR(t.as_ptr()), &mut p, &mut len).as_bool()
            || len < 4
        {
            return None;
        }
        let lang = *(p as *const u16);
        let cp = *(p as *const u16).add(1);
        let q: Vec<u16> = format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription")
            .encode_utf16()
            .chain([0])
            .collect();
        if !VerQueryValueW(buf.as_ptr().cast(), PCWSTR(q.as_ptr()), &mut p, &mut len).as_bool()
            || len == 0
        {
            return None;
        }
        let s = std::slice::from_raw_parts(p as *const u16, len as usize);
        Some(
            String::from_utf16_lossy(s)
                .trim_end_matches('\0')
                .to_string(),
        )
    }
}

/// The program file's icon at 32 px (*proposal* size), as BGRA.
fn icon(path: &str) -> Option<holm_platform::Picture> {
    use windows::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
    };
    let mut name = [0u16; 260];
    let w: Vec<u16> = path.encode_utf16().collect();
    if w.len() >= name.len() {
        return None;
    }
    name[..w.len()].copy_from_slice(&w);
    let mut h = [HICON::default()];
    unsafe {
        if PrivateExtractIconsW(&name, 0, 32, 32, Some(&mut h), None, 0) == 0 || h[0].is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let got = GetIconInfo(h[0], &mut info).is_ok();
        let _ = DestroyIcon(h[0]);
        if !got {
            return None;
        }
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 32,
                biHeight: -32,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; 32 * 32 * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            info.hbmColor,
            0,
            32,
            Some(bgra.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        (lines == 32).then_some(holm_platform::Picture {
            width: 32,
            height: 32,
            bgra,
        })
    }
}

/// Every session of `m` with its raw facts.
fn list(m: &IAudioSessionManager2) -> Vec<(IAudioSessionControl, RawSession)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(e) = m.GetSessionEnumerator() else {
            return out;
        };
        for i in 0..e.GetCount().unwrap_or(0) {
            let Ok(c) = e.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(v) = c.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let pid = c2.GetProcessId().unwrap_or(0);
            let path = super::procs::info(pid).map(|i| i.program.to_string_lossy().into_owned());
            let display_name = c.GetDisplayName().ok().map_or(String::new(), |p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            });
            let state = match c.GetState() {
                Ok(s) if s == AudioSessionStateActive => SessionState::Active,
                Ok(s) if s == AudioSessionStateExpired => SessionState::Expired,
                _ => SessionState::Inactive,
            };
            let raw = RawSession {
                app: path.clone().unwrap_or_else(|| format!("pid:{pid}")),
                pid,
                display_name,
                file_description: path.as_deref().and_then(file_description),
                level: v.GetMasterVolume().unwrap_or(0.0),
                muted: v.GetMute().is_ok_and(|b| b.as_bool()),
                state,
                system_sounds: c2.IsSystemSoundsSession() == S_OK,
            };
            out.push((c, raw));
        }
    }
    out
}

fn manager() -> Option<IAudioSessionManager2> {
    unsafe {
        default(eRender, eMultimedia)?
            .Activate(CLSCTX_ALL, None)
            .ok()
    }
}

/// The rows of `AppVolumes` with their icons; `None` when the sound service cannot be reached.
fn rows_of(raw: &[RawSession]) -> Vec<holm_platform::AppRow> {
    let mut rows = crate::pure::apps::rows(raw, std::process::id());
    for r in &mut rows {
        if !r.app.starts_with("pid:") {
            r.icon = icon(&r.app);
        }
    }
    rows
}

/// `AppVolumes` read at once (after `SetAppVolume`): no device is an empty list, no sound service `None`.
pub fn app_rows() -> Option<Vec<holm_platform::AppRow>> {
    enumerator()?;
    let raw: Vec<_> = manager()
        .map(|m| list(&m))
        .unwrap_or_default()
        .into_iter()
        .map(|x| x.1)
        .collect();
    Some(rows_of(&raw))
}

/// `SetAppVolume` / `SetAppMute`: every session of the row, with Holm's event context.
pub fn set_app(app: &str, f: impl Fn(&ISimpleAudioVolume) -> bool) -> bool {
    let Some(m) = manager() else { return false };
    let mut all = true;
    for (c, raw) in list(&m) {
        if raw.app == app {
            all &= c.cast::<ISimpleAudioVolume>().is_ok_and(|v| f(&v));
        }
    }
    all
}

pub fn set_app_volume(app: &str, level: f32) -> bool {
    set_app(app, |v| unsafe {
        v.SetMasterVolume(level, &CONTEXT).is_ok()
    })
}
pub fn set_app_mute(app: &str, on: bool) -> bool {
    set_app(app, |v| unsafe { v.SetMute(on, &CONTEXT).is_ok() })
}

unsafe extern "system" fn qi_created(
    t: *mut c_void,
    i: *const GUID,
    o: *mut *mut c_void,
) -> HRESULT {
    unsafe { qi(t, i, o, IAudioSessionNotification::IID) }
}
unsafe extern "system" fn created(_: *mut c_void, _: *mut c_void) -> HRESULT {
    post(APPS, 0);
    S_OK
}
unsafe extern "system" fn qi_events(
    t: *mut c_void,
    i: *const GUID,
    o: *mut *mut c_void,
) -> HRESULT {
    unsafe { qi(t, i, o, IAudioSessionEvents::IID) }
}
unsafe extern "system" fn e_text(_: *mut c_void, _: PCWSTR, _: *const GUID) -> HRESULT {
    post(APPS, 0);
    S_OK
}
unsafe extern "system" fn e_volume(
    _: *mut c_void,
    _: f32,
    _: windows::core::BOOL,
    _: *const GUID,
) -> HRESULT {
    post(APPS, 0);
    S_OK
}
unsafe extern "system" fn e_channel(
    _: *mut c_void,
    _: u32,
    _: *const f32,
    _: u32,
    _: *const GUID,
) -> HRESULT {
    S_OK
}
unsafe extern "system" fn e_group(_: *mut c_void, _: *const GUID, _: *const GUID) -> HRESULT {
    S_OK
}
unsafe extern "system" fn e_state(_: *mut c_void, _: AudioSessionState) -> HRESULT {
    post(APPS, 0);
    S_OK
}
unsafe extern "system" fn e_gone(_: *mut c_void, _: AudioSessionDisconnectReason) -> HRESULT {
    post(APPS, 0);
    S_OK
}
unsafe extern "system" fn apps_default_changed(
    _: *mut c_void,
    flow: EDataFlow,
    role: ERole,
    _: PCWSTR,
) -> HRESULT {
    if flow == eRender && role == eMultimedia {
        post(APPS_DEFAULT, 0);
    }
    S_OK
}
unsafe extern "system" fn ignore_state(_: *mut c_void, _: PCWSTR, _: DEVICE_STATE) -> HRESULT {
    S_OK
}
unsafe extern "system" fn ignore_device(_: *mut c_void, _: PCWSTR) -> HRESULT {
    S_OK
}

static CREATED_VTBL: IAudioSessionNotification_Vtbl = IAudioSessionNotification_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: qi_created,
        AddRef: add_ref,
        Release: release,
    },
    OnSessionCreated: created,
};
static CREATED: Obj<IAudioSessionNotification_Vtbl> = Obj {
    vtbl: &CREATED_VTBL,
};
static EVENTS_VTBL: IAudioSessionEvents_Vtbl = IAudioSessionEvents_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: qi_events,
        AddRef: add_ref,
        Release: release,
    },
    OnDisplayNameChanged: e_text,
    OnIconPathChanged: e_text,
    OnSimpleVolumeChanged: e_volume,
    OnChannelVolumeChanged: e_channel,
    OnGroupingParamChanged: e_group,
    OnStateChanged: e_state,
    OnSessionDisconnected: e_gone,
};
static EVENTS: Obj<IAudioSessionEvents_Vtbl> = Obj { vtbl: &EVENTS_VTBL };
static APPS_CLIENT_VTBL: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: qi_client,
        AddRef: add_ref,
        Release: release,
    },
    OnDeviceStateChanged: ignore_state,
    OnDeviceAdded: ignore_device,
    OnDeviceRemoved: ignore_device,
    OnDefaultDeviceChanged: apps_default_changed,
    OnPropertyValueChanged: property_changed,
};
static APPS_CLIENT: Obj<IMMNotificationClient_Vtbl> = Obj {
    vtbl: &APPS_CLIENT_VTBL,
};

fn created_callback() -> IAudioSessionNotification {
    // SAFETY: as `client`.
    unsafe { IAudioSessionNotification::from_raw(&CREATED as *const _ as *mut c_void) }
}
fn events_callback() -> IAudioSessionEvents {
    // SAFETY: as `client`.
    unsafe { IAudioSessionEvents::from_raw(&EVENTS as *const _ as *mut c_void) }
}
fn apps_client() -> IMMNotificationClient {
    // SAFETY: as `client`.
    unsafe { IMMNotificationClient::from_raw(&APPS_CLIENT as *const _ as *mut c_void) }
}

/// The registrations of the `AppVolume` topic, held by the system events thread.
pub struct Sessions {
    e: IMMDeviceEnumerator,
    m: Option<IAudioSessionManager2>,
    controls: Vec<IAudioSessionControl>,
}

impl Sessions {
    /// Default-device notice, then the session notice on the default render device for *multimedia*.
    pub fn start(h: HWND) -> Option<Sessions> {
        H.store(h.0 as isize, Ordering::Release);
        let e = enumerator()?;
        unsafe { e.RegisterEndpointNotificationCallback(&apps_client()) }.ok()?;
        let mut s = Sessions {
            e,
            m: None,
            controls: Vec::new(),
        };
        s.follow_default();
        Some(s)
    }

    fn detach(&mut self) {
        for c in self.controls.drain(..) {
            let _ = unsafe { c.UnregisterAudioSessionNotification(&events_callback()) };
        }
        if let Some(m) = self.m.take() {
            let _ = unsafe { m.UnregisterSessionNotification(&created_callback()) };
        }
    }

    /// A default device change re-registers on the new device (MED-016).
    pub fn follow_default(&mut self) {
        self.detach();
        self.m = unsafe {
            self.e
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()
                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok())
                .filter(|m| m.RegisterSessionNotification(&created_callback()).is_ok())
        };
    }

    /// One listing (Windows reports new sessions only after one), each session's notice registered anew.
    pub fn read(&mut self) -> Vec<holm_platform::AppRow> {
        for c in self.controls.drain(..) {
            let _ = unsafe { c.UnregisterAudioSessionNotification(&events_callback()) };
        }
        let Some(m) = &self.m else { return Vec::new() };
        let mut raw = Vec::new();
        for (c, r) in list(m) {
            if unsafe { c.RegisterAudioSessionNotification(&events_callback()) }.is_ok() {
                self.controls.push(c);
            }
            raw.push(r);
        }
        rows_of(&raw)
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        self.detach();
        let _ = unsafe {
            self.e
                .UnregisterEndpointNotificationCallback(&apps_client())
        };
    }
}

#[cfg(test)]
pub fn session_notice() {
    let _ = unsafe { created(std::ptr::null_mut(), std::ptr::null_mut()) };
}

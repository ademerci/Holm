//! Per-application audio session enumeration and volume control (`AppVolumes.cs`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr;
use std::sync::{Arc, Mutex};

use windows_core::imp::{
    IAgileObject, IMarshal, RefCount, define_interface, interface_hierarchy, marshaler,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::System::Com::{CLSCTX_ALL, CoCreateGuid};

use crate::logic::audio::{AppVolume, AppVolumeList, AudioSessionInfo, app_display_name};
use crate::win32::async_bridge::ComGuard;
use crate::win32::native::{file_description, guid_to_core, process_path, to_wide};
use crate::win32::volume_service::{
    E_FLOW_RENDER, E_ROLE_MULTIMEDIA, create_device_enumerator, wide_from_cotaskmem,
};

// ============================================================================
// COM Interface Definitions
// ============================================================================

define_interface!(
    IAudioSessionManager2,
    IAudioSessionManager2_Vtbl,
    0x77aa99a0_1bd6_484f_8bc7_2c654c9a9b6f
);
interface_hierarchy!(IAudioSessionManager2, IUnknown);
#[repr(C)]
pub struct IAudioSessionManager2_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetAudioSessionControl:
        unsafe extern "system" fn(*mut c_void, *const GUID, u32, *mut *mut c_void) -> HRESULT,
    pub GetSimpleAudioVolume:
        unsafe extern "system" fn(*mut c_void, *const GUID, u32, *mut *mut c_void) -> HRESULT,
    pub GetSessionEnumerator: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub RegisterSessionNotification: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub UnregisterSessionNotification:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

impl IAudioSessionManager2 {
    fn get_session_enumerator(&self) -> Result<IAudioSessionEnumerator, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetSessionEnumerator)(Interface::as_raw(self), &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IAudioSessionEnumerator::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    fn register_session_notification(&self, cb: &IAudioSessionNotification) -> HRESULT {
        unsafe {
            (Interface::vtable(self).RegisterSessionNotification)(
                Interface::as_raw(self),
                Interface::as_raw(cb),
            )
        }
    }

    fn unregister_session_notification(&self, cb: &IAudioSessionNotification) -> HRESULT {
        unsafe {
            (Interface::vtable(self).UnregisterSessionNotification)(
                Interface::as_raw(self),
                Interface::as_raw(cb),
            )
        }
    }
}

define_interface!(
    IAudioSessionEnumerator,
    IAudioSessionEnumerator_Vtbl,
    0xe2f5bb11_0570_40ca_acdd_3aa01277dee8
);
interface_hierarchy!(IAudioSessionEnumerator, IUnknown);
#[repr(C)]
pub struct IAudioSessionEnumerator_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetCount: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetSession: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT,
}

impl IAudioSessionEnumerator {
    fn get_count(&self) -> Result<i32, HRESULT> {
        let mut count = 0i32;
        let hr = unsafe { (Interface::vtable(self).GetCount)(Interface::as_raw(self), &mut count) };
        if hr.is_ok() { Ok(count) } else { Err(hr) }
    }

    fn get_session(&self, index: i32) -> Result<IUnknown, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetSession)(Interface::as_raw(self), index, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IUnknown::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IAudioSessionControl2,
    IAudioSessionControl2_Vtbl,
    0xbfb7ff88_7239_4fc9_8fa2_07c950be9c6d
);
interface_hierarchy!(IAudioSessionControl2, IUnknown);
#[repr(C)]
pub struct IAudioSessionControl2_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetState: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetDisplayName: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub SetDisplayName: unsafe extern "system" fn(*mut c_void, *const u16, *const GUID) -> HRESULT,
    pub GetIconPath: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub SetIconPath: unsafe extern "system" fn(*mut c_void, *const u16, *const GUID) -> HRESULT,
    pub GetGroupingParam: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    pub SetGroupingParam:
        unsafe extern "system" fn(*mut c_void, *const GUID, *const GUID) -> HRESULT,
    pub RegisterAudioSessionNotification:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub UnregisterAudioSessionNotification:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetSessionIdentifier: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub GetSessionInstanceIdentifier:
        unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub GetProcessId: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub IsSystemSoundsSession: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub SetDuckingPreference: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

impl IAudioSessionControl2 {
    fn get_state(&self) -> Result<i32, HRESULT> {
        let mut state = 0i32;
        let hr = unsafe { (Interface::vtable(self).GetState)(Interface::as_raw(self), &mut state) };
        if hr.is_ok() { Ok(state) } else { Err(hr) }
    }

    fn get_display_name(&self) -> Option<String> {
        let mut raw = ptr::null_mut();
        let hr =
            unsafe { (Interface::vtable(self).GetDisplayName)(Interface::as_raw(self), &mut raw) };
        let s = unsafe { wide_from_cotaskmem(raw) };
        if hr.is_ok() { s } else { None }
    }

    fn get_process_id(&self) -> Result<u32, HRESULT> {
        let mut pid = 0u32;
        let hr =
            unsafe { (Interface::vtable(self).GetProcessId)(Interface::as_raw(self), &mut pid) };
        if hr.is_ok() { Ok(pid) } else { Err(hr) }
    }

    fn is_system_sounds_session(&self) -> bool {
        unsafe { (Interface::vtable(self).IsSystemSoundsSession)(Interface::as_raw(self)).0 == 0 }
    }

    fn register_audio_session_notification(&self, events: &IAudioSessionEvents) -> HRESULT {
        unsafe {
            (Interface::vtable(self).RegisterAudioSessionNotification)(
                Interface::as_raw(self),
                Interface::as_raw(events),
            )
        }
    }

    fn unregister_audio_session_notification(&self, events: &IAudioSessionEvents) -> HRESULT {
        unsafe {
            (Interface::vtable(self).UnregisterAudioSessionNotification)(
                Interface::as_raw(self),
                Interface::as_raw(events),
            )
        }
    }
}

define_interface!(
    ISimpleAudioVolume,
    ISimpleAudioVolume_Vtbl,
    0x87ce5498_68d6_44e5_9215_6da47ef883d8
);
interface_hierarchy!(ISimpleAudioVolume, IUnknown);
#[repr(C)]
pub struct ISimpleAudioVolume_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub SetMasterVolume: unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT,
    pub GetMasterVolume: unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT,
    pub SetMute: unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> HRESULT,
    pub GetMute: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

impl ISimpleAudioVolume {
    fn set_master_volume(&self, level: f32, context: &GUID) -> HRESULT {
        unsafe {
            (Interface::vtable(self).SetMasterVolume)(Interface::as_raw(self), level, context)
        }
    }

    fn get_master_volume(&self) -> Result<f32, HRESULT> {
        let mut level = 0.0f32;
        let hr = unsafe {
            (Interface::vtable(self).GetMasterVolume)(Interface::as_raw(self), &mut level)
        };
        if hr.is_ok() { Ok(level) } else { Err(hr) }
    }

    fn set_mute(&self, mute: bool, context: &GUID) -> HRESULT {
        unsafe {
            (Interface::vtable(self).SetMute)(Interface::as_raw(self), i32::from(mute), context)
        }
    }

    fn get_mute(&self) -> Result<bool, HRESULT> {
        let mut muted = 0i32;
        let hr = unsafe { (Interface::vtable(self).GetMute)(Interface::as_raw(self), &mut muted) };
        if hr.is_ok() { Ok(muted != 0) } else { Err(hr) }
    }
}

define_interface!(
    IAudioSessionNotification,
    IAudioSessionNotification_Vtbl,
    0x641dd20b_4d41_49cc_aba3_174b9477bb08
);
interface_hierarchy!(IAudioSessionNotification, IUnknown);
#[repr(C)]
pub struct IAudioSessionNotification_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub OnSessionCreated: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

define_interface!(
    IAudioSessionEvents,
    IAudioSessionEvents_Vtbl,
    0x24918acc_64b3_37c1_8ca9_74a66e9957a8
);
interface_hierarchy!(IAudioSessionEvents, IUnknown);
#[repr(C)]
pub struct IAudioSessionEvents_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub OnDisplayNameChanged:
        unsafe extern "system" fn(*mut c_void, *const u16, *const GUID) -> HRESULT,
    pub OnIconPathChanged:
        unsafe extern "system" fn(*mut c_void, *const u16, *const GUID) -> HRESULT,
    pub OnSimpleVolumeChanged:
        unsafe extern "system" fn(*mut c_void, f32, i32, *const GUID) -> HRESULT,
    pub OnChannelVolumeChanged:
        unsafe extern "system" fn(*mut c_void, u32, *const f32, u32, *const GUID) -> HRESULT,
    pub OnGroupingParamChanged:
        unsafe extern "system" fn(*mut c_void, *const GUID, *const GUID) -> HRESULT,
    pub OnStateChanged: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
    pub OnSessionDisconnected: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}

// ============================================================================
// COM Callbacks
// ============================================================================

#[repr(C)]
struct SessionNotificationBox {
    vtable: *const IAudioSessionNotification_Vtbl,
    count: RefCount,
    on_changed: Arc<dyn Fn() + Send + Sync>,
}

impl SessionNotificationBox {
    const VTABLE: IAudioSessionNotification_Vtbl = IAudioSessionNotification_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        OnSessionCreated: Self::on_session_created,
    };

    fn create(on_changed: Arc<dyn Fn() + Send + Sync>) -> IAudioSessionNotification {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            on_changed,
        });
        unsafe { IAudioSessionNotification::from_raw(Box::into_raw(boxed).cast()) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return HRESULT(-2147467261);
        }
        unsafe {
            let me = &*(this as *const Self);
            if *iid == IAudioSessionNotification::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                me.count.add_ref();
                *interface = this;
                HRESULT(0)
            } else if *iid == IMarshal::IID {
                me.count.add_ref();
                marshaler(IUnknown::from_raw(this), interface)
            } else {
                *interface = ptr::null_mut();
                HRESULT(-2147467262)
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        unsafe {
            let me = this as *mut Self;
            let remaining = (*me).count.release();
            if remaining == 0 {
                drop(Box::from_raw(me));
            }
            remaining
        }
    }

    unsafe extern "system" fn on_session_created(
        this: *mut c_void,
        _new_session: *mut c_void,
    ) -> HRESULT {
        unsafe {
            let me = &*(this as *const Self);
            (me.on_changed)();
        }
        HRESULT(0)
    }
}

#[repr(C)]
struct SessionEventsBox {
    vtable: *const IAudioSessionEvents_Vtbl,
    count: RefCount,
    own_context: GUID,
    on_changed: Arc<dyn Fn() + Send + Sync>,
}

impl SessionEventsBox {
    const VTABLE: IAudioSessionEvents_Vtbl = IAudioSessionEvents_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        OnDisplayNameChanged: Self::on_display_name_changed,
        OnIconPathChanged: Self::on_icon_path_changed,
        OnSimpleVolumeChanged: Self::on_simple_volume_changed,
        OnChannelVolumeChanged: Self::on_channel_volume_changed,
        OnGroupingParamChanged: Self::on_grouping_param_changed,
        OnStateChanged: Self::on_state_changed,
        OnSessionDisconnected: Self::on_session_disconnected,
    };

    fn create(own_context: GUID, on_changed: Arc<dyn Fn() + Send + Sync>) -> IAudioSessionEvents {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            own_context,
            on_changed,
        });
        unsafe { IAudioSessionEvents::from_raw(Box::into_raw(boxed).cast()) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return HRESULT(-2147467261);
        }
        unsafe {
            let me = &*(this as *const Self);
            if *iid == IAudioSessionEvents::IID
                || *iid == IUnknown::IID
                || *iid == IAgileObject::IID
            {
                me.count.add_ref();
                *interface = this;
                HRESULT(0)
            } else if *iid == IMarshal::IID {
                me.count.add_ref();
                marshaler(IUnknown::from_raw(this), interface)
            } else {
                *interface = ptr::null_mut();
                HRESULT(-2147467262)
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        unsafe { (*(this as *mut Self)).count.add_ref() }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        unsafe {
            let me = this as *mut Self;
            let remaining = (*me).count.release();
            if remaining == 0 {
                drop(Box::from_raw(me));
            }
            remaining
        }
    }

    unsafe extern "system" fn on_display_name_changed(
        _this: *mut c_void,
        _name: *const u16,
        _context: *const GUID,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_icon_path_changed(
        _this: *mut c_void,
        _path: *const u16,
        _context: *const GUID,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_simple_volume_changed(
        this: *mut c_void,
        _level: f32,
        _muted: i32,
        context: *const GUID,
    ) -> HRESULT {
        unsafe {
            let me = &*(this as *const Self);
            let same = !context.is_null() && *context == me.own_context;
            if !same {
                (me.on_changed)();
            }
        }
        HRESULT(0)
    }

    unsafe extern "system" fn on_channel_volume_changed(
        _this: *mut c_void,
        _count: u32,
        _levels: *const f32,
        _changed: u32,
        _context: *const GUID,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_grouping_param_changed(
        _this: *mut c_void,
        _grouping: *const GUID,
        _context: *const GUID,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_state_changed(this: *mut c_void, _state: i32) -> HRESULT {
        unsafe {
            let me = &*(this as *const Self);
            (me.on_changed)();
        }
        HRESULT(0)
    }

    unsafe extern "system" fn on_session_disconnected(this: *mut c_void, _reason: i32) -> HRESULT {
        unsafe {
            let me = &*(this as *const Self);
            (me.on_changed)();
        }
        HRESULT(0)
    }
}

// ============================================================================
// AppVolumes
// ============================================================================

struct TrackedSession {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    key: String,
}

struct AppVolumesInner {
    manager: Option<IAudioSessionManager2>,
    sessions: Vec<TrackedSession>,
}

unsafe impl Send for AppVolumesInner {}

pub struct AppVolumes {
    context_guid: GUID,
    session_notif: IAudioSessionNotification,
    session_events: IAudioSessionEvents,
    inner: Mutex<AppVolumesInner>,
}

// SAFETY: built in the MTA (`ComGuard::enter_mta`); CoreAudio session objects and our own
// notification objects are free-threaded, and the mutable state sits behind `inner`'s Mutex.
unsafe impl Send for AppVolumes {}
unsafe impl Sync for AppVolumes {}

impl AppVolumes {
    pub fn new(
        capture_device_id: Option<&str>,
        on_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, HRESULT> {
        let _com = ComGuard::enter_mta();
        let mut sys_guid = unsafe { zeroed() };
        let context_guid = if unsafe { CoCreateGuid(&mut sys_guid) } == 0 {
            guid_to_core(sys_guid)
        } else {
            GUID::from_u128(0x486f6c6d_4170_7056_6f6c_756d65734378)
        };

        let enumerator = create_device_enumerator()?;
        let device = match capture_device_id {
            None => enumerator.get_default_audio_endpoint(E_FLOW_RENDER, E_ROLE_MULTIMEDIA)?,
            Some(id) => {
                let wide = to_wide(id);
                enumerator.get_device(wide.as_ptr())?
            }
        };
        let manager: IAudioSessionManager2 = device.activate(CLSCTX_ALL)?;

        // Windows only delivers OnSessionCreated after the caller enumerates sessions once.
        let initial_enum = manager.get_session_enumerator()?;
        drop(initial_enum);

        let session_notif = SessionNotificationBox::create(Arc::clone(&on_changed));
        let session_events = SessionEventsBox::create(context_guid, on_changed);
        let hr = manager.register_session_notification(&session_notif);
        if !hr.is_ok() {
            return Err(hr);
        }

        Ok(Self {
            context_guid,
            session_notif,
            session_events,
            inner: Mutex::new(AppVolumesInner {
                manager: Some(manager),
                sessions: Vec::new(),
            }),
        })
    }

    pub fn read(&self) -> Vec<AppVolume> {
        let sessions = self.read_sessions();
        AppVolumeList::build(&sessions, std::process::id() as i32)
    }

    pub fn read_sessions(&self) -> Vec<AudioSessionInfo> {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::forget_locked(&mut guard.sessions, &self.session_events);

        let Some(manager) = guard.manager.as_ref() else {
            return Vec::new();
        };
        let Ok(list) = manager.get_session_enumerator() else {
            return Vec::new();
        };
        let Ok(count) = list.get_count() else {
            return Vec::new();
        };

        let mut infos = Vec::new();
        for i in 0..count {
            let Ok(unk) = list.get_session(i) else {
                continue;
            };
            let Ok(control) = unk.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(volume) = unk.cast::<ISimpleAudioVolume>() else {
                continue;
            };

            let state = control.get_state().unwrap_or(AudioSessionInfo::INACTIVE);
            let pid = control.get_process_id().unwrap_or(0);
            let display = control.get_display_name();
            let level = volume.get_master_volume().unwrap_or(1.0);
            let muted = volume.get_mute().unwrap_or(false);
            let is_system = control.is_system_sounds_session();
            let exe_path = if is_system {
                String::new()
            } else {
                process_path(pid)
            };
            let desc = if exe_path.is_empty() {
                None
            } else {
                file_description(&exe_path)
            };
            let name = app_display_name(display.as_deref(), desc.as_deref());

            let info = AudioSessionInfo {
                process_id: pid as i32,
                exe_path,
                name,
                state,
                volume: level,
                muted,
                is_system_sounds: is_system,
            };
            let key = AppVolumeList::key_of(&info);
            let _ = control.register_audio_session_notification(&self.session_events);
            infos.push(info);
            guard.sessions.push(TrackedSession {
                control,
                volume,
                key,
            });
        }

        infos
    }

    pub fn set_volume(&self, key: &str, level: f32) {
        let _com = ComGuard::enter_mta();
        let clamped = level.clamp(0.0, 1.0);
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for s in &guard.sessions {
            if s.key.eq_ignore_ascii_case(key) {
                let _ = s.volume.set_master_volume(clamped, &self.context_guid);
            }
        }
    }

    pub fn set_mute(&self, key: &str, mute: bool) {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for s in &guard.sessions {
            if s.key.eq_ignore_ascii_case(key) {
                let _ = s.volume.set_mute(mute, &self.context_guid);
            }
        }
    }

    fn forget_locked(sessions: &mut Vec<TrackedSession>, events: &IAudioSessionEvents) {
        for s in sessions.drain(..) {
            let _ = s.control.unregister_audio_session_notification(events);
        }
    }
}

impl Drop for AppVolumes {
    fn drop(&mut self) {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::forget_locked(&mut guard.sessions, &self.session_events);
        if let Some(manager) = guard.manager.take() {
            let _ = manager.unregister_session_notification(&self.session_notif);
        }
    }
}

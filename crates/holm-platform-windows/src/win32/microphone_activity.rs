//! Live microphone activity monitoring across all active capture endpoints (`MicrophoneActivity.cs`).

#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use windows_core::imp::{IAgileObject, IMarshal, RefCount, marshaler};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Foundation::PROPERTYKEY;
use windows_sys::Win32::Media::Audio::DEVICE_STATE_ACTIVE;

use crate::logic::sensors::{SensorUse, active_mic_from_sessions};
use crate::win32::app_volumes::AppVolumes;
use crate::win32::async_bridge::ComGuard;
use crate::win32::volume_service::{
    E_FLOW_CAPTURE, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Vtbl,
    create_device_enumerator,
};

#[repr(C)]
struct MicEndpointNotificationBox {
    vtable: *const IMMNotificationClient_Vtbl,
    count: RefCount,
    on_changed: Arc<dyn Fn() + Send + Sync>,
}

impl MicEndpointNotificationBox {
    const VTABLE: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        OnDeviceStateChanged: Self::on_device_state_changed,
        OnDeviceAdded: Self::on_device_added,
        OnDeviceRemoved: Self::on_device_removed,
        OnDefaultDeviceChanged: Self::on_default_device_changed,
        OnPropertyValueChanged: Self::on_property_value_changed,
    };

    fn create(on_changed: Arc<dyn Fn() + Send + Sync>) -> IMMNotificationClient {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            on_changed,
        });
        unsafe { IMMNotificationClient::from_raw(Box::into_raw(boxed).cast()) }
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
            let me = &mut *(this as *mut Self);
            if *iid == IMMNotificationClient::IID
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

    unsafe extern "system" fn on_device_state_changed(
        this: *mut c_void,
        _device_id: *const u16,
        _new_state: u32,
    ) -> HRESULT {
        unsafe { (*(&*(this as *const Self)).on_changed)() };
        HRESULT(0)
    }

    unsafe extern "system" fn on_device_added(
        this: *mut c_void,
        _device_id: *const u16,
    ) -> HRESULT {
        unsafe { (*(&*(this as *const Self)).on_changed)() };
        HRESULT(0)
    }

    unsafe extern "system" fn on_device_removed(
        this: *mut c_void,
        _device_id: *const u16,
    ) -> HRESULT {
        unsafe { (*(&*(this as *const Self)).on_changed)() };
        HRESULT(0)
    }

    unsafe extern "system" fn on_default_device_changed(
        this: *mut c_void,
        _flow: i32,
        _role: i32,
        _default_device_id: *const u16,
    ) -> HRESULT {
        unsafe { (*(&*(this as *const Self)).on_changed)() };
        HRESULT(0)
    }

    unsafe extern "system" fn on_property_value_changed(
        _this: *mut c_void,
        _device_id: *const u16,
        _key: PROPERTYKEY,
    ) -> HRESULT {
        HRESULT(0)
    }
}

struct MicActivityInner {
    disposed: bool,
    enumerator: Option<IMMDeviceEnumerator>,
    listener: IMMNotificationClient,
    devices: HashMap<String, AppVolumes>,
}

unsafe impl Send for MicActivityInner {}

pub struct MicrophoneActivity {
    on_changed: Arc<dyn Fn() + Send + Sync>,
    inner: Mutex<MicActivityInner>,
}

impl MicrophoneActivity {
    pub fn new(on_changed: Arc<dyn Fn() + Send + Sync>) -> Result<Self, HRESULT> {
        let _com = ComGuard::enter_mta();
        let enumerator = create_device_enumerator()?;
        let listener = MicEndpointNotificationBox::create(Arc::clone(&on_changed));
        let hr = enumerator.register_endpoint_notification_callback(&listener);
        if !hr.is_ok() {
            return Err(hr);
        }

        Ok(Self {
            on_changed,
            inner: Mutex::new(MicActivityInner {
                disposed: false,
                enumerator: Some(enumerator),
                listener,
                devices: HashMap::new(),
            }),
        })
    }

    pub fn read(&self) -> Result<Vec<SensorUse>, HRESULT> {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.disposed {
            return Ok(Vec::new());
        }
        let Some(enumerator) = guard.enumerator.as_ref() else {
            return Ok(Vec::new());
        };
        let endpoints = enumerator.enum_audio_endpoints(E_FLOW_CAPTURE, DEVICE_STATE_ACTIVE)?;
        let count = endpoints.get_count()?;

        let mut present = HashSet::new();
        for i in 0..count {
            let Ok(device) = endpoints.item(i) else {
                continue;
            };
            let Some(id) = device.get_id() else {
                continue;
            };
            let key = id.to_ascii_lowercase();
            present.insert(key.clone());
            if guard.devices.contains_key(&key) {
                continue;
            }
            if let Ok(sessions) = AppVolumes::new(Some(&id), Arc::clone(&self.on_changed)) {
                guard.devices.insert(key, sessions);
            }
        }

        guard.devices.retain(|k, _| present.contains(k));

        let mut all_sessions = Vec::new();
        for dev in guard.devices.values() {
            all_sessions.extend(dev.read_sessions());
        }
        Ok(active_mic_from_sessions(&all_sessions, Timestamp::now()))
    }
}

impl Drop for MicrophoneActivity {
    fn drop(&mut self) {
        let _com = ComGuard::enter_mta();
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.disposed {
            return;
        }
        guard.disposed = true;
        guard.devices.clear();
        if let Some(enumerator) = guard.enumerator.take() {
            let _ = enumerator.unregister_endpoint_notification_callback(&guard.listener);
        }
    }
}

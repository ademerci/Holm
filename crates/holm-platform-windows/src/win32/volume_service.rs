//! Core Audio master volume, endpoint enumeration, and default-device switching (`VolumeService.cs`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr;
use std::sync::{Arc, Mutex};

use holm_platform::AudioOutput;
use windows_core::imp::{
    IAgileObject, IMarshal, RefCount, define_interface, interface_hierarchy, marshaler,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Foundation::PROPERTYKEY;
use windows_sys::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, PKEY_AudioEndpoint_FormFactor};
use windows_sys::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows_sys::Win32::System::Com::{
    CLSCTX_ALL, CoCreateGuid, CoCreateInstance, CoTaskMemFree, STGM_READ,
};

use crate::logic::audio::{VT_LPWSTR, VT_UI4, decode_volume_notification, output_device_glyph};
use crate::win32::async_bridge::ComGuard;
use crate::win32::native::{guid_from_core, guid_to_core, to_wide};

pub const E_FLOW_RENDER: i32 = 0;
pub const E_FLOW_CAPTURE: i32 = 1;
pub const E_FLOW_ALL: i32 = 2;

pub const E_ROLE_CONSOLE: i32 = 0;
pub const E_ROLE_MULTIMEDIA: i32 = 1;
pub const E_ROLE_COMMUNICATIONS: i32 = 2;

pub const CLSID_MM_DEVICE_ENUMERATOR: GUID =
    GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows_sys::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

pub const PKEY_DEVICE_CONTAINER_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows_sys::core::GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};

// ============================================================================
// COM Interface Definitions
// ============================================================================

define_interface!(
    IMMDeviceEnumerator,
    IMMDeviceEnumerator_Vtbl,
    0xa95664d2_9614_4f35_a746_de8db63617e6
);
interface_hierarchy!(IMMDeviceEnumerator, IUnknown);
#[repr(C)]
pub struct IMMDeviceEnumerator_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub EnumAudioEndpoints:
        unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> HRESULT,
    pub GetDefaultAudioEndpoint:
        unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> HRESULT,
    pub GetDevice: unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
    pub RegisterEndpointNotificationCallback:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub UnregisterEndpointNotificationCallback:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

impl IMMDeviceEnumerator {
    pub fn enum_audio_endpoints(
        &self,
        data_flow: i32,
        state_mask: u32,
    ) -> Result<IMMDeviceCollection, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).EnumAudioEndpoints)(
                Interface::as_raw(self),
                data_flow,
                state_mask,
                &mut raw,
            )
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMMDeviceCollection::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    pub fn get_default_audio_endpoint(
        &self,
        data_flow: i32,
        role: i32,
    ) -> Result<IMMDevice, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetDefaultAudioEndpoint)(
                Interface::as_raw(self),
                data_flow,
                role,
                &mut raw,
            )
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMMDevice::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    pub fn get_device(&self, id: *const u16) -> Result<IMMDevice, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr =
            unsafe { (Interface::vtable(self).GetDevice)(Interface::as_raw(self), id, &mut raw) };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMMDevice::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    pub fn register_endpoint_notification_callback(
        &self,
        client: &IMMNotificationClient,
    ) -> HRESULT {
        unsafe {
            (Interface::vtable(self).RegisterEndpointNotificationCallback)(
                Interface::as_raw(self),
                Interface::as_raw(client),
            )
        }
    }

    pub fn unregister_endpoint_notification_callback(
        &self,
        client: &IMMNotificationClient,
    ) -> HRESULT {
        unsafe {
            (Interface::vtable(self).UnregisterEndpointNotificationCallback)(
                Interface::as_raw(self),
                Interface::as_raw(client),
            )
        }
    }
}

define_interface!(
    IMMDevice,
    IMMDevice_Vtbl,
    0xd666063f_1587_4e43_81f1_b948e807363f
);
interface_hierarchy!(IMMDevice, IUnknown);
#[repr(C)]
pub struct IMMDevice_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub Activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    pub OpenPropertyStore: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    pub GetId: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub GetState: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

impl IMMDevice {
    pub fn activate<T: Interface>(&self, cls_ctx: u32) -> Result<T, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).Activate)(
                Interface::as_raw(self),
                &T::IID,
                cls_ctx,
                ptr::null_mut(),
                &mut raw,
            )
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { T::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    pub fn open_property_store(&self, access: u32) -> Result<IPropertyStore, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).OpenPropertyStore)(Interface::as_raw(self), access, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IPropertyStore::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    pub fn get_id(&self) -> Option<String> {
        let mut raw: *mut u16 = ptr::null_mut();
        let hr = unsafe { (Interface::vtable(self).GetId)(Interface::as_raw(self), &mut raw) };
        let s = unsafe { wide_from_cotaskmem(raw) };
        if hr.is_ok() { s } else { None }
    }
}

define_interface!(
    IMMDeviceCollection,
    IMMDeviceCollection_Vtbl,
    0x0bd7a1be_7a1a_44db_8397_cc5392387b5e
);
interface_hierarchy!(IMMDeviceCollection, IUnknown);
#[repr(C)]
pub struct IMMDeviceCollection_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub Item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

impl IMMDeviceCollection {
    pub fn get_count(&self) -> Result<u32, HRESULT> {
        let mut count = 0u32;
        let hr = unsafe { (Interface::vtable(self).GetCount)(Interface::as_raw(self), &mut count) };
        if hr.is_ok() { Ok(count) } else { Err(hr) }
    }

    pub fn item(&self, index: u32) -> Result<IMMDevice, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr =
            unsafe { (Interface::vtable(self).Item)(Interface::as_raw(self), index, &mut raw) };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IMMDevice::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IPropertyStore,
    IPropertyStore_Vtbl,
    0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99
);
interface_hierarchy!(IPropertyStore, IUnknown);
#[repr(C)]
pub struct IPropertyStore_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetAt: unsafe extern "system" fn(*mut c_void, u32, *mut PROPERTYKEY) -> HRESULT,
    pub GetValue:
        unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut PROPVARIANT) -> HRESULT,
}

impl IPropertyStore {
    pub fn get_value(&self, key: &PROPERTYKEY) -> Result<PropVariantGuard, HRESULT> {
        let mut val: PROPVARIANT = unsafe { zeroed() };
        let hr =
            unsafe { (Interface::vtable(self).GetValue)(Interface::as_raw(self), key, &mut val) };
        if hr.is_ok() {
            Ok(PropVariantGuard(val))
        } else {
            unsafe { PropVariantClear(&mut val) };
            Err(hr)
        }
    }
}

define_interface!(
    IMMNotificationClient,
    IMMNotificationClient_Vtbl,
    0x7991eec9_7e89_4d85_8390_6c703cec60c0
);
interface_hierarchy!(IMMNotificationClient, IUnknown);
#[repr(C)]
pub struct IMMNotificationClient_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub OnDeviceStateChanged: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    pub OnDeviceAdded: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    pub OnDeviceRemoved: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    pub OnDefaultDeviceChanged:
        unsafe extern "system" fn(*mut c_void, i32, i32, *const u16) -> HRESULT,
    pub OnPropertyValueChanged:
        unsafe extern "system" fn(*mut c_void, *const u16, PROPERTYKEY) -> HRESULT,
}

define_interface!(
    IAudioEndpointVolumeCallback,
    IAudioEndpointVolumeCallback_Vtbl,
    0x657804fa_d6ad_4496_8a60_352752af4f89
);
interface_hierarchy!(IAudioEndpointVolumeCallback, IUnknown);
#[repr(C)]
pub struct IAudioEndpointVolumeCallback_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub OnNotify: unsafe extern "system" fn(*mut c_void, *const u8) -> HRESULT,
}

define_interface!(
    IAudioEndpointVolume,
    IAudioEndpointVolume_Vtbl,
    0x5cdf2c82_841e_4546_9722_0cf74078229a
);
interface_hierarchy!(IAudioEndpointVolume, IUnknown);
#[repr(C)]
pub struct IAudioEndpointVolume_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub RegisterControlChangeNotify: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub UnregisterControlChangeNotify:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub GetChannelCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub SetMasterVolumeLevel: unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT,
    pub SetMasterVolumeLevelScalar:
        unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT,
    pub GetMasterVolumeLevel: unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT,
    pub GetMasterVolumeLevelScalar: unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT,
    pub SetChannelVolumeLevel:
        unsafe extern "system" fn(*mut c_void, u32, f32, *const GUID) -> HRESULT,
    pub SetChannelVolumeLevelScalar:
        unsafe extern "system" fn(*mut c_void, u32, f32, *const GUID) -> HRESULT,
    pub GetChannelVolumeLevel: unsafe extern "system" fn(*mut c_void, u32, *mut f32) -> HRESULT,
    pub GetChannelVolumeLevelScalar:
        unsafe extern "system" fn(*mut c_void, u32, *mut f32) -> HRESULT,
    pub SetMute: unsafe extern "system" fn(*mut c_void, i32, *const GUID) -> HRESULT,
    pub GetMute: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
}

impl IAudioEndpointVolume {
    pub fn register_control_change_notify(&self, cb: &IAudioEndpointVolumeCallback) -> HRESULT {
        unsafe {
            (Interface::vtable(self).RegisterControlChangeNotify)(
                Interface::as_raw(self),
                Interface::as_raw(cb),
            )
        }
    }

    pub fn unregister_control_change_notify(&self, cb: &IAudioEndpointVolumeCallback) -> HRESULT {
        unsafe {
            (Interface::vtable(self).UnregisterControlChangeNotify)(
                Interface::as_raw(self),
                Interface::as_raw(cb),
            )
        }
    }

    pub fn set_master_volume_level_scalar(&self, level: f32, context: &GUID) -> HRESULT {
        unsafe {
            (Interface::vtable(self).SetMasterVolumeLevelScalar)(
                Interface::as_raw(self),
                level,
                context,
            )
        }
    }

    pub fn get_master_volume_level_scalar(&self) -> Result<f32, HRESULT> {
        let mut level = 0.0f32;
        let hr = unsafe {
            (Interface::vtable(self).GetMasterVolumeLevelScalar)(
                Interface::as_raw(self),
                &mut level,
            )
        };
        if hr.is_ok() { Ok(level) } else { Err(hr) }
    }

    pub fn set_mute(&self, mute: bool, context: &GUID) -> HRESULT {
        unsafe {
            (Interface::vtable(self).SetMute)(Interface::as_raw(self), i32::from(mute), context)
        }
    }

    pub fn get_mute(&self) -> Result<bool, HRESULT> {
        let mut muted = 0i32;
        let hr = unsafe { (Interface::vtable(self).GetMute)(Interface::as_raw(self), &mut muted) };
        if hr.is_ok() { Ok(muted != 0) } else { Err(hr) }
    }
}

define_interface!(
    IPolicyConfig,
    IPolicyConfig_Vtbl,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
interface_hierarchy!(IPolicyConfig, IUnknown);
#[repr(C)]
pub struct IPolicyConfig_Vtbl {
    pub base__: IUnknown_Vtbl,
    // Slots 3..=12: 10 undocumented methods preceding SetDefaultEndpoint (slot 13).
    pub _get_mix_format: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_device_format: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _reset_device_format: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _set_device_format: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_processing_period: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _set_processing_period: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_share_mode: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _set_share_mode: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_property_value: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _set_property_value: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    // Slot 13 (crate::logic::audio::SET_DEFAULT_ENDPOINT_SLOT)
    pub SetDefaultEndpoint: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
}

const _: () = assert!(
    std::mem::offset_of!(IPolicyConfig_Vtbl, SetDefaultEndpoint)
        == crate::logic::audio::SET_DEFAULT_ENDPOINT_SLOT * std::mem::size_of::<*const c_void>()
);

// ============================================================================
// Helpers & RAII Guards
// ============================================================================

pub struct PropVariantGuard(pub PROPVARIANT);

impl PropVariantGuard {
    pub fn as_lpwstr(&self) -> Option<String> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                let s = wide_ptr_to_string(inner.Anonymous.pwszVal);
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            }
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            if inner.vt == VT_UI4 {
                Some(inner.Anonymous.ulVal)
            } else {
                None
            }
        }
    }

    pub fn as_clsid_le_bytes(&self) -> Option<[u8; 16]> {
        unsafe {
            let inner = &self.0.Anonymous.Anonymous;
            if inner.vt == crate::logic::audio::VT_CLSID && !inner.Anonymous.puuid.is_null() {
                Some(guid_to_le_bytes(guid_to_core(*inner.Anonymous.puuid)))
            } else {
                None
            }
        }
    }
}

impl Drop for PropVariantGuard {
    fn drop(&mut self) {
        unsafe {
            PropVariantClear(&mut self.0);
        }
    }
}

/// # Safety
/// `ptr` is null or points to a NUL-terminated UTF-16 string.
pub unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while len < 32_768 {
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf16_lossy(slice)
}

/// # Safety
/// `ptr` is null or a NUL-terminated UTF-16 string from `CoTaskMemAlloc`; it is freed here.
pub unsafe fn wide_from_cotaskmem(ptr: *mut u16) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { wide_ptr_to_string(ptr) };
    unsafe { CoTaskMemFree(ptr.cast()) };
    Some(s)
}

pub fn guid_to_le_bytes(g: GUID) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&g.data1.to_le_bytes());
    out[4..6].copy_from_slice(&g.data2.to_le_bytes());
    out[6..8].copy_from_slice(&g.data3.to_le_bytes());
    out[8..16].copy_from_slice(&g.data4);
    out
}

pub fn create_device_enumerator() -> Result<IMMDeviceEnumerator, HRESULT> {
    let clsid = guid_from_core(CLSID_MM_DEVICE_ENUMERATOR);
    let iid = guid_from_core(IMMDeviceEnumerator::IID);
    let mut raw = ptr::null_mut();
    let hr =
        HRESULT(unsafe { CoCreateInstance(&clsid, ptr::null_mut(), CLSCTX_ALL, &iid, &mut raw) });
    if hr.is_ok() && !raw.is_null() {
        Ok(unsafe { IMMDeviceEnumerator::from_raw(raw) })
    } else {
        Err(hr)
    }
}

// ============================================================================
// COM Callbacks
// ============================================================================

#[repr(C)]
struct VolumeCallbackBox {
    vtable: *const IAudioEndpointVolumeCallback_Vtbl,
    count: RefCount,
    own_context: [u8; 16],
    on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
}

impl VolumeCallbackBox {
    const VTABLE: IAudioEndpointVolumeCallback_Vtbl = IAudioEndpointVolumeCallback_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        OnNotify: Self::on_notify,
    };

    fn create(
        own_context: [u8; 16],
        on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
    ) -> IAudioEndpointVolumeCallback {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            own_context,
            on_changed,
        });
        unsafe { IAudioEndpointVolumeCallback::from_raw(Box::into_raw(boxed).cast()) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return HRESULT(-2147467261); // E_POINTER
        }
        unsafe {
            let me = &*(this as *const Self);
            if *iid == IAudioEndpointVolumeCallback::IID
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
                HRESULT(-2147467262) // E_NOINTERFACE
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

    unsafe extern "system" fn on_notify(this: *mut c_void, notify_data: *const u8) -> HRESULT {
        if notify_data.is_null() {
            return HRESULT(0);
        }
        unsafe {
            let me = &*(this as *const Self);
            let bytes = std::slice::from_raw_parts(notify_data, 24);
            if let Some((level, muted)) = decode_volume_notification(bytes, &me.own_context) {
                (me.on_changed)(level, muted);
            }
        }
        HRESULT(0)
    }
}

#[repr(C)]
struct NotificationClientBox {
    vtable: *const IMMNotificationClient_Vtbl,
    count: RefCount,
    flow: i32,
    role: i32,
    on_default_changed: Arc<dyn Fn() + Send + Sync>,
}

impl NotificationClientBox {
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

    fn create(
        flow: i32,
        role: i32,
        on_default_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> IMMNotificationClient {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            count: RefCount::new(1),
            flow,
            role,
            on_default_changed,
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
            let me = &*(this as *const Self);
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
        _this: *mut c_void,
        _device_id: *const u16,
        _new_state: u32,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_device_added(
        _this: *mut c_void,
        _device_id: *const u16,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_device_removed(
        _this: *mut c_void,
        _device_id: *const u16,
    ) -> HRESULT {
        HRESULT(0)
    }

    unsafe extern "system" fn on_default_device_changed(
        this: *mut c_void,
        flow: i32,
        role: i32,
        _default_device_id: *const u16,
    ) -> HRESULT {
        unsafe {
            let me = &*(this as *const Self);
            if flow == me.flow && role == me.role {
                (me.on_default_changed)();
            }
        }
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

// ============================================================================
// VolumeService
// ============================================================================

struct VolumeInner {
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: Option<IAudioEndpointVolume>,
    volume_cb: Option<IAudioEndpointVolumeCallback>,
    notify_cb: Option<IMMNotificationClient>,
}

// CoreAudio COM interfaces / agile callbacks are safe to access under the internal mutex
// from MTA threads (`ComGuard::enter_mta()`).
unsafe impl Send for VolumeInner {}

pub struct VolumeService {
    flow: i32,
    role: i32,
    context_guid: GUID,
    context_bytes: [u8; 16],
    inner: Mutex<VolumeInner>,
    on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
    on_default_device_changed: Arc<dyn Fn() + Send + Sync>,
}

impl VolumeService {
    pub fn speakers(
        on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
        on_default_device_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::new(
            E_FLOW_RENDER,
            E_ROLE_MULTIMEDIA,
            on_changed,
            on_default_device_changed,
        )
    }

    pub fn microphone(
        on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
        on_default_device_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::new(
            E_FLOW_CAPTURE,
            E_ROLE_CONSOLE,
            on_changed,
            on_default_device_changed,
        )
    }

    fn new(
        flow: i32,
        role: i32,
        on_changed: Arc<dyn Fn(f32, bool) + Send + Sync>,
        on_default_device_changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut sys_guid = unsafe { zeroed() };
        let hr = unsafe { CoCreateGuid(&mut sys_guid) };
        let context_guid = if hr == 0 {
            guid_to_core(sys_guid)
        } else {
            GUID::from_u128(0x486f6c6d_566f_6c75_6d65_436f6e746578)
        };
        let context_bytes = guid_to_le_bytes(context_guid);
        Self {
            flow,
            role,
            context_guid,
            context_bytes,
            inner: Mutex::new(VolumeInner {
                enumerator: None,
                endpoint: None,
                volume_cb: None,
                notify_cb: None,
            }),
            on_changed,
            on_default_device_changed,
        }
    }

    pub fn bind(&self) {
        let _com = ComGuard::enter_mta();
        self.release_endpoint();

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.enumerator.is_none() {
            match create_device_enumerator() {
                Ok(enumerator) => {
                    let notify_cb = NotificationClientBox::create(
                        self.flow,
                        self.role,
                        Arc::clone(&self.on_default_device_changed),
                    );
                    let _ = enumerator.register_endpoint_notification_callback(&notify_cb);
                    guard.enumerator = Some(enumerator);
                    guard.notify_cb = Some(notify_cb);
                }
                Err(hr) => {
                    tracing::debug!("VolumeService enumerator unavailable: 0x{:08X}", hr.0);
                    return;
                }
            }
        }

        let Some(enumerator) = guard.enumerator.as_ref() else {
            return;
        };
        let Ok(device) = enumerator.get_default_audio_endpoint(self.flow, self.role) else {
            return;
        };
        if let Ok(endpoint) = device.activate::<IAudioEndpointVolume>(CLSCTX_ALL) {
            let volume_cb =
                VolumeCallbackBox::create(self.context_bytes, Arc::clone(&self.on_changed));
            let _ = endpoint.register_control_change_notify(&volume_cb);
            guard.endpoint = Some(endpoint);
            guard.volume_cb = Some(volume_cb);
        }
    }

    fn release_endpoint(&self) {
        let (endpoint, volume_cb) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (guard.endpoint.take(), guard.volume_cb.take())
        };
        if let (Some(ep), Some(cb)) = (endpoint.as_ref(), volume_cb.as_ref()) {
            let _ = ep.unregister_control_change_notify(cb);
        }
    }

    pub fn shutdown(&self) {
        let _com = ComGuard::enter_mta();
        self.release_endpoint();
        let (enumerator, notify_cb) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (guard.enumerator.take(), guard.notify_cb.take())
        };
        if let (Some(en), Some(cb)) = (enumerator.as_ref(), notify_cb.as_ref()) {
            let _ = en.unregister_endpoint_notification_callback(cb);
        }
    }

    pub fn try_get(&self) -> Option<(f32, bool)> {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let ep = guard.endpoint.as_ref()?;
        let level = ep.get_master_volume_level_scalar().ok()?;
        let muted = ep.get_mute().ok()?;
        Some((level, muted))
    }

    pub fn set_level(&self, level: f32) {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ep) = guard.endpoint.as_ref() else {
            return;
        };
        let clamped = level.clamp(0.0, 1.0);
        let _ = ep.set_master_volume_level_scalar(clamped, &self.context_guid);
        if let Ok(true) = ep.get_mute()
            && clamped > 0.0
        {
            let _ = ep.set_mute(false, &self.context_guid);
        }
    }

    pub fn toggle_mute(&self) {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ep) = guard.endpoint.as_ref() else {
            return;
        };
        if let Ok(muted) = ep.get_mute() {
            let _ = ep.set_mute(!muted, &self.context_guid);
        }
    }

    pub fn set_mute(&self, mute: bool) {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ep) = guard.endpoint.as_ref() else {
            return;
        };
        let _ = ep.set_mute(mute, &self.context_guid);
        if self.flow != E_FLOW_CAPTURE {
            return;
        }
        let Some(enumerator) = guard.enumerator.as_ref() else {
            return;
        };
        if let Ok(comm_dev) =
            enumerator.get_default_audio_endpoint(E_FLOW_CAPTURE, E_ROLE_COMMUNICATIONS)
            && let Ok(comm_ep) = comm_dev.activate::<IAudioEndpointVolume>(CLSCTX_ALL)
        {
            let _ = comm_ep.set_mute(mute, &self.context_guid);
        }
    }

    pub fn outputs(&self) -> (Vec<AudioOutput>, Option<String>) {
        let _com = ComGuard::enter_mta();
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(enumerator) = guard.enumerator.as_ref() else {
            return (Vec::new(), None);
        };

        let default_id = enumerator
            .get_default_audio_endpoint(E_FLOW_RENDER, E_ROLE_MULTIMEDIA)
            .ok()
            .and_then(|d| d.get_id());

        let mut list = Vec::new();
        if let Ok(devices) = enumerator.enum_audio_endpoints(E_FLOW_RENDER, DEVICE_STATE_ACTIVE)
            && let Ok(count) = devices.get_count()
        {
            for i in 0..count {
                let Ok(device) = devices.item(i) else {
                    continue;
                };
                let Some(id) = device.get_id() else {
                    continue;
                };
                let (name, form_factor) = Self::describe_device(&device);
                list.push(AudioOutput {
                    id,
                    name,
                    glyph: output_device_glyph(form_factor).to_string(),
                });
            }
        }

        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name))
        });
        (list, default_id)
    }

    fn describe_device(device: &IMMDevice) -> (String, i32) {
        let mut name = String::from("Unknown device");
        let mut form_factor = 10i32; // UnknownFormFactor
        let Ok(store) = device.open_property_store(STGM_READ) else {
            return (name, form_factor);
        };
        if let Ok(prop) = store.get_value(&PKEY_DEVICE_FRIENDLY_NAME)
            && let Some(s) = prop.as_lpwstr()
        {
            name = s;
        }
        if let Ok(prop) = store.get_value(&PKEY_AudioEndpoint_FormFactor)
            && let Some(ff) = prop.as_u32()
        {
            form_factor = ff as i32;
        }
        (name, form_factor)
    }

    pub fn set_default(&self, id: &str) -> bool {
        let _com = ComGuard::enter_mta();
        let clsid = guid_from_core(CLSID_POLICY_CONFIG_CLIENT);
        let iid = guid_from_core(IPolicyConfig::IID);
        let mut raw = ptr::null_mut();
        let hr = HRESULT(unsafe {
            CoCreateInstance(&clsid, ptr::null_mut(), CLSCTX_ALL, &iid, &mut raw)
        });
        if !hr.is_ok() || raw.is_null() {
            return false;
        }
        let policy = unsafe { IPolicyConfig::from_raw(raw) };
        let wide = to_wide(id);
        for role in [E_ROLE_CONSOLE, E_ROLE_MULTIMEDIA, E_ROLE_COMMUNICATIONS] {
            let hr = unsafe {
                (Interface::vtable(&policy).SetDefaultEndpoint)(
                    Interface::as_raw(&policy),
                    wide.as_ptr(),
                    role,
                )
            };
            if !hr.is_ok() {
                return false;
            }
        }
        true
    }
}

impl Drop for VolumeService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

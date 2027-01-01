//! WinRT Bluetooth radio control and CoreAudio/IKsControl paired audio connect/disconnect
//! (`BluetoothControl.cs`).

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms)]

use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows_core::imp::{define_interface, interface_hierarchy};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};
use windows_sys::Win32::Media::Audio::DEVICE_STATEMASK_ALL;
use windows_sys::Win32::System::Com::{CLSCTX_ALL, STGM_READ};

use crate::logic::bluetooth::{BtDevice, belongs_to_bt_device, is_bluetooth_filter};
use crate::win32::async_bridge::ComGuard;
use crate::win32::bluetooth_battery;
use crate::win32::volume_service::{
    E_FLOW_ALL, IMMDevice, PKEY_DEVICE_CONTAINER_ID, create_device_enumerator, wide_from_cotaskmem,
};
use crate::win32::winrt_abi::{Radio, RadioAccessStatus, RadioKind, RadioState};

const KSPROPSETID_BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
const KSPROPERTY_ONESHOT_DISCONNECT: u32 = 1;
const KSPROPERTY_TYPE_GET: u32 = 1;

#[repr(C)]
pub struct KSPROPERTY {
    set: GUID,
    id: u32,
    flags: u32,
}

// ============================================================================
// COM Interface Definitions (`devicetopology.h`, `ksproxy.h`)
// ============================================================================

define_interface!(
    IDeviceTopology,
    IDeviceTopology_Vtbl,
    0x2a07407e_6497_4a18_9787_32f79bd0d98f
);
interface_hierarchy!(IDeviceTopology, IUnknown);
#[repr(C)]
pub struct IDeviceTopology_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetConnectorCount: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    pub GetConnector: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

impl IDeviceTopology {
    fn get_connector(&self, index: u32) -> Result<IConnector, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetConnector)(Interface::as_raw(self), index, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IConnector::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IConnector,
    IConnector_Vtbl,
    0x9c2c4058_23f5_41de_877a_df3af236a09e
);
interface_hierarchy!(IConnector, IUnknown);
#[repr(C)]
pub struct IConnector_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub GetType: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetDataFlow: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub ConnectTo: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    pub Disconnect: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub IsConnected: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    pub GetConnectedTo: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    pub GetConnectorIdConnectedTo: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    pub GetDeviceIdConnectedTo: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
}

impl IConnector {
    fn get_connected_to(&self) -> Result<IUnknown, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr =
            unsafe { (Interface::vtable(self).GetConnectedTo)(Interface::as_raw(self), &mut raw) };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { IUnknown::from_raw(raw) })
        } else {
            Err(hr)
        }
    }

    fn get_device_id_connected_to(&self) -> Option<String> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).GetDeviceIdConnectedTo)(Interface::as_raw(self), &mut raw)
        };
        let s = unsafe { wide_from_cotaskmem(raw) };
        if hr.is_ok() { s } else { None }
    }
}

define_interface!(IPart, IPart_Vtbl, 0xae2de0e4_5bca_4f2d_aa46_5d13f8fdb3a9);
interface_hierarchy!(IPart, IUnknown);
#[repr(C)]
pub struct IPart_Vtbl {
    pub base__: IUnknown_Vtbl,
    // Slots 3..=12 precede Activate (slot 13).
    pub _get_name: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_local_id: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_global_id: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_part_type: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_sub_type: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_control_interface_count: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_control_interface: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _enum_parts_incoming: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _enum_parts_outgoing: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub _get_topology_object: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    pub Activate:
        unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT,
}

const _: () = assert!(
    std::mem::offset_of!(IPart_Vtbl, Activate) == 13 * std::mem::size_of::<*const c_void>()
);

impl IPart {
    fn activate<T: Interface>(&self, cls_ctx: u32) -> Result<T, HRESULT> {
        let mut raw = ptr::null_mut();
        let hr = unsafe {
            (Interface::vtable(self).Activate)(Interface::as_raw(self), cls_ctx, &T::IID, &mut raw)
        };
        if hr.is_ok() && !raw.is_null() {
            Ok(unsafe { T::from_raw(raw) })
        } else {
            Err(hr)
        }
    }
}

define_interface!(
    IKsControl,
    IKsControl_Vtbl,
    0x28f54685_06fd_11d2_b27a_00a0c9223196
);
interface_hierarchy!(IKsControl, IUnknown);
#[repr(C)]
pub struct IKsControl_Vtbl {
    pub base__: IUnknown_Vtbl,
    pub KsProperty: unsafe extern "system" fn(
        *mut c_void,
        *const KSPROPERTY,
        u32,
        *mut c_void,
        u32,
        *mut u32,
    ) -> HRESULT,
}

impl IKsControl {
    fn ks_property(&self, prop: &KSPROPERTY) -> HRESULT {
        let mut returned = 0u32;
        unsafe {
            (Interface::vtable(self).KsProperty)(
                Interface::as_raw(self),
                prop,
                size_of::<KSPROPERTY>() as u32,
                ptr::null_mut(),
                0,
                &mut returned,
            )
        }
    }
}

// ============================================================================
// Public Bluetooth Control API
// ============================================================================

pub fn find_bluetooth_radio() -> Option<Radio> {
    let _com = ComGuard::enter_mta();
    let op = Radio::GetRadiosAsync().ok()?;
    let radios = op.get().ok()?;
    let count = radios.Size().ok()?;
    for i in 0..count {
        if let Ok(radio) = radios.GetAt(i)
            && radio.Kind().ok() == Some(RadioKind::Bluetooth)
        {
            return Some(radio);
        }
    }
    None
}

pub fn radio_is_on(radio: &Radio) -> Option<bool> {
    let _com = ComGuard::enter_mta();
    radio.State().ok().map(|s| s == RadioState::On)
}

pub fn set_radio_state(radio: &Radio, on: bool) -> bool {
    let _com = ComGuard::enter_mta();
    let Ok(access_op) = Radio::RequestAccessAsync() else {
        return false;
    };
    if access_op.get().ok() != Some(RadioAccessStatus::Allowed) {
        return false;
    }
    let target = if on { RadioState::On } else { RadioState::Off };
    let Ok(state_op) = radio.SetStateAsync(target) else {
        return false;
    };
    state_op.get().ok() == Some(RadioAccessStatus::Allowed)
}

pub fn paired() -> Vec<(BtDevice, bool)> {
    let _com = ComGuard::enter_mta();
    let mut filters: Vec<(String, [u8; 16])> = Vec::new();
    for_each_filter(|id, container, _part| {
        filters.push((id.to_string(), container));
    });

    bluetooth_battery::scan_all()
        .into_iter()
        .filter(|d| d.paired)
        .map(|d| {
            let can_connect = filters
                .iter()
                .any(|(id, container)| belongs_to_bt_device(id, *container, &d));
            (d, can_connect)
        })
        .collect()
}

pub fn set_connected(device: &BtDevice, connect: bool) -> bool {
    let _com = ComGuard::enter_mta();
    let mut asked = 0usize;
    let prop_id = if connect {
        KSPROPERTY_ONESHOT_RECONNECT
    } else {
        KSPROPERTY_ONESHOT_DISCONNECT
    };
    for_each_filter(|id, container, part| {
        if !belongs_to_bt_device(id, container, device) {
            return;
        }
        let Ok(control) = part.activate::<IKsControl>(CLSCTX_ALL) else {
            return;
        };
        let prop = KSPROPERTY {
            set: KSPROPSETID_BT_AUDIO,
            id: prop_id,
            flags: KSPROPERTY_TYPE_GET,
        };
        let hr = control.ks_property(&prop);
        if hr.is_ok() {
            asked += 1;
        } else {
            tracing::debug!(
                "Bluetooth {} refused: 0x{:08X}",
                if connect { "connect" } else { "disconnect" },
                hr.0
            );
        }
    });
    asked > 0
}

fn for_each_filter(mut visit: impl FnMut(&str, [u8; 16], &IPart)) {
    let Ok(enumerator) = create_device_enumerator() else {
        return;
    };
    let Ok(devices) = enumerator.enum_audio_endpoints(E_FLOW_ALL, DEVICE_STATEMASK_ALL) else {
        return;
    };
    let Ok(count) = devices.get_count() else {
        return;
    };

    let mut seen: HashSet<String> = HashSet::new();
    for i in 0..count {
        let Ok(device) = devices.item(i) else {
            continue;
        };
        let Ok(topology) = device.activate::<IDeviceTopology>(CLSCTX_ALL) else {
            continue;
        };
        let Ok(connector) = topology.get_connector(0) else {
            continue;
        };
        let Some(filter_id) = connector.get_device_id_connected_to() else {
            continue;
        };
        if !is_bluetooth_filter(&filter_id) || !seen.insert(filter_id.to_ascii_lowercase()) {
            continue;
        }
        let Ok(other) = connector.get_connected_to() else {
            continue;
        };
        let Ok(part) = other.cast::<IPart>() else {
            continue;
        };
        let container = container_of(&device);
        visit(&filter_id, container, &part);
    }
}

fn container_of(device: &IMMDevice) -> [u8; 16] {
    let Ok(store) = device.open_property_store(STGM_READ) else {
        return [0u8; 16];
    };
    let Ok(prop) = store.get_value(&PKEY_DEVICE_CONTAINER_ID) else {
        return [0u8; 16];
    };
    prop.as_clsid_le_bytes().unwrap_or([0u8; 16])
}

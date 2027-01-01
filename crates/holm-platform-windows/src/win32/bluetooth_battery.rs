//! SetupDi Bluetooth battery and paired-device enumeration (`BluetoothBattery.cs`).

use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
    SetupDiGetDevicePropertyW,
};
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::core::GUID;

use crate::logic::bluetooth::{
    BtDevice, clean_noise_suffix, decode_devprop_bool, decode_devprop_guid, decode_devprop_string,
    decode_devprop_u8, decode_devprop_u32, extract_address_from_instance_id, is_device_node,
    is_zero_address,
};
use crate::win32::native::{from_wide_nul, to_wide};

const KEY_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const KEY_ADDRESS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
    pid: 1,
};
const KEY_CLASS_OF_DEVICE: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
    pid: 10,
};
const KEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const KEY_DEVICE_DESC: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 2,
};
const KEY_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};
// Undocumented DEVPROPKEY used by Windows Bluetooth Settings for "Connected".
const KEY_CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};

struct DevInfoSetGuard(HDEVINFO);
impl Drop for DevInfoSetGuard {
    fn drop(&mut self) {
        unsafe {
            SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

/// Returns Bluetooth devices that report a battery level, sorted by name.
pub fn scan() -> Vec<BtDevice> {
    scan_all().into_iter().filter(|d| d.battery >= 0).collect()
}

/// Returns every paired Bluetooth device and any other device reporting a battery level, sorted by name.
pub fn scan_all() -> Vec<BtDevice> {
    let mut by_address: HashMap<String, BtDevice> = HashMap::new();
    let mut buffer = [0u8; 1024];
    let mut id_buffer = [0u16; 512];

    for enumerator in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
        let wide_enum = to_wide(enumerator);
        let set = unsafe {
            SetupDiGetClassDevsW(
                ptr::null(),
                wide_enum.as_ptr(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_ALLCLASSES,
            )
        };
        if set == 0 || set == -1 {
            continue;
        }
        let _guard = DevInfoSetGuard(set);

        let mut data: SP_DEVINFO_DATA = unsafe { zeroed() };
        data.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut index = 0u32;
        while unsafe { SetupDiEnumDeviceInfo(set, index, &mut data) } != 0 {
            index += 1;
            let mut req_len = 0u32;
            let id = if unsafe {
                SetupDiGetDeviceInstanceIdW(
                    set,
                    &data,
                    id_buffer.as_mut_ptr(),
                    id_buffer.len() as u32,
                    &mut req_len,
                )
            } != 0
            {
                let end = (req_len.saturating_sub(1) as usize).min(id_buffer.len());
                from_wide_nul(&id_buffer[..end])
            } else {
                String::new()
            };

            let address = read_string(set, &data, &KEY_ADDRESS, &mut buffer)
                .or_else(|| extract_address_from_instance_id(&id));
            let Some(address) = address else {
                continue;
            };
            if is_zero_address(&address) {
                continue;
            }

            let key = address.to_ascii_uppercase();
            let dev = by_address.entry(key.clone()).or_insert_with(|| BtDevice {
                address: key,
                ..BtDevice::default()
            });

            if is_device_node(&id) {
                if let Some(n) = read_string(set, &data, &KEY_FRIENDLY_NAME, &mut buffer)
                    .or_else(|| read_string(set, &data, &KEY_DEVICE_DESC, &mut buffer))
                {
                    dev.name = n;
                }
                if let Some(connected) = read_bool(set, &data, &KEY_CONNECTED, &mut buffer) {
                    dev.connected = Some(connected);
                }
                if let Some(cod) = read_u32(set, &data, &KEY_CLASS_OF_DEVICE, &mut buffer) {
                    dev.class_of_device = cod;
                }
                if let Some(container) = read_guid(set, &data, &KEY_CONTAINER_ID, &mut buffer) {
                    dev.container_id = container;
                }
                dev.paired = true;
            } else if dev.fallback_name.is_none()
                && let Some(n) = read_string(set, &data, &KEY_FRIENDLY_NAME, &mut buffer)
            {
                dev.fallback_name = Some(clean_noise_suffix(&n));
            }

            if let Some(level) = read_u8(set, &data, &KEY_BATTERY, &mut buffer)
                && level <= 100
            {
                dev.battery = level as i32;
            }
        }
    }

    let mut result: Vec<BtDevice> = by_address
        .into_values()
        .filter(|d| d.paired || d.battery >= 0)
        .collect();
    for d in &mut result {
        if d.name.is_empty() {
            d.name = d
                .fallback_name
                .clone()
                .unwrap_or_else(|| "Bluetooth device".to_string());
        }
    }
    result.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    result
}

fn read_prop(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<(u32, usize)> {
    let mut prop_type = 0u32;
    let mut required = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            set,
            data,
            key,
            &mut prop_type,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut required,
            0,
        )
    };
    if ok != 0 {
        Some((prop_type, (required as usize).min(buffer.len())))
    } else {
        None
    }
}

fn read_string(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<String> {
    let (ty, len) = read_prop(set, data, key, buffer)?;
    decode_devprop_string(ty, &buffer[..len])
}

fn read_u8(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<u8> {
    let (ty, len) = read_prop(set, data, key, buffer)?;
    decode_devprop_u8(ty, &buffer[..len])
}

fn read_bool(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<bool> {
    let (ty, len) = read_prop(set, data, key, buffer)?;
    decode_devprop_bool(ty, &buffer[..len])
}

fn read_guid(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<[u8; 16]> {
    let (ty, len) = read_prop(set, data, key, buffer)?;
    decode_devprop_guid(ty, &buffer[..len])
}

fn read_u32(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    buffer: &mut [u8],
) -> Option<u32> {
    let (ty, len) = read_prop(set, data, key, buffer)?;
    decode_devprop_u32(ty, &buffer[..len])
}

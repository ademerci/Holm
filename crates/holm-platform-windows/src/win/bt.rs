//! Bluetooth listing (C.10, WIN-022): the three enumerators and their device properties. The merge is `pure::bluetooth`.

use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::DEVPROPKEY;
use windows::core::{GUID, PCWSTR};

use crate::pure::bluetooth::RawEntry;

const BT_ADDR: GUID = GUID::from_u128(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A);
const BATTERY: GUID = GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5);
const NAME: GUID = GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0);
const CONTAINER: GUID = GUID::from_u128(0x8C7ED206_3F8A_4827_B3AB_AE9E1FAEFC6C);
const CONNECTED: GUID = GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29);

const TYPE_STRING: u32 = 0x12;
const TYPE_BYTE: u32 = 0x3;
const TYPE_UINT32: u32 = 0x7;
const TYPE_UINT64: u32 = 0x9;
const TYPE_GUID: u32 = 0xD;
const TYPE_BOOLEAN: u32 = 0x11;

/// Every entry of `BTHENUM`, `BTHLE` and `BTHLEDEVICE` in the order of the listing; `None` only if none of the three opens.
pub fn entries() -> Option<Vec<RawEntry>> {
    let mut out = Vec::new();
    let mut opened = false;
    for e in ["BTHENUM", "BTHLE", "BTHLEDEVICE"] {
        let w: Vec<u16> = e.encode_utf16().chain(Some(0)).collect();
        let Ok(set) = (unsafe {
            SetupDiGetClassDevsW(
                None,
                PCWSTR(w.as_ptr()),
                None,
                DIGCF_PRESENT | DIGCF_ALLCLASSES,
            )
        }) else {
            continue;
        };
        opened = true;
        let mut i = 0;
        loop {
            let mut d = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe { SetupDiEnumDeviceInfo(set, i, &mut d) }.is_err() {
                break;
            }
            i += 1;
            out.push(entry(set, &d));
        }
        let _ = unsafe { SetupDiDestroyDeviceInfoList(set) };
    }
    opened.then_some(out)
}

fn entry(set: HDEVINFO, d: &SP_DEVINFO_DATA) -> RawEntry {
    let mut id = [0u16; 512];
    let instance_id = if unsafe { SetupDiGetDeviceInstanceIdW(set, d, Some(&mut id), None) }.is_ok()
    {
        let end = id.iter().position(|&c| c == 0).unwrap_or(id.len());
        String::from_utf16_lossy(&id[..end])
    } else {
        String::new()
    };
    let address = match prop(set, d, BT_ADDR, 1) {
        Some((TYPE_UINT64, b)) if b.len() >= 8 => {
            Some(u64::from_le_bytes(b[..8].try_into().unwrap()))
        }
        Some((TYPE_STRING, b)) => u64::from_str_radix(text(&b).trim(), 16).ok(),
        _ => None,
    };
    RawEntry {
        address,
        class_of_device: match prop(set, d, BT_ADDR, 10) {
            Some((TYPE_UINT32, b)) if b.len() >= 4 => {
                Some(u32::from_le_bytes(b[..4].try_into().unwrap()))
            }
            _ => None,
        },
        battery: match prop(set, d, BATTERY, 2) {
            Some((TYPE_BYTE, b)) if !b.is_empty() && b[0] <= 100 => Some(b[0]),
            _ => None,
        },
        friendly_name: string(set, d, NAME, 14),
        description: string(set, d, NAME, 2),
        container: match prop(set, d, CONTAINER, 2) {
            Some((TYPE_GUID, b)) if b.len() >= 16 => Some(format!(
                "{:?}",
                GUID::from_u128(u128::from_be_bytes(guid_be(&b)))
            )),
            _ => None,
        },
        connected: match prop(set, d, CONNECTED, 15) {
            Some((TYPE_BOOLEAN, b)) if !b.is_empty() => Some(b[0] != 0),
            _ => None,
        },
        instance_id,
    }
}

/// A GUID as stored (mixed endian) in the big-endian order of `GUID::from_u128`.
fn guid_be(b: &[u8]) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&[b[3], b[2], b[1], b[0]]);
    o[4..6].copy_from_slice(&[b[5], b[4]]);
    o[6..8].copy_from_slice(&[b[7], b[6]]);
    o[8..16].copy_from_slice(&b[8..16]);
    o
}

fn text(b: &[u8]) -> String {
    let w: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn string(set: HDEVINFO, d: &SP_DEVINFO_DATA, g: GUID, pid: u32) -> Option<String> {
    match prop(set, d, g, pid) {
        Some((TYPE_STRING, b)) => Some(text(&b)),
        _ => None,
    }
}

/// One property: its type and bytes; `None` if it is absent or unreadable (that property is left out, C.10).
fn prop(set: HDEVINFO, d: &SP_DEVINFO_DATA, g: GUID, pid: u32) -> Option<(u32, Vec<u8>)> {
    let key = DEVPROPKEY { fmtid: g, pid };
    let mut t = DEVPROPTYPE::default();
    let mut need = 0u32;
    let _ = unsafe { SetupDiGetDevicePropertyW(set, d, &key, &mut t, None, Some(&mut need), 0) };
    if need == 0 || need > 4096 {
        return None;
    }
    let mut buf = vec![0u8; need as usize];
    unsafe { SetupDiGetDevicePropertyW(set, d, &key, &mut t, Some(&mut buf), None, 0) }.ok()?;
    Some((t.0, buf))
}

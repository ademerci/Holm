//! `Eject` of a USB stick (C.16, WIN-032). The answers and the three tries are `pure::eject`.

use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};
use windows::core::PCWSTR;

use crate::pure::eject::{EjectStep, volume_path, with_tries};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn eject(root: &str) -> EjectStep {
    const DRIVE_REMOVABLE: u32 = 2;
    let r = wide(root);
    if volume_path(root).is_none()
        || unsafe { GetDriveTypeW(PCWSTR(r.as_ptr())) } != DRIVE_REMOVABLE
    {
        return EjectStep::NotRemovable;
    }
    let Some(n) = volume_path(root).and_then(|v| device_number(&v)) else {
        return EjectStep::NoDeviceNumber;
    };
    let Some(parent) = disk_parent(n) else {
        return EjectStep::NoDevice;
    };
    with_tries(
        || {
            let mut veto = PNP_VETO_TYPE::default();
            let mut name = [0u16; 260]; // A name buffer keeps Windows from showing its own dialog.
            let r =
                unsafe { CM_Request_Device_EjectW(parent, Some(&mut veto), Some(&mut name), 0) };
            if r == CR_SUCCESS && veto.0 == 0 {
                Ok(())
            } else {
                Err(veto.0 != 0)
            }
        },
        || std::thread::sleep(std::time::Duration::from_millis(500)),
    )
}

/// (device type, number) of a volume or disk path.
fn device_number(path: &str) -> Option<(u32, u32)> {
    let p = wide(path);
    let h: HANDLE = unsafe {
        CreateFileW(
            PCWSTR(p.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()?;
    let mut n = STORAGE_DEVICE_NUMBER::default();
    let mut got = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut n as *mut _ as *mut _),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut got),
            None,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(h) };
    ok.then_some((n.DeviceType, n.DeviceNumber))
}

/// The parent device node of the disk with that number, from the disk interface list.
fn disk_parent(want: (u32, u32)) -> Option<u32> {
    let set = unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVINTERFACE_DISK),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .ok()?;
    let mut found = None;
    let mut i = 0;
    loop {
        let mut itf = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVINTERFACE_DISK, i, &mut itf) }
            .is_err()
        {
            break;
        }
        i += 1;
        // The detail is a u32 size followed by the path; 8-byte aligned buffer of 1 KiB words.
        let mut buf = vec![0u64; 256];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        let mut dev = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(set, &itf, Some(detail), 2048, None, Some(&mut dev))
        }
        .is_err()
        {
            continue;
        }
        let path_ptr = unsafe { (*detail).DevicePath.as_ptr() };
        let path = unsafe { PCWSTR(path_ptr).to_string() }.unwrap_or_default();
        if device_number(&path) == Some(want) {
            let mut parent = 0u32;
            if unsafe { CM_Get_Parent(&mut parent, dev.DevInst, 0) } == CR_SUCCESS {
                found = Some(parent);
            }
            break;
        }
    }
    let _ = unsafe { SetupDiDestroyDeviceInfoList(set) };
    found
}

//! `Eject` of a USB drive (WIN-032, C.16), on a job.

use std::mem::size_of;
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};
use windows::core::PCWSTR;

use crate::pure::eject::{self, Try};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The storage device number of a volume or disk path, opened with no access rights.
fn device_number(path: PCWSTR) -> Option<u32> {
    let h: HANDLE = unsafe {
        CreateFileW(
            path,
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
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.then_some(n.DeviceNumber)
}

/// The device instance of the disk with that number, from the disk interface list.
fn disk_instance(number: u32) -> Option<u32> {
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
    for i in 0.. {
        let mut iface = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVINTERFACE_DISK, i, &mut iface) }
            .is_err()
        {
            break;
        }
        // The detail is a size field followed by the path; 8-byte aligned buffer, size as the 64-bit layout asks.
        let mut buf = vec![0u64; 512];
        let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe { (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 };
        let mut info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                Some(detail),
                (buf.len() * 8) as u32,
                None,
                Some(&mut info),
            )
        }
        .is_err()
        {
            continue;
        }
        let path = unsafe { PCWSTR((*detail).DevicePath.as_ptr()) };
        if device_number(path) == Some(number) {
            found = Some(info.DevInst);
            break;
        }
    }
    unsafe {
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    found
}

/// The five answers of WIN-032.
pub fn eject(root: &str) -> Result<(), &'static str> {
    const DRIVE_REMOVABLE: u32 = 2;
    let r = wide(root);
    if unsafe { GetDriveTypeW(PCWSTR(r.as_ptr())) } != DRIVE_REMOVABLE {
        return Err(eject::NOT_REMOVABLE);
    }
    let volume = wide(&eject::volume_path(root).ok_or(eject::NO_DRIVE)?);
    let number = device_number(PCWSTR(volume.as_ptr())).ok_or(eject::NO_DRIVE)?;
    let disk = disk_instance(number).ok_or(eject::NO_DEVICE)?;
    let mut parent = 0u32;
    if unsafe { CM_Get_Parent(&mut parent, disk, 0) } != CR_SUCCESS {
        return Err(eject::NO_DEVICE);
    }
    let mut tries = Vec::new();
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        let mut veto = PNP_VetoTypeUnknown;
        let mut name = [0u16; 260];
        let cr = unsafe { CM_Request_Device_EjectW(parent, Some(&mut veto), Some(&mut name), 0) };
        let t = if cr == CR_SUCCESS && veto == PNP_VetoTypeUnknown {
            Try::Done
        } else if veto != PNP_VetoTypeUnknown {
            Try::Vetoed
        } else {
            Try::Failed
        };
        tries.push(t);
        if t == Try::Done {
            break;
        }
    }
    eject::answer(&tries)
}

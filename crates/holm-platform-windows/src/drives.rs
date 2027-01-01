#![cfg(target_os = "windows")]

//! Removable USB/SD drive enumeration, `WM_DEVICECHANGE` arrival/removal notifications,
//! and safe hardware ejection (`WindowsRemovableDrivesPlatform.cs`, `UsbDrives.cs`).

use std::mem::size_of;
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

use holm_platform::{EventHub, RemovableDrive, RemovableDrivesPlatform, Subscription};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Parent, CM_Request_Device_EjectW, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    HDEVINFO, PNP_VETO_TYPE, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW,
    GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};

use crate::logic::drives::{
    UsbDrive, UsbDrives, is_scannable_drive_letter, normalize_volume_label, parse_eject_id,
    to_removable_drive,
};
use crate::win32::msg_loop::{MsgRegSlot, register_drives, unregister_drives};
use crate::win32::native::{from_wide_nul, to_wide};

const DRIVE_REMOVABLE: u32 = 2;

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct DevInfoGuard(HDEVINFO);

impl Drop for DevInfoGuard {
    fn drop(&mut self) {
        if self.0 != -1isize && self.0 != 0 {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

/// Reads metadata for `letter` if it is a ready removable drive, else returns `None`
/// (called by `win32::msg_loop` on `WM_DEVICECHANGE` arrival).
pub fn read_drive(letter: char) -> Option<UsbDrive> {
    let upper = letter.to_ascii_uppercase();
    if !upper.is_ascii_uppercase() {
        return None;
    }
    let root = format!(r"{upper}:\");
    let root_wide = to_wide(&root);
    if unsafe { GetDriveTypeW(root_wide.as_ptr()) } != DRIVE_REMOVABLE {
        return None;
    }

    let mut vol_buf = vec![0u16; 260];
    let ok_vol = unsafe {
        GetVolumeInformationW(
            root_wide.as_ptr(),
            vol_buf.as_mut_ptr(),
            vol_buf.len() as u32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        )
    };
    if ok_vol == 0 {
        return None;
    }

    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let ok_space = unsafe {
        GetDiskFreeSpaceExW(
            root_wide.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            ptr::null_mut(),
        )
    };
    if ok_space == 0 {
        return None;
    }

    let label = normalize_volume_label(&from_wide_nul(&vol_buf));
    Some(UsbDrive::new(
        upper,
        label,
        total_bytes.min(i64::MAX as u64) as i64,
        free_avail.min(i64::MAX as u64) as i64,
    ))
}

fn device_number(path: &str) -> Option<STORAGE_DEVICE_NUMBER> {
    let wide = to_wide(path);
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }
    let _guard = HandleGuard(handle);
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut returned: u32 = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            ptr::null(),
            0,
            (&mut number as *mut STORAGE_DEVICE_NUMBER).cast(),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if ok != 0 { Some(number) } else { None }
}

fn disk_of(volume: STORAGE_DEVICE_NUMBER) -> Option<u32> {
    let guid = GUID_DEVINTERFACE_DISK;
    let set = unsafe {
        SetupDiGetClassDevsW(
            &guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if set == -1isize || set == 0 {
        return None;
    }
    let _guard = DevInfoGuard(set);

    let mut detail = vec![0u8; 2048];
    let cb_detail: u32 = if size_of::<usize>() == 8 { 8 } else { 6 };

    for i in 0u32.. {
        let mut data: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInterfaces(set, ptr::null(), &guid, i, &mut data) } == 0 {
            return None;
        }
        let mut info: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        detail[0..4].copy_from_slice(&cb_detail.to_le_bytes());
        let mut required: u32 = 0;
        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set,
                &data,
                detail.as_mut_ptr().cast(),
                detail.len() as u32,
                &mut required,
                &mut info,
            )
        };
        if ok == 0 {
            continue;
        }
        let wide: Vec<u16> = detail[4..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&ch| ch != 0)
            .collect();
        let path = String::from_utf16_lossy(&wide);
        if path.is_empty() {
            continue;
        }
        if let Some(disk) = device_number(&path)
            && disk.DeviceType == volume.DeviceType
            && disk.DeviceNumber == volume.DeviceNumber
        {
            return Some(info.DevInst);
        }
    }
    None
}

fn eject_drive(letter: char) -> Option<String> {
    if read_drive(letter).is_none() {
        return Some("Not a removable drive".to_string());
    }
    let Some(volume) = device_number(&format!(r"\\.\{letter}:")) else {
        return Some("Can't find the drive".to_string());
    };
    let Some(disk) = disk_of(volume) else {
        return Some("Can't find the device".to_string());
    };
    let mut device: u32 = 0;
    if unsafe { CM_Get_Parent(&mut device, disk, 0) } != CR_SUCCESS {
        return Some("Can't find the device".to_string());
    }
    for _attempt in 0..3 {
        let mut veto_type: PNP_VETO_TYPE = 0;
        let mut veto_name = vec![0u16; 260];
        let result = unsafe {
            CM_Request_Device_EjectW(
                device,
                &mut veto_type,
                veto_name.as_mut_ptr(),
                veto_name.len() as u32,
                0,
            )
        };
        if result == CR_SUCCESS && veto_type == 0 {
            return None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Some("It's still in use – close what's open on it".to_string())
}

#[derive(Default)]
pub struct WindowsRemovableDrivesPlatform {
    arrived_hub: EventHub<RemovableDrive>,
    removed_hub: EventHub<String>,
    slot: MsgRegSlot,
}

impl WindowsRemovableDrivesPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RemovableDrivesPlatform for WindowsRemovableDrivesPlatform {
    fn subscribe_arrived(&self, cb: Arc<dyn Fn(&RemovableDrive) + Send + Sync>) -> Subscription {
        self.arrived_hub.subscribe(cb)
    }

    fn subscribe_removed(&self, cb: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription {
        self.removed_hub
            .subscribe(Arc::new(move |s: &String| cb(s.as_str())))
    }

    fn start(&self) {
        let arrived = self.arrived_hub.clone();
        let removed = self.removed_hub.clone();
        self.slot.start(
            move || {
                register_drives(
                    Arc::new(move |drive| arrived.emit(drive)),
                    Arc::new(move |id_str| removed.emit(&id_str.to_string())),
                )
            },
            unregister_drives,
        );
    }

    fn stop(&self) {
        self.slot.stop(unregister_drives);
    }

    fn present(&self) -> Vec<RemovableDrive> {
        let mask = unsafe { GetLogicalDrives() };
        UsbDrives::letters(mask)
            .into_iter()
            .filter(|&letter| is_scannable_drive_letter(letter))
            .filter_map(read_drive)
            .map(|d| to_removable_drive(&d))
            .collect()
    }

    fn eject(&self, id: &str) -> Option<String> {
        let Some(letter) = parse_eject_id(id) else {
            return Some("Not a drive letter".to_string());
        };
        eject_drive(letter)
    }
}

impl Drop for WindowsRemovableDrivesPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn invalid_drive_ids_are_rejected_and_present_runs() {
        assert!(read_drive('1').is_none());
        let drives = WindowsRemovableDrivesPlatform::new();
        assert_eq!(drives.eject("E:"), Some("Not a drive letter".to_string()));
        assert_eq!(drives.eject(""), Some("Not a drive letter".to_string()));
        let _ = drives.present();
    }
}

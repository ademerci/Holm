//! HKCU CapabilityAccessManager ConsentStore reader, process-time stale verification,
//! and PE FileDescription name cache (`SensorRecord.cs`).

use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr;

use jiff::Timestamp;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    REG_NOTIFY_THREAD_AGNOSTIC, RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::logic::sensors::{
    SensorEntry, decode_reg_filetime, exe_name_from_desc, file_stem, filetime_to_timestamp,
    matches_recording,
};
use crate::win32::native::{file_description, from_wide_nul, process_path, to_wide};

const CONSENT_STORE_BASE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

pub struct RegKeyGuard(pub HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

unsafe impl Send for RegKeyGuard {}

pub fn open_consent_key(sensor_subkey: &str) -> Option<RegKeyGuard> {
    let path = to_wide(&format!(r"{CONSENT_STORE_BASE}\{sensor_subkey}"));
    let mut hkey: HKEY = ptr::null_mut();
    let err = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut hkey) };
    if err == 0 && !hkey.is_null() {
        Some(RegKeyGuard(hkey))
    } else {
        None
    }
}

pub fn arm_registry_watch(hkey: HKEY, event: HANDLE) -> bool {
    if hkey.is_null() || event.is_null() {
        return false;
    }
    let filter = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_THREAD_AGNOSTIC;
    unsafe { RegNotifyChangeKeyValue(hkey, 1, filter, event, 1) == 0 }
}

pub fn read_consent_store(hkey: HKEY) -> Vec<SensorEntry> {
    let mut entries = Vec::new();
    for name in enum_subkeys(hkey) {
        let wide_name = to_wide(&name);
        let mut sub: HKEY = ptr::null_mut();
        if unsafe { RegOpenKeyExW(hkey, wide_name.as_ptr(), 0, KEY_READ, &mut sub) } != 0
            || sub.is_null()
        {
            continue;
        }
        let sub_guard = RegKeyGuard(sub);

        if name.eq_ignore_ascii_case("NonPackaged") {
            for exe in enum_subkeys(sub_guard.0) {
                let wide_exe = to_wide(&exe);
                let mut app: HKEY = ptr::null_mut();
                if unsafe { RegOpenKeyExW(sub_guard.0, wide_exe.as_ptr(), 0, KEY_READ, &mut app) }
                    == 0
                    && !app.is_null()
                {
                    let app_guard = RegKeyGuard(app);
                    entries.push(SensorEntry::new(
                        exe,
                        true,
                        read_reg_time(app_guard.0, "LastUsedTimeStart"),
                        read_reg_time(app_guard.0, "LastUsedTimeStop"),
                    ));
                }
            }
        } else {
            entries.push(SensorEntry::new(
                name,
                false,
                read_reg_time(sub_guard.0, "LastUsedTimeStart"),
                read_reg_time(sub_guard.0, "LastUsedTimeStop"),
            ));
        }
    }
    entries
}

fn enum_subkeys(hkey: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = [0u16; 512];
    let mut index = 0u32;
    loop {
        let mut len = buf.len() as u32;
        let err = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                buf.as_mut_ptr(),
                &mut len,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if err == ERROR_NO_MORE_ITEMS || err != 0 {
            break;
        }
        out.push(from_wide_nul(&buf[..(len as usize).min(buf.len())]));
        index += 1;
    }
    out
}

fn read_reg_time(hkey: HKEY, value_name: &str) -> i64 {
    let wide = to_wide(value_name);
    let mut reg_type = 0u32;
    let mut bytes = [0u8; 16];
    let mut len = bytes.len() as u32;
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            wide.as_ptr(),
            ptr::null(),
            &mut reg_type,
            bytes.as_mut_ptr(),
            &mut len,
        )
    };
    if err != 0 {
        return 0;
    }
    let slice = &bytes[..(len as usize).min(bytes.len())];
    decode_reg_filetime(reg_type, slice)
}

/// Checks whether a `NonPackaged` desktop app is still running and started at or before `since`.
pub fn is_running(recorded_path: &str, since: Timestamp) -> bool {
    let target_stem = file_stem(recorded_path);
    if target_stem.is_empty() {
        return false;
    }

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap == INVALID_HANDLE_VALUE {
        return false;
    }

    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut found = false;

    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let exe_name = from_wide_nul(&entry.szExeFile);
            if file_stem(&exe_name).eq_ignore_ascii_case(target_stem)
                && entry.th32ProcessID != 0
                && let Some(started) = process_start_time(entry.th32ProcessID)
            {
                let full_path = process_path(entry.th32ProcessID);
                if matches_recording(recorded_path, since, &full_path, started) {
                    found = true;
                    break;
                }
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }

    unsafe {
        CloseHandle(snap);
    }
    found
}

fn process_start_time(pid: u32) -> Option<Timestamp> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut create: FILETIME = unsafe { zeroed() };
    let mut exit: FILETIME = unsafe { zeroed() };
    let mut kernel: FILETIME = unsafe { zeroed() };
    let mut user: FILETIME = unsafe { zeroed() };
    let ok = unsafe { GetProcessTimes(handle, &mut create, &mut exit, &mut kernel, &mut user) };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        return None;
    }
    let ft = ((create.dwHighDateTime as i64) << 32) | (create.dwLowDateTime as u32 as i64);
    filetime_to_timestamp(ft)
}

#[derive(Default)]
pub struct ExeNameCache {
    cache: HashMap<String, String>,
}

impl ExeNameCache {
    pub fn exe_name(&mut self, path: &str) -> String {
        let key = path.to_ascii_lowercase();
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let desc = file_description(path);
        let name = exe_name_from_desc(path, desc.as_deref());
        // Cache only non-known names (or all paths; cheap lookup).
        self.cache.insert(key, name.clone());
        name
    }
}

#![cfg(target_os = "windows")]

//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart management and
//! former-name (`WinNotch`) migration (`WindowsDevicePlatforms.cs`, `Settings.cs:316-346`).

use std::ptr;

use holm_core::settings::AppSettings;
use holm_platform::{AppCommand, AutostartPlatform};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, KEY_WRITE, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};

use crate::logic::autostart::{
    RUN_KEY, VALUE_NAME, can_change_autostart, format_run_command, is_run_entry_for_exe,
    take_over_plan,
};
use crate::win32::native::{from_wide_nul, to_wide};

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

fn open_run_key(sam: u32) -> Option<RegKey> {
    let subkey = to_wide(RUN_KEY);
    let mut hkey: HKEY = ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, sam, &mut hkey) };
    if status == ERROR_SUCCESS && !hkey.is_null() {
        Some(RegKey(hkey))
    } else {
        None
    }
}

fn create_run_key(sam: u32) -> Option<RegKey> {
    let subkey = to_wide(RUN_KEY);
    let mut hkey: HKEY = ptr::null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            sam,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        )
    };
    if status == ERROR_SUCCESS && !hkey.is_null() {
        Some(RegKey(hkey))
    } else {
        None
    }
}

fn query_reg_string(key: &RegKey, name: &str) -> Option<String> {
    let wname = to_wide(name);
    let mut val_type: REG_VALUE_TYPE = 0;
    let mut cb_data: u32 = 0;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            wname.as_ptr(),
            ptr::null(),
            &mut val_type,
            ptr::null_mut(),
            &mut cb_data,
        )
    };
    if status != ERROR_SUCCESS || cb_data == 0 || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
        return None;
    }
    let mut bytes = vec![0u8; cb_data as usize];
    let status2 = unsafe {
        RegQueryValueExW(
            key.0,
            wname.as_ptr(),
            ptr::null(),
            &mut val_type,
            bytes.as_mut_ptr(),
            &mut cb_data,
        )
    };
    if status2 != ERROR_SUCCESS {
        return None;
    }
    let used = (cb_data as usize).min(bytes.len());
    let wide: Vec<u16> = bytes[..used]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(from_wide_nul(&wide))
}

fn set_reg_string(key: &RegKey, name: &str, value: &str) {
    let wname = to_wide(name);
    let wval = to_wide(value);
    let byte_len = (wval.len() * 2) as u32;
    unsafe {
        RegSetValueExW(
            key.0,
            wname.as_ptr(),
            0,
            REG_SZ,
            wval.as_ptr().cast(),
            byte_len,
        );
    }
}

fn delete_reg_value(key: &RegKey, name: &str) {
    let wname = to_wide(name);
    unsafe {
        RegDeleteValueW(key.0, wname.as_ptr());
    }
}

#[derive(Debug, Default)]
pub struct WindowsAutostartPlatform;

impl WindowsAutostartPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl AutostartPlatform for WindowsAutostartPlatform {
    fn can_change(&self) -> bool {
        can_change_autostart(AppSettings::is_read_only())
    }

    fn is_enabled(&self) -> bool {
        let Some(key) = open_run_key(KEY_READ) else {
            return false;
        };
        let Some(cmd) = query_reg_string(&key, VALUE_NAME) else {
            return false;
        };
        let current = AppCommand::current();
        is_run_entry_for_exe(&cmd, current.first().map(String::as_str))
    }

    fn set(&self, enabled: bool) {
        if !self.can_change() {
            return;
        }
        let Some(key) = create_run_key(KEY_WRITE) else {
            return;
        };
        if enabled {
            if let Some(exe) = AppCommand::current().first().filter(|s| !s.is_empty()) {
                set_reg_string(&key, VALUE_NAME, &format_run_command(exe));
            }
        } else {
            delete_reg_value(&key, VALUE_NAME);
        }
    }
}

/// Replaces the `Run` key entry of the app's former name (`"WinNotch"`) with `"Holm"`
/// if `"WinNotch"` was enabled, so the app doesn't launch twice (`Autostart.TakeOver`).
pub fn autostart_take_over(former_name: &str) {
    let Some(key) = open_run_key(KEY_READ | KEY_SET_VALUE) else {
        return;
    };
    let has_former = query_reg_string(&key, former_name).is_some();
    let has_holm = query_reg_string(&key, VALUE_NAME).is_some();
    let plan = take_over_plan(has_former, has_holm);
    if plan.delete_former {
        delete_reg_value(&key, former_name);
    }
    if plan.write_holm
        && let Some(exe) = AppCommand::current().first().filter(|s| !s.is_empty())
    {
        set_reg_string(&key, VALUE_NAME, &format_run_command(exe));
    }
}

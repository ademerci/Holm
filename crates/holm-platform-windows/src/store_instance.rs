#![cfg(target_os = "windows")]

//! Microsoft Store MSIX instance detection in the current Windows session
//! (`WindowsStoreInstance.cs`).

use std::mem::size_of;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::logic::store::{STORE_PACKAGE_FAMILY, is_holm_process_name};
use crate::win32::native::{from_wide_nul, process_has_package_family};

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

/// Detects the Microsoft Store copy in the same user session so the portable build can
/// isolate its lock/data behavior cleanly (`WindowsStoreInstance.IsRunning`).
pub struct WindowsStoreInstance;

impl WindowsStoreInstance {
    pub fn is_running() -> bool {
        let current_pid = unsafe { GetCurrentProcessId() };
        let mut current_session: u32 = 0;
        if unsafe { ProcessIdToSessionId(current_pid, &mut current_session) } == 0 {
            return false;
        }

        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return false;
        }
        let _guard = HandleGuard(snap);

        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if unsafe { Process32FirstW(snap, &mut entry) } == 0 {
            return false;
        }

        loop {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != current_pid {
                let exe_name = from_wide_nul(&entry.szExeFile);
                if is_holm_process_name(&exe_name) {
                    let mut proc_session: u32 = 0;
                    if unsafe { ProcessIdToSessionId(pid, &mut proc_session) } != 0
                        && proc_session == current_session
                        && process_has_package_family(pid, STORE_PACKAGE_FAMILY)
                    {
                        return true;
                    }
                }
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
        false
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn store_instance_check_runs_without_panicking() {
        let _ = WindowsStoreInstance::is_running();
    }
}

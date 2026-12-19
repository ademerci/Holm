#![cfg(target_os = "windows")]

//! Windows shell operations: Downloads/Screenshots folders, `ShellExecuteW`,
//! Explorer `/select` & `shell:AppsFolder\`, and Storage Sense (`WindowsShellPlatform.cs`).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;

use holm_platform::ShellPlatform;
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, SW_SHOWNORMAL};

use crate::logic::shell::{
    apps_folder_uri, explorer_select_args, normalize_system_drive, resolve_explorer,
};
use crate::win32::native::{downloads_folder, from_wide_nul, screenshots_folder, to_wide};

fn explorer_exe() -> Result<PathBuf, &'static str> {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
    let dir = if len > 0 && (len as usize) < buf.len() {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    };
    resolve_explorer(&dir).map(PathBuf::from)
}

fn shell_execute(file: &str, params: Option<&str>) -> bool {
    unsafe {
        AllowSetForegroundWindow(u32::MAX);
    }
    let op = to_wide("open");
    let wfile = to_wide(file);
    let wparams = params.map(to_wide);
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            wfile.as_ptr(),
            wparams.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (res as isize) > 32
}

#[derive(Debug, Default)]
pub struct WindowsShellPlatform;

impl WindowsShellPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl ShellPlatform for WindowsShellPlatform {
    fn downloads_folder(&self) -> PathBuf {
        downloads_folder()
    }

    fn open(&self, path: &Path) {
        let s = path.to_string_lossy();
        let _ = shell_execute(&s, None);
    }

    fn open_app(&self, app_id: &str) -> bool {
        let Ok(exe) = explorer_exe() else {
            return false;
        };
        let uri = apps_folder_uri(app_id);
        shell_execute(&exe.to_string_lossy(), Some(&uri))
    }

    fn reveal(&self, path: &Path) {
        let Ok(exe) = explorer_exe() else {
            return;
        };
        unsafe {
            AllowSetForegroundWindow(u32::MAX);
        }
        let args = explorer_select_args(&path.to_string_lossy());
        let _ = Command::new(exe)
            .raw_arg(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    fn system_drive(&self) -> String {
        let mut buf = vec![0u16; 512];
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        let sys_dir = if len > 0 {
            Some(from_wide_nul(&buf[..(len as usize).min(buf.len())]))
        } else {
            None
        };
        normalize_system_drive(sys_dir.as_deref())
    }

    fn open_storage(&self) {
        self.open(Path::new("ms-settings:storagesense"));
    }

    fn screenshots_folder(&self) -> Option<PathBuf> {
        screenshots_folder()
    }

    fn is_screenshot(&self, _path: &Path) -> bool {
        true
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn shell_queries_system_drive_and_downloads() {
        let shell = WindowsShellPlatform::new();
        let drive = shell.system_drive();
        assert_eq!(drive.len(), 3);
        assert!(drive.ends_with(":\\"));
        assert!(!shell.downloads_folder().as_os_str().is_empty());
        assert!(shell.is_screenshot(Path::new("x.png")));
    }
}

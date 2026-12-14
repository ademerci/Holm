#![cfg(target_os = "windows")]

//! Windows shell operations: Downloads/Screenshots folders, `ShellExecuteW`,
//! Explorer `/select` & `shell:AppsFolder\`, and Storage Sense (`WindowsShellPlatform.cs`).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;
use std::time::Duration;

use holm_core::diag::Diag;
use holm_core::security::SecurityGuards;
use holm_platform::ShellPlatform;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW,
    FindNextChangeNotification,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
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

/// A change notification handle for one folder's file names.
struct FolderChanges(HANDLE);

// The handle is used by the one thread that owns the wait.
unsafe impl Send for FolderChanges {}

impl FolderChanges {
    fn wait(&self, timeout: Duration) -> bool {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        match unsafe { WaitForSingleObject(self.0, millis) } {
            WAIT_TIMEOUT => false,
            WAIT_OBJECT_0 if unsafe { FindNextChangeNotification(self.0) } != 0 => true,
            // The folder went away: read it on the timer, as without notifications.
            _ => {
                std::thread::sleep(timeout);
                true
            }
        }
    }
}

impl Drop for FolderChanges {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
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

    /// Opens only what [`SecurityGuards::try_normalize_open_target`] accepts; anything else is
    /// refused and noted in the diagnostics log without the path (the C# app throws there).
    fn open(&self, path: &Path) {
        let Some(safe_target) =
            SecurityGuards::try_normalize_open_target(Some(&path.to_string_lossy()))
        else {
            Diag::log("Refused to open unsafe target.");
            return;
        };
        let _ = shell_execute(&safe_target, None);
    }

    fn open_app(&self, app_id: &str) -> bool {
        if !SecurityGuards::is_safe_windows_app_id(Some(app_id)) {
            return false;
        }
        let Ok(exe) = explorer_exe() else {
            return false;
        };
        unsafe {
            AllowSetForegroundWindow(u32::MAX);
        }
        // One argument, quoted by the standard library: nothing in the id can add another.
        Command::new(exe)
            .arg(apps_folder_uri(app_id))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }

    fn reveal(&self, path: &Path) {
        let Some(safe_path) =
            SecurityGuards::try_normalize_reveal_path(Some(&path.to_string_lossy()))
        else {
            Diag::log("Refused to reveal unsafe path.");
            return;
        };
        let Ok(exe) = explorer_exe() else {
            return;
        };
        unsafe {
            AllowSetForegroundWindow(u32::MAX);
        }
        if safe_path.ends_with('\\') {
            // A drive root: quoted, its backslash would swallow the closing quote.
            let _ = Command::new(exe)
                .arg(&safe_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            return;
        }
        // Explorer wants exactly /select,"path" (quotes around the path only); safe_path has no
        // quotes, control chars, or trailing '\'.
        let args = explorer_select_args(&safe_path);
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

    fn folder_wait(&self, folder: &Path) -> Option<Box<dyn FnMut(Duration) -> bool + Send>> {
        let wide = to_wide(&folder.to_string_lossy());
        let handle =
            unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let changes = FolderChanges(handle);
        Some(Box::new(move |timeout| changes.wait(timeout)))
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

    #[test]
    fn shell_enforces_uri_app_id_and_reveal_guards() {
        // Refused before anything is launched.
        let shell = WindowsShellPlatform::new();
        assert!(!shell.open_app("evil /select,C:\\Windows\\System32\\calc.exe"));
        assert!(!shell.open_app("..\\cmd.exe"));
        assert!(!shell.open_app(""));
        shell.open(Path::new("ms-msdt:/id PCWDiagnostic"));
        shell.open(Path::new("file:///C:/Windows/win.ini"));
        shell.open(Path::new(r"\\evil.example\share\payload.exe"));
        shell.reveal(Path::new("C:\\Windows\\\" /c calc"));

        // The guards `open` and `reveal` ask.
        for target in [
            "ms-msdt:/id PCWDiagnostic",
            "file:///C:/Windows/win.ini",
            r"\\evil.example\share\payload.exe",
        ] {
            assert_eq!(SecurityGuards::try_normalize_open_target(Some(target)), None, "{target}");
        }
        assert_eq!(
            SecurityGuards::try_normalize_reveal_path(Some("C:\\Windows\\\" /c calc")),
            None
        );
        assert_eq!(
            SecurityGuards::try_normalize_open_target(Some("ms-settings:storagesense")).as_deref(),
            Some("ms-settings:storagesense")
        );
    }
}

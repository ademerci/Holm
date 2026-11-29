//! Low-level Win32 process, window, monitor, version-info, and known-folder helpers (`Native.cs`).

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, FALSE, HANDLE, HWND, LPARAM, MAX_PATH, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_LIMITED_INFORMATION, ProcessPowerThrottling, QueryFullProcessImageNameW,
    SetProcessInformation, TerminateProcess,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_Screenshots, SHGetKnownFolderPath,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
};

use crate::logic::clipboard::{PidNameCache, exe_stem};
use crate::logic::foreground::rects_intersect;
use crate::logic::store::matches_store_package_family;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorScreen {
    pub handle: isize,
    pub device: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub primary: bool,
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn from_wide_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub const fn guid_to_core(g: windows_sys::core::GUID) -> windows_core::GUID {
    windows_core::GUID {
        data1: g.data1,
        data2: g.data2,
        data3: g.data3,
        data4: g.data4,
    }
}

pub const fn guid_from_core(g: windows_core::GUID) -> windows_sys::core::GUID {
    windows_sys::core::GUID {
        data1: g.data1,
        data2: g.data2,
        data3: g.data3,
        data4: g.data4,
    }
}

/// Checks whether another visible, non-cloaked, foreign-process window lies above `hwnd` and
/// intersects its bounding rectangle (`Native.IsCovered`).
pub fn is_covered(hwnd: HWND) -> bool {
    let mut mine = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(hwnd, &mut mine) } == 0 {
        return true;
    }
    let own_pid = unsafe { GetCurrentProcessId() };
    let mine_tuple = (mine.left, mine.top, mine.right, mine.bottom);
    let mut above = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
    let mut looked = 0usize;
    while !above.is_null() && looked < 1000 {
        looked += 1;
        if unsafe { IsWindowVisible(above) } != 0 {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { GetWindowRect(above, &mut r) } != 0
                && rects_intersect((r.left, r.top, r.right, r.bottom), mine_tuple)
            {
                let mut pid = 0u32;
                let tid = unsafe { GetWindowThreadProcessId(above, &mut pid) };
                if tid != 0 && pid == own_pid {
                    above = unsafe { GetWindow(above, GW_HWNDPREV) };
                    continue;
                }
                let mut cloaked: i32 = 0;
                let hr = unsafe {
                    DwmGetWindowAttribute(
                        above,
                        DWMWA_CLOAKED as u32,
                        (&mut cloaked as *mut i32).cast::<c_void>(),
                        size_of::<i32>() as u32,
                    )
                };
                if hr == 0 && cloaked != 0 {
                    above = unsafe { GetWindow(above, GW_HWNDPREV) };
                    continue;
                }
                return true;
            }
        }
        above = unsafe { GetWindow(above, GW_HWNDPREV) };
    }
    false
}

/// Enumerates all connected displays sorted left-to-right, then top-to-bottom.
pub fn screens() -> Vec<MonitorScreen> {
    unsafe extern "system" fn enum_proc(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let out = unsafe { &mut *(data as *mut Vec<MonitorScreen>) };
        let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()) } != 0 {
            out.push(MonitorScreen {
                handle: monitor as isize,
                device: from_wide_nul(&info.szDevice),
                left: info.monitorInfo.rcMonitor.left,
                top: info.monitorInfo.rcMonitor.top,
                right: info.monitorInfo.rcMonitor.right,
                bottom: info.monitorInfo.rcMonitor.bottom,
                primary: (info.monitorInfo.dwFlags & 1) != 0,
            });
        }
        1
    }

    let mut list: Vec<MonitorScreen> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(enum_proc),
            (&mut list as *mut Vec<MonitorScreen>) as LPARAM,
        );
    }
    list.sort_by(|a, b| a.left.cmp(&b.left).then_with(|| a.top.cmp(&b.top)));
    list
}

/// Checks whether `pid` has the exact MSIX `family` name (`Native.ProcessHasPackageFamily`).
pub fn process_has_package_family(pid: u32, family: &str) -> bool {
    let handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    if handle.is_null() {
        return false;
    }
    let mut buf = vec![0u16; family.encode_utf16().count() + 16];
    let mut len = buf.len() as u32;
    let err = unsafe { GetPackageFamilyName(handle, &mut len, buf.as_mut_ptr()) };
    unsafe {
        CloseHandle(handle);
    }
    if err != 0 || len == 0 {
        return false;
    }
    let actual = from_wide_nul(&buf[..(len as usize).min(buf.len())]);
    actual.eq_ignore_ascii_case(family)
        && matches_store_package_family(&actual) == matches_store_package_family(family)
}

pub fn process_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    if handle.is_null() {
        return String::new();
    }
    let mut buf = vec![0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) };
    unsafe {
        CloseHandle(handle);
    }
    if ok != 0 {
        String::from_utf16_lossy(&buf[..size as usize])
    } else {
        String::new()
    }
}

pub fn process_path_of(hwnd: HWND) -> Option<String> {
    if hwnd.is_null() {
        return None;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if tid == 0 || pid == 0 {
        return None;
    }
    let path = process_path(pid);
    if path.is_empty() { None } else { Some(path) }
}

pub fn process_name_of(hwnd: HWND, cache: &mut PidNameCache) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if tid == 0 || pid == 0 {
        return String::new();
    }
    if let Some(cached) = cache.lookup(pid) {
        return cached.to_string();
    }
    let path = process_path(pid);
    let stem = exe_stem(&path).to_string();
    cache.insert(pid, stem.clone());
    stem
}

pub fn mouse_button_down() -> bool {
    unsafe { GetAsyncKeyState(0x01) < 0 || GetAsyncKeyState(0x02) < 0 }
}

/// Windows display name (`GetUserNameExW(NameDisplay)`), falling back to `%USERNAME%`,
/// trimmed and capped at 40 characters (`Native.DisplayName`).
pub fn display_name() -> String {
    static CACHED: OnceLock<String> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut buf = vec![0u16; 256];
            let mut size = buf.len() as u32;
            let ok = unsafe { GetUserNameExW(NameDisplay, buf.as_mut_ptr(), &mut size) };
            let mut name = if ok != 0 && size > 0 {
                from_wide_nul(&buf[..(size as usize).min(buf.len())])
                    .trim()
                    .to_string()
            } else {
                String::new()
            };
            if name.is_empty() {
                name = std::env::var("USERNAME").unwrap_or_default();
            }
            name.chars().take(40).collect()
        })
        .clone()
}

pub fn downloads_folder() -> PathBuf {
    let mut ptr_path: *mut u16 = ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, 0, ptr::null_mut(), &mut ptr_path) };
    if hr == 0 && !ptr_path.is_null() {
        let s = unsafe { wide_ptr_to_string(ptr_path) };
        unsafe {
            CoTaskMemFree(ptr_path.cast());
        }
        if !s.is_empty() {
            return PathBuf::from(s);
        }
    }
    std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("Downloads"))
}

pub fn screenshots_folder() -> Option<PathBuf> {
    let mut ptr_path: *mut u16 = ptr::null_mut();
    let hr =
        unsafe { SHGetKnownFolderPath(&FOLDERID_Screenshots, 0, ptr::null_mut(), &mut ptr_path) };
    if hr == 0 && !ptr_path.is_null() {
        let s = unsafe { wide_ptr_to_string(ptr_path) };
        unsafe {
            CoTaskMemFree(ptr_path.cast());
        }
        if !s.is_empty() {
            return Some(PathBuf::from(s));
        }
    }
    None
}

unsafe fn wide_ptr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while len < MAX_PATH as usize * 8 {
        if unsafe { *p.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    let slice = unsafe { std::slice::from_raw_parts(p, len) };
    String::from_utf16_lossy(slice)
}

/// Reads `FileDescription` from an executable's PE version resource (`GetFileVersionInfoW`).
pub fn file_description(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let wide = to_wide(path);
    let mut dummy = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut dummy) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, buf.as_mut_ptr().cast()) } == 0 {
        return None;
    }

    let trans_sub = to_wide(r"\VarFileInfo\Translation");
    let mut trans_ptr: *mut c_void = ptr::null_mut();
    let mut trans_len = 0u32;
    let (lang, cp) = if unsafe {
        VerQueryValueW(
            buf.as_ptr().cast(),
            trans_sub.as_ptr(),
            &mut trans_ptr,
            &mut trans_len,
        )
    } != 0
        && !trans_ptr.is_null()
        && trans_len >= 4
    {
        let words = unsafe { std::slice::from_raw_parts(trans_ptr.cast::<u16>(), 2) };
        (words[0], words[1])
    } else {
        (0x0409, 0x04B0)
    };

    let sub = to_wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription"));
    let mut val_ptr: *mut c_void = ptr::null_mut();
    let mut val_len = 0u32;
    if unsafe {
        VerQueryValueW(
            buf.as_ptr().cast(),
            sub.as_ptr(),
            &mut val_ptr,
            &mut val_len,
        )
    } != 0
        && !val_ptr.is_null()
        && val_len > 0
    {
        let slice = unsafe { std::slice::from_raw_parts(val_ptr.cast::<u16>(), val_len as usize) };
        let desc = from_wide_nul(slice).trim().to_string();
        if !desc.is_empty() {
            return Some(desc);
        }
    }
    None
}

/// Windows 11 Efficiency Mode (EcoQoS) via `SetProcessInformation(ProcessPowerThrottling)`.
pub fn enable_eco_qos() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: 1,
        ControlMask: 1,
        StateMask: 1,
    };
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

pub fn trim_working_set() {
    unsafe {
        K32EmptyWorkingSet(GetCurrentProcess());
    }
}

pub fn end_current_process(exit_code: u32) -> ! {
    unsafe {
        TerminateProcess(GetCurrentProcess(), exit_code);
    }
    std::process::exit(exit_code as i32)
}

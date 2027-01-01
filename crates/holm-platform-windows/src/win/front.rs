//! Screens, the front window and reduced motion (C.3). Each returns raw values through `crate::pure`.

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::SHQueryUserNotificationState;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsZoomed,
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use holm_platform::{PlatformEvent, Rect, ScreenId};

use crate::pure::front::{self, Names};
use crate::pure::screens::{self, Screen};

fn rect(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

fn text(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

/// `SPI_GETCLIENTAREAANIMATION`; `None` if the call fails.
pub fn animations_on() -> Option<bool> {
    let mut on = BOOL(1);
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    Some(on.as_bool())
}

/// (GDI device name, monitor friendly name) of every active display path; `None` if the query fails.
fn friendly_names() -> Option<Vec<(String, String)>> {
    let (mut np, mut nm) = (0u32, 0u32);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).0 != 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            None,
        )
        .0 != 0
        {
            return None;
        }
        let mut out = Vec::new();
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = p.targetInfo.adapterId;
            tgt.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) == 0
                && DisplayConfigGetDeviceInfo(&mut tgt.header) == 0
            {
                out.push((
                    text(&src.viewGdiDeviceName),
                    text(&tgt.monitorFriendlyDeviceName),
                ));
            }
        }
        Some(out)
    }
}

unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(h) };
    BOOL(1)
}

fn info(h: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(h, &mut i as *mut _ as *mut MONITORINFO) }
        .ok()
        .ok()?;
    Some(i)
}

/// Every monitor (C.3): device name as id, friendly name, full and work rectangle, primary flag, scaling, refresh.
pub fn screens() -> Vec<Screen> {
    let mut list: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    let names = friendly_names();
    list.into_iter()
        .filter_map(|h| {
            let i = info(h)?;
            let device = text(&i.szDevice);
            let friendly = names.as_ref().map(|n| {
                n.iter()
                    .find(|(d, _)| *d == device)
                    .map_or("", |(_, f)| f.as_str())
            });
            let (mut dx, mut dy) = (96u32, 96u32);
            let scale = match unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } {
                Ok(()) => dx as f32 / 96.0,
                Err(_) => 1.0,
            };
            let mut dm = DEVMODEW {
                dmSize: size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            let wide: Vec<u16> = device.encode_utf16().chain(Some(0)).collect();
            let hz = if unsafe {
                EnumDisplaySettingsW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm)
            }
            .as_bool()
            {
                dm.dmDisplayFrequency
            } else {
                0
            };
            Some(Screen {
                name: screens::screen_name(&device, friendly),
                id: ScreenId(device),
                rect: rect(i.monitorInfo.rcMonitor),
                work: rect(i.monitorInfo.rcWork),
                primary: i.monitorInfo.dwFlags & 1 != 0,
                scale,
                refresh_mhz: screens::refresh(hz),
            })
        })
        .collect()
}

fn monitor_rect(h: HMONITOR) -> Option<Rect> {
    info(h).map(|i| rect(i.monitorInfo.rcMonitor))
}

/// Image path and creation time of a process; `None` when it cannot be opened.
fn process(pid: u32) -> Option<(u64, Option<String>)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let created = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u)
            .ok()
            .map_or(0, |_| {
                (c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64
            });
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let path =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .ok()
                .map(|_| String::from_utf16_lossy(&buf[..len as usize]));
        let _ = CloseHandle(h);
        Some((created, path))
    }
}

/// The `FrontWindow` answer of `CheckFront` (C.3). `notch` is the notch window once `attach` exists; without it the
/// primary monitor stands for the notch's and the notch counts as covered (its rectangle cannot be read).
pub fn front_window(notch: Option<HWND>, names: &mut Names) -> PlatformEvent {
    unsafe {
        let fg = GetForegroundWindow();
        let notch_mon = match notch {
            Some(n) => MonitorFromWindow(n, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        };
        if fg.0.is_null() {
            return PlatformEvent::FrontWindow {
                fullscreen: false,
                covers_notch: front::covered(None, []),
                program: String::new(),
                maximized: false,
                on_notch_display: false,
            };
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let program = match process(pid) {
            Some((created, path)) => names.get(pid, created, || path),
            None => String::new(),
        };
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let same = fg_mon == notch_mon;
        let mut wr = RECT::default();
        let window = GetWindowRect(fg, &mut wr).ok().map(|_| rect(wr));
        let shell = SHQueryUserNotificationState().ok().map(|q| q.0);
        let fullscreen = match (window, monitor_rect(notch_mon)) {
            (Some(w), Some(m)) => front::fullscreen(shell, &program, w, m, same),
            _ => false,
        };
        PlatformEvent::FrontWindow {
            fullscreen,
            // shortcut: no notch handle until `attach` (C.2) is built, so no cover walk; upgrade with C.2.
            covers_notch: front::covered(None, []),
            program,
            maximized: IsZoomed(fg).as_bool(),
            on_notch_display: same,
        }
    }
}

unsafe extern "system" fn collect_window(h: HWND, list: LPARAM) -> BOOL {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, IsWindowVisible, WS_EX_TOOLWINDOW,
    };
    unsafe {
        let tool = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() && !tool {
            (*(list.0 as *mut Vec<HWND>)).push(h);
        }
    }
    BOOL(1)
}

/// Visible top-level windows without owner and without `WS_EX_TOOLWINDOW`, in z-order, with their program name (C.8).
pub fn top_windows() -> Vec<(HWND, String)> {
    let mut hs: Vec<HWND> = Vec::new();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
            Some(collect_window),
            LPARAM(&mut hs as *mut _ as isize),
        );
    }
    hs.into_iter()
        .filter_map(|h| {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            let path = process(pid)?.1?;
            Some((h, front::program_name(&path)))
        })
        .collect()
}

/// Restored if minimised, then `SetForegroundWindow`.
pub fn bring_to_front(h: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

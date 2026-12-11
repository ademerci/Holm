#![cfg(target_os = "windows")]

//! Foreground window inspection (monitor match, fullscreen state, process name, maximized)
//! and `EVENT_SYSTEM_FOREGROUND` hook forwarding (`WindowsForegroundPlatform.cs`).

use std::sync::Arc;

use holm_platform::{ForegroundPlatform, ForegroundWindow};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow,
};
use windows_sys::Win32::UI::Shell::{QUERY_USER_NOTIFICATION_STATE, SHQueryUserNotificationState};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, IsZoomed};

use crate::logic::clipboard::PidNameCache;
use crate::logic::foreground::{is_fullscreen_cover, monitor_center_point};
use crate::win32::msg_loop::watch_foreground;
use crate::win32::native::process_name_of;

#[derive(Debug, Default)]
pub struct WindowsForegroundPlatform;

impl WindowsForegroundPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl ForegroundPlatform for WindowsForegroundPlatform {
    fn read(&self, x: i32, y: i32, width: i32, height: i32) -> ForegroundWindow {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return ForegroundWindow::default();
        }
        let (cx, cy) = monitor_center_point(x, y, width, height);
        let on_ours = unsafe {
            MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST)
                == MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONEAREST)
        };
        if !on_ours {
            return ForegroundWindow::default();
        }
        let mut cache = PidNameCache::new();
        let process_name = process_name_of(fg, &mut cache);
        let mut rect = RECT::default();
        let window_rect = if unsafe { GetWindowRect(fg, &mut rect) } != 0 {
            Some((rect.left, rect.top, rect.right, rect.bottom))
        } else {
            None
        };
        let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
        let fullscreen = unsafe { SHQueryUserNotificationState(&mut state) } == 0
            && is_fullscreen_cover(state, &process_name, window_rect, x, y, width, height);
        let maximized = unsafe { IsZoomed(fg) } != 0;
        ForegroundWindow {
            fullscreen,
            process_name,
            maximized,
        }
    }

    fn watch_changes(&self, changed: Arc<dyn Fn() + Send + Sync>) {
        watch_foreground(changed);
    }
}

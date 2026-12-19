#![cfg(target_os = "windows")]

//! Win32 overlay window attributes, click-through hit regions, keyboard focus handoff,
//! high-resolution animation timer lease, and working-set trimming (`WindowsNotchWindowPlatform.cs`).

use holm_platform::{AnimationTimingLease, HitRect, NativeWindow, NotchWindowPlatform};
use windows_sys::Win32::Foundation::{HWND, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
};

use crate::logic::window::{
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, round_rect_diameter, toggle_noactivate_exstyle,
};
use crate::win32::native::{is_covered, trim_working_set};

#[inline]
fn win32_hwnd(window: NativeWindow) -> Option<HWND> {
    match window {
        NativeWindow::Win32 { hwnd, .. } => Some(hwnd.get() as HWND),
        _ => None,
    }
}

/// RAII lease acquiring 1 ms multimedia timer resolution (`timeBeginPeriod(1)`),
/// restoring normal resolution via `timeEndPeriod(1)` on drop.
#[derive(Debug)]
pub struct WindowsAnimationTimingLease;

impl AnimationTimingLease for WindowsAnimationTimingLease {}

impl Drop for WindowsAnimationTimingLease {
    fn drop(&mut self) {
        unsafe {
            timeEndPeriod(1);
        }
    }
}

#[derive(Debug, Default)]
pub struct WindowsNotchWindowPlatform;

impl WindowsNotchWindowPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl NotchWindowPlatform for WindowsNotchWindowPlatform {
    fn make_overlay(&self, window: NativeWindow) {
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            );
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn set_hit_region(&self, window: NativeWindow, x: i32, y: i32, width: i32, height: i32) {
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        unsafe {
            let region = CreateRectRgn(x, y, x + width, y + height);
            if region.is_null() {
                return;
            }
            // The window owns the region once SetWindowRgn succeeds; only a failed call leaves it to us.
            if SetWindowRgn(hwnd, region, TRUE) == 0 {
                DeleteObject(region);
            }
        }
    }

    fn set_hit_regions(&self, window: NativeWindow, rects: &[HitRect]) {
        if rects.is_empty() {
            return;
        }
        if rects.len() == 1 {
            self.set_hit_region(
                window,
                rects[0].x,
                rects[0].y,
                rects[0].width,
                rects[0].height,
            );
            return;
        }
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        unsafe {
            let combined = CreateRectRgn(
                rects[0].x,
                rects[0].y,
                rects[0].x + rects[0].width,
                rects[0].y + rects[0].height,
            );
            if combined.is_null() {
                return;
            }
            for r in &rects[1..] {
                let next = CreateRectRgn(r.x, r.y, r.x + r.width, r.y + r.height);
                if !next.is_null() {
                    CombineRgn(combined, combined, next, RGN_OR);
                    DeleteObject(next);
                }
            }
            if SetWindowRgn(hwnd, combined, TRUE) == 0 {
                DeleteObject(combined);
            }
        }
    }

    fn set_rounded_window_region(&self, window: NativeWindow, radius: i32) {
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return;
        }
        let diameter = round_rect_diameter(width, height, radius);
        unsafe {
            let region = CreateRoundRectRgn(0, 0, width, height, diameter, diameter);
            if !region.is_null() && SetWindowRgn(hwnd, region, TRUE) == 0 {
                DeleteObject(region);
            }
        }
    }

    fn set_keyboard(&self, window: NativeWindow, take: bool) {
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = toggle_noactivate_exstyle(style, take);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            if take {
                SetForegroundWindow(hwnd);
            }
        }
    }

    fn keep_on_top(&self, window: NativeWindow) {
        let Some(hwnd) = win32_hwnd(window) else {
            return;
        };
        if is_covered(hwnd) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    fn begin_animation_timing(&self) -> Option<Box<dyn AnimationTimingLease>> {
        if unsafe { timeBeginPeriod(1) } == 0 {
            Some(Box::new(WindowsAnimationTimingLease))
        } else {
            None
        }
    }

    fn trim_memory(&self) {
        trim_working_set();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn headless_window_ops_are_safe_noops_and_timer_lease_drops() {
        let win = WindowsNotchWindowPlatform::new();
        win.make_overlay(NativeWindow::Headless);
        win.set_hit_region(NativeWindow::Headless, 0, 0, 100, 40);
        win.set_hit_regions(NativeWindow::Headless, &[HitRect::new(0, 0, 50, 20)]);
        win.set_rounded_window_region(NativeWindow::Headless, 12);
        win.set_keyboard(NativeWindow::Headless, true);
        win.keep_on_top(NativeWindow::Headless);
        drop(win.begin_animation_timing());
        win.trim_memory();
    }
}

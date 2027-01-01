#![cfg(target_os = "windows")]

//! GDI screen-region grabber for streaming and `SetWindowDisplayAffinity` capture exclusion
//! (`WindowsScreenGrabber.cs`).

use std::mem::size_of;
use std::ptr;

use holm_platform::{NativeWindow, ScreenGrabber, ScreenImage};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, HBITMAP, HDC, ReleaseDC,
    SRCCOPY, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, ICONINFO,
    SetWindowDisplayAffinity,
};

use crate::logic::window::{WDA_EXCLUDEFROMCAPTURE, WDA_NONE, pointer_draw_params};

pub struct WindowsScreenGrabber {
    x: i32,
    y: i32,
    area_width: i32,
    area_height: i32,
    width: i32,
    height: i32,
    memory: HDC,
    bitmap: HBITMAP,
}

unsafe impl Send for WindowsScreenGrabber {}
unsafe impl Sync for WindowsScreenGrabber {}

impl WindowsScreenGrabber {
    pub fn new(
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Self> {
        let area_width = area_width.max(1);
        let area_height = area_height.max(1);
        let width = width.max(1);
        let height = height.max(1);

        Some(Self {
            x,
            y,
            area_width,
            area_height,
            width,
            height,
            memory: ptr::null_mut(),
            bitmap: ptr::null_mut(),
        })
    }

    fn draw_pointer(&self, scale: f64) {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetCursorInfo(&mut info) } == 0
            || (info.flags & CURSOR_SHOWING) == 0
            || info.hCursor.is_null()
        {
            return;
        }

        let mut hot_x = 0i32;
        let mut hot_y = 0i32;
        let mut icon = ICONINFO::default();
        if unsafe { GetIconInfo(info.hCursor, &mut icon) } != 0 {
            hot_x = icon.xHotspot as i32;
            hot_y = icon.yHotspot as i32;
            if !icon.hbmMask.is_null() {
                unsafe {
                    DeleteObject(icon.hbmMask);
                }
            }
            if !icon.hbmColor.is_null() {
                unsafe {
                    DeleteObject(icon.hbmColor);
                }
            }
        }

        let (draw_x, draw_y, size) = pointer_draw_params(
            info.ptScreenPos.x,
            info.ptScreenPos.y,
            self.x,
            self.y,
            hot_x,
            hot_y,
            scale,
        );
        unsafe {
            DrawIconEx(
                self.memory,
                draw_x,
                draw_y,
                info.hCursor,
                size,
                size,
                0,
                ptr::null_mut(),
                DI_NORMAL,
            );
        }
    }

    /// Excludes a Win32 window from screen captures (`WDA_EXCLUDEFROMCAPTURE`) or restores it.
    pub fn hide_from_capture(window: NativeWindow, hide: bool) -> bool {
        let NativeWindow::Win32 { hwnd, .. } = window else {
            return false;
        };
        let affinity = if hide {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        unsafe { SetWindowDisplayAffinity(hwnd.get() as HWND, affinity) != 0 }
    }
}

impl ScreenGrabber for WindowsScreenGrabber {
    fn grab(&mut self) -> Option<ScreenImage> {
        struct ScreenDcGuard(HDC);
        impl Drop for ScreenDcGuard {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        ReleaseDC(ptr::null_mut(), self.0);
                    }
                }
            }
        }

        // Acquire and release the display DC on the capture thread (GetDC/ReleaseDC are thread-affine).
        let screen = ScreenDcGuard(unsafe { GetDC(ptr::null_mut()) });
        if screen.0.is_null() {
            return None;
        }

        if self.memory.is_null() {
            let memory = unsafe { CreateCompatibleDC(screen.0) };
            if memory.is_null() {
                return None;
            }
            let bitmap = unsafe { CreateCompatibleBitmap(screen.0, self.width, self.height) };
            if bitmap.is_null() {
                unsafe {
                    DeleteDC(memory);
                }
                return None;
            }
            unsafe {
                SetStretchBltMode(memory, HALFTONE);
                SetBrushOrgEx(memory, 0, 0, ptr::null_mut());
            }
            self.memory = memory;
            self.bitmap = bitmap;
        }

        let old = unsafe { SelectObject(self.memory, self.bitmap) };
        let mut ok = unsafe {
            StretchBlt(
                self.memory,
                0,
                0,
                self.width,
                self.height,
                screen.0,
                self.x,
                self.y,
                self.area_width,
                self.area_height,
                SRCCOPY | CAPTUREBLT,
            )
        };
        if ok == 0 {
            ok = unsafe {
                StretchBlt(
                    self.memory,
                    0,
                    0,
                    self.width,
                    self.height,
                    screen.0,
                    self.x,
                    self.y,
                    self.area_width,
                    self.area_height,
                    SRCCOPY,
                )
            };
        }
        if ok != 0 {
            self.draw_pointer(f64::from(self.width) / f64::from(self.area_width));
        }
        unsafe {
            SelectObject(self.memory, old);
        }
        if ok == 0 {
            return None;
        }

        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = self.width;
        bmi.bmiHeader.biHeight = -self.height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let len = (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(4)?;
        let mut pixels = vec![0u8; len];
        let lines = unsafe {
            GetDIBits(
                screen.0,
                self.bitmap,
                0,
                self.height as u32,
                pixels.as_mut_ptr().cast(),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }
        for chunk in pixels.as_chunks_mut::<4>().0 {
            chunk[3] = 0xFF;
        }
        Some(ScreenImage {
            width: self.width,
            height: self.height,
            bgra: pixels,
        })
    }
}

impl Drop for WindowsScreenGrabber {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
                self.bitmap = ptr::null_mut();
            }
            if !self.memory.is_null() {
                DeleteDC(self.memory);
                self.memory = ptr::null_mut();
            }
        }
    }
}

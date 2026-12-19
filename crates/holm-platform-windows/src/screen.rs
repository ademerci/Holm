#![cfg(target_os = "windows")]

//! Windows GDI screen pixel capture, Windows.Media.Ocr text reading, stream grabber factory, and
//! capture exclusion (`WindowsScreenPlatform.cs`).

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::ptr;

use holm_platform::{BoxFuture, NativeWindow, ScreenGrabber, ScreenImage, ScreenPlatform};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};

use crate::screen_grabber::WindowsScreenGrabber;
use crate::win32::async_bridge::spawn_mta_future;
use crate::win32::screen_text;

#[derive(Debug, Default)]
pub struct WindowsScreenPlatform;

impl WindowsScreenPlatform {
    pub fn new() -> Self {
        Self
    }

    fn capture_sync(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenImage> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;

        let screen = unsafe { GetDC(ptr::null_mut()) };
        if screen.is_null() {
            return None;
        }
        let memory = unsafe { CreateCompatibleDC(screen) };
        if memory.is_null() {
            unsafe {
                ReleaseDC(ptr::null_mut(), screen);
            }
            return None;
        }

        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;

        let mut bits: *mut c_void = ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0)
        };
        if bitmap.is_null() || bits.is_null() {
            if !bitmap.is_null() {
                unsafe {
                    DeleteObject(bitmap);
                }
            }
            unsafe {
                DeleteDC(memory);
                ReleaseDC(ptr::null_mut(), screen);
            }
            return None;
        }

        let old = unsafe { SelectObject(memory, bitmap) };
        let ok = unsafe {
            BitBlt(
                memory,
                0,
                0,
                width,
                height,
                screen,
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            )
        };
        let mut bgra = if ok != 0 {
            unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), byte_len) }.to_vec()
        } else {
            Vec::new()
        };

        unsafe {
            SelectObject(memory, old);
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(ptr::null_mut(), screen);
        }

        if ok == 0 {
            return None;
        }
        for chunk in bgra.as_chunks_mut::<4>().0 {
            chunk[3] = 0xFF;
        }
        Some(ScreenImage {
            width,
            height,
            bgra,
        })
    }
}

impl ScreenPlatform for WindowsScreenPlatform {
    fn capture_async(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> BoxFuture<'_, Option<ScreenImage>> {
        if width <= 0 || height <= 0 {
            return Box::pin(std::future::ready(None));
        }
        spawn_mta_future(move || Self::capture_sync(x, y, width, height))
    }

    fn can_read_text(&self) -> bool {
        screen_text::is_available()
    }

    fn read_text_async(&self, path: &Path) -> BoxFuture<'_, Option<String>> {
        let path_buf = path.to_path_buf();
        spawn_mta_future(move || screen_text::read_text(&path_buf))
    }

    fn open_grabber(
        &self,
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        WindowsScreenGrabber::new(x, y, area_width, area_height, width, height)
            .map(|g| Box::new(g) as Box<dyn ScreenGrabber>)
    }

    fn hide_from_capture(&self, window: NativeWindow, hide: bool) -> bool {
        WindowsScreenGrabber::hide_from_capture(window, hide)
    }
}

//! Screen pictures (C.13, WIN-026): `GrabScreen` and `grab_frame` by GDI. Every handle is released in reverse order on
//! every path (T26).

use holm_platform::{Picture, Rect};
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetSystemMetrics, SM_CXCURSOR,
};
use windows::core::BOOL;

use crate::pure::screens::{frame_size, opaque, pointer_size};

/// (device name, box in desktop px, scale) of every screen.
pub fn screens() -> Vec<(String, Rect, f32)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lp.0 as *mut Vec<(String, Rect, f32)>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(32);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
            out.push((
                String::from_utf16_lossy(&info.szDevice[..end]),
                Rect {
                    x: r.left,
                    y: r.top,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                },
                dx as f32 / 96.0,
            ));
        }
        true.into()
    }
    let mut out: Vec<(String, Rect, f32)> = Vec::new();
    let _ =
        unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// The whole box at full size (`frame` false), or scaled to a frame with the pointer drawn (`frame` true).
pub fn grab(r: Rect, frame: bool) -> Option<Picture> {
    if r.width <= 0 || r.height <= 0 {
        return None;
    }
    let (w, h) = if frame {
        frame_size(r.width as u32, r.height as u32)
    } else {
        (r.width as u32, r.height as u32)
    };
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let out = with_dc(screen, r, w, h, frame);
        ReleaseDC(None, screen);
        out
    }
}

unsafe fn with_dc(screen: HDC, r: Rect, w: u32, h: u32, frame: bool) -> Option<Picture> {
    let mem = unsafe { CreateCompatibleDC(Some(screen)) };
    if mem.is_invalid() {
        return None;
    }
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let out = match unsafe { CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0) }
    {
        Ok(bmp) => {
            let old = unsafe { SelectObject(mem, bmp.into()) };
            let ok = unsafe { copy(mem, screen, r, w, h, frame) };
            let pic = ok.then(|| {
                let n = (w * h * 4) as usize;
                // SAFETY: the DIB section holds w*h 32-bit pixels while `bmp` lives.
                let mut bgra = unsafe { std::slice::from_raw_parts(bits as *const u8, n) }.to_vec();
                opaque(&mut bgra);
                Picture {
                    width: w,
                    height: h,
                    bgra,
                }
            });
            unsafe {
                SelectObject(mem, old);
                let _ = DeleteObject(bmp.into());
            }
            pic
        }
        Err(_) => None,
    };
    let _ = unsafe { DeleteDC(mem) };
    out
}

unsafe fn copy(mem: HDC, screen: HDC, r: Rect, w: u32, h: u32, frame: bool) -> bool {
    if !frame {
        let blt = |rop| {
            unsafe { BitBlt(mem, 0, 0, w as i32, h as i32, Some(screen), r.x, r.y, rop) }.is_ok()
        };
        return blt(SRCCOPY | CAPTUREBLT) || blt(SRCCOPY);
    }
    unsafe {
        SetStretchBltMode(mem, HALFTONE);
        let _ = SetBrushOrgEx(mem, 0, 0, None);
    }
    let stretch = |rop| {
        unsafe {
            StretchBlt(
                mem,
                0,
                0,
                w as i32,
                h as i32,
                Some(screen),
                r.x,
                r.y,
                r.width,
                r.height,
                rop,
            )
        }
        .as_bool()
    };
    if !(stretch(SRCCOPY | CAPTUREBLT) || stretch(SRCCOPY)) {
        return false;
    }
    let mut ci = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetCursorInfo(&mut ci) }.is_ok() && ci.flags == CURSOR_SHOWING {
        let POINT { x, y } = ci.ptScreenPos;
        // shortcut: the hot spot is not subtracted (needs GetIconInfo and two more bitmaps); upgrade if pointers look off.
        let s = pointer_size(
            unsafe { GetSystemMetrics(SM_CXCURSOR) } as u32,
            w,
            r.width as u32,
        ) as i32;
        let fx = ((x - r.x) as i64 * w as i64 / r.width as i64) as i32;
        let fy = ((y - r.y) as i64 * h as i64 / r.height as i64) as i32;
        let _ = unsafe { DrawIconEx(mem, fx, fy, ci.hCursor.into(), s, s, 0, None, DI_NORMAL) };
    }
    true
}

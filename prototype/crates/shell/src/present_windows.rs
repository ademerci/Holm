//! Windows presenter: a layered window filled by `UpdateLayeredWindow` (prototype.md *Windows and
//! Linux*). Pixels with alpha 0 let clicks through, so the input region is the drawn pixels.
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Presenter {
    hwnd: HWND,
    pub excluded: bool,
    /// The DIB section kept between presents (memory DC, bitmap, bits, width, height), so a
    /// damaged-rectangle present only copies and sends those rectangles.
    dib: Option<(HDC, HBITMAP, *mut u32, u32, u32)>,
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if let Some((mem, bmp, ..)) = self.dib.take() {
            unsafe {
                DeleteDC(mem);
                DeleteObject(bmp);
            }
        }
    }
}

impl Presenter {
    pub fn new(hwnd: isize) -> Self {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | want);
            // Exclusion from screen capture; a Windows that refuses it is written down (prototype.md A).
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            Presenter { hwnd, excluded, dib: None }
        }
    }

    /// The hit area is the drawn pixels; nothing to send separately.
    pub fn set_input_rect(&mut self, _rect: (i32, i32, u32, u32)) -> bool {
        true
    }

    pub fn reassert_kinds(&self) {
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Shows premultiplied `0xAARRGGBB` pixels, top row first.
    pub fn present(&mut self, pixels: &[u32], width: u32, height: u32) -> bool {
        let Some(bits) = self.bits(width, height) else { return false };
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits, pixels.len()) };
        self.update(width, height, None)
    }

    /// Like `present`, but only the rectangles `(x, y, width, height)` changed since the last present.
    pub fn present_rects(&mut self, pixels: &[u32], width: u32, height: u32, rects: &[(u32, u32, u32, u32)]) -> bool {
        if !self.dib.is_some_and(|d| (d.3, d.4) == (width, height)) {
            return self.present(pixels, width, height);
        }
        let bits = self.dib.unwrap().2;
        // One call for their bounding box: each UpdateLayeredWindowIndirect wakes the compositor once, and
        // dozens of calls a frame cost more than sending the pixels in between.
        let mut r = RECT { left: i32::MAX, top: i32::MAX, right: 0, bottom: 0 };
        for &(x, y, w, h) in rects {
            for row in y..y + h {
                let a = (row * width + x) as usize;
                unsafe { std::ptr::copy_nonoverlapping(pixels[a..a + w as usize].as_ptr(), bits.add(a), w as usize) };
            }
            r = RECT { left: r.left.min(x as i32), top: r.top.min(y as i32), right: r.right.max((x + w) as i32), bottom: r.bottom.max((y + h) as i32) };
        }
        rects.is_empty() || self.update(width, height, Some(r))
    }

    fn bits(&mut self, width: u32, height: u32) -> Option<*mut u32> {
        if let Some(d) = self.dib.filter(|d| (d.3, d.4) == (width, height)) {
            return Some(d.2);
        }
        unsafe {
            if let Some((mem, bmp, ..)) = self.dib.take() {
                DeleteDC(mem);
                DeleteObject(bmp);
            }
            let mem = CreateCompatibleDC(0);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width as i32;
            info.bmiHeader.biHeight = -(height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() {
                DeleteDC(mem);
                return None;
            }
            SelectObject(mem, bmp);
            self.dib = Some((mem, bmp, bits as *mut u32, width, height));
            Some(bits as *mut u32)
        }
    }

    /// Sends the kept bitmap; with `dirty` the window takes only that rectangle of it.
    fn update(&self, width: u32, height: u32, dirty: Option<RECT>) -> bool {
        let mem = self.dib.unwrap().0;
        let size = SIZE { cx: width as i32, cy: height as i32 };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: 0,
            pptDst: std::ptr::null(),
            psize: &size,
            hdcSrc: mem,
            pptSrc: &src,
            crKey: 0,
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: dirty.as_ref().map_or(std::ptr::null(), |r| r),
        };
        unsafe { UpdateLayeredWindowIndirect(self.hwnd, &info) != 0 }
    }

    pub fn backend(&self) -> &'static str {
        "windows-layered"
    }
}

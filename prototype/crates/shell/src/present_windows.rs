//! Windows presenter: a layered window filled by `UpdateLayeredWindow` (prototype.md *Windows and
//! Linux*). Pixels with alpha 0 let clicks through, so the input region is the drawn pixels.
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Presenter {
    hwnd: HWND,
    pub excluded: bool,
}

impl Presenter {
    pub fn new(hwnd: isize) -> Self {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = (WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | want);
            // Exclusion from screen capture; a Windows that refuses it is written down (prototype.md A).
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            Presenter { hwnd, excluded }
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
        unsafe {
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
                return false;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
            let old = SelectObject(mem, bmp);
            let size = SIZE { cx: width as i32, cy: height as i32 };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let ok = UpdateLayeredWindow(self.hwnd, 0, std::ptr::null(), &size, mem, &src, 0, &blend, ULW_ALPHA) != 0;
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ok
        }
    }

    pub fn backend(&self) -> &'static str {
        "windows-layered"
    }
}

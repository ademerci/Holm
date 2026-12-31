//! P3's injected clicks (SendInput / XTEST) and, on Windows, the rim's screen capture.
#[allow(unused_imports)]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

#[cfg(windows)]
pub fn click(x: i32, y: i32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
    let mk = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: f, time: 0, dwExtraInfo: 0 } } };
    let inputs = [mk(MOUSEEVENTF_LEFTDOWN), mk(MOUSEEVENTF_LEFTUP)];
    unsafe {
        SetCursorPos(x, y);
        SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

#[cfg(target_os = "linux")]
pub fn click(x: i32, y: i32) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{self, ConnectionExt as _};
    use x11rb::protocol::xtest::ConnectionExt as _;
    let Ok((c, n)) = x11rb::connect(None) else { return };
    let root = c.setup().roots[n].root;
    let _ = c.xtest_fake_input(xproto::MOTION_NOTIFY_EVENT, 0, 0, root, x as i16, y as i16, 0);
    let _ = c.xtest_fake_input(xproto::BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0);
    let _ = c.xtest_fake_input(xproto::BUTTON_RELEASE_EVENT, 1, 0, root, 0, 0, 0);
    let _ = c.get_input_focus().map(|r| r.reply()); // round trip: the server has the fake input
}

/// Windows only: exclusion from capture off for the rim capture (prototype.md A).
pub fn capture_exclusion(w: &Window, on: bool) {
    #[cfg(windows)]
    if let Ok(RawWindowHandle::Win32(h)) = w.window_handle().map(|h| h.as_raw()) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe { SetWindowDisplayAffinity(h.hwnd.get(), if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }
    let _ = (w, on);
}

/// One screen pixel by `BitBlt`'s sibling `GetPixel` on the screen DC (Windows), RGB.
#[cfg(windows)]
pub fn pixel(x: i32, y: i32) -> [u8; 3] {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        let dc = GetDC(0);
        let c = GetPixel(dc, x, y);
        ReleaseDC(0, dc);
        [c as u8, (c >> 8) as u8, (c >> 16) as u8]
    }
}


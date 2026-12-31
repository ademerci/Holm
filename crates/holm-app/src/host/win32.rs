#![cfg(target_os = "windows")]

//! Win32 native host backend (`CreateWindowExW`, `DwmExtendFrameIntoClientArea`,
//! PerMonitorV2 DPI, `GetMonitorInfoW`/`GetDpiForMonitor`, Win32 clipboard, `WM_DROPFILES`,
//! `TrackPopupMenuEx`, `GetOpenFileNameW`, and `MsgWaitForMultipleObjectsEx` + `PostMessageW`).

use std::collections::{HashMap, VecDeque};
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_platform_windows::win32::native::{from_wide_nul, screens, to_wide};
use holm_ui::{CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    GetDpiForWindow, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_F11, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    VK_LWIN, VK_RWIN,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, WindowFromPoint,
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, GetWindowLongPtrW, GetWindowLongW, GetWindowPlacement,
    HTCAPTION, HTCLIENT, HWND_MESSAGE, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_HAND,
    IDC_IBEAM, IDC_SIZEALL, IDC_SIZENS, IDC_SIZEWE, LoadCursorW, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
    PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT, RegisterClassExW, SW_HIDE, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowLongW, SetWindowPlacement, SetWindowPos, SetWindowTextW, ShowWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WINDOWPLACEMENT, WM_APP, WM_CHAR,
    WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEWHEEL, WM_MOUSEMOVE, WM_MOVE, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_NCLBUTTONDOWN, WM_NULL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SIZE,
    WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPEDWINDOW,
    WS_POPUP, WS_SYSMENU, WS_THICKFRAME, DispatchMessageW,
};

use super::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec,
    ScreenMonitorInfo, WakerImpl,
};

const WM_APP_WAKE: u32 = WM_APP + 1;
/// `WM_MOUSELEAVE` (windows-sys keeps it under `Win32_UI_Controls`, a feature not enabled here).
const WM_MOUSELEAVE: u32 = 0x02A3;
const CF_UNICODETEXT: u32 = 13;

#[repr(C)]
struct Margins {
    cx_left: i32,
    cx_right: i32,
    cy_top: i32,
    cy_bottom: i32,
}

struct Win32Waker {
    msg_hwnd: isize,
}

impl WakerImpl for Win32Waker {
    fn wake(&self) {
        if self.msg_hwnd != 0 {
            unsafe {
                PostMessageW(self.msg_hwnd as HWND, WM_APP_WAKE, 0, 0);
            }
        }
    }

    fn clear_wake(&self) {
        if self.msg_hwnd != 0 {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(
                    &mut msg,
                    self.msg_hwnd as HWND,
                    WM_APP_WAKE,
                    WM_APP_WAKE,
                    PM_REMOVE,
                ) != 0
                {}
            }
        }
    }
}

struct Win32Clipboard;

impl HostClipboard for Win32Clipboard {
    fn read_privacy(&self) -> ClipPrivacy {
        unsafe {
            if OpenClipboard(ptr::null_mut()) == 0 {
                return ClipPrivacy::Keep;
            }
            let mut formats = Vec::new();
            let mut history_allowed = None;
            let mut fmt = EnumClipboardFormats(0);
            let hist_fmt = RegisterClipboardFormatW(to_wide("CanIncludeInClipboardHistory").as_ptr());
            while fmt != 0 {
                let mut buf = [0u16; 128];
                let len = GetClipboardFormatNameW(fmt, buf.as_mut_ptr(), buf.len() as i32);
                if len > 0 {
                    formats.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
                if fmt == hist_fmt && hist_fmt != 0 {
                    let h = GetClipboardData(fmt);
                    if !h.is_null() {
                        let p = GlobalLock(h) as *const i32;
                        if !p.is_null() {
                            history_allowed = Some(*p != 0);
                            GlobalUnlock(h);
                        }
                    }
                }
                fmt = EnumClipboardFormats(fmt);
            }
            CloseClipboard();
            ClipboardFormats::judge(formats.iter().map(String::as_str), history_allowed)
        }
    }

    fn read_text(&self) -> Option<String> {
        unsafe {
            if OpenClipboard(ptr::null_mut()) == 0 {
                return None;
            }
            let h = GetClipboardData(CF_UNICODETEXT);
            let res = if !h.is_null() {
                let ptr = GlobalLock(h) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    GlobalUnlock(h);
                    Some(text)
                } else {
                    None
                }
            } else {
                None
            };
            CloseClipboard();
            res
        }
    }

    fn set_text(&self, text: &str) -> bool {
        let wide = to_wide(text);
        let bytes = wide.len() * size_of::<u16>();
        unsafe {
            if OpenClipboard(ptr::null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                CloseClipboard();
                return false;
            }
            ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(hmem);
            let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
            CloseClipboard();
            ok
        }
    }

    fn clear(&self) -> bool {
        unsafe {
            if OpenClipboard(ptr::null_mut()) == 0 {
                return false;
            }
            let ok = EmptyClipboard() != 0;
            CloseClipboard();
            ok
        }
    }

    fn read_image_bgra(&self) -> Option<ScreenImage> {
        None
    }

    fn set_image_bgra(&self, _img: &ScreenImage) -> bool {
        false
    }
}

pub struct Win32Window {
    hwnd: HWND,
    hinstance: isize,
    spec: HostWindowSpec,
    size: (u32, u32),
    scale: f64,
    pending_events: Arc<Mutex<VecDeque<HostEvent>>>,
    saved_placement: Option<WINDOWPLACEMENT>,
    saved_style: Option<i32>,
    fullscreen: Arc<AtomicBool>,
}

impl HostWindow for Win32Window {
    fn role(&self) -> SurfaceRole {
        self.spec.role
    }

    fn native_window(&self) -> NativeWindow {
        NativeWindow::win32(self.hwnd as isize, Some(self.hinstance))
            .unwrap_or(NativeWindow::Headless)
    }

    fn logical_size(&self) -> (u32, u32) {
        self.size
    }

    fn scale(&self) -> f64 {
        self.scale
    }

    fn set_title(&mut self, title: &str) {
        self.spec.title = title.to_string();
        unsafe {
            SetWindowTextW(self.hwnd, to_wide(title).as_ptr());
        }
    }

    fn set_position(&mut self, x: i32, y: i32) {
        unsafe {
            SetWindowPos(
                self.hwnd,
                ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.size = (width.max(1), height.max(1));
        let pw = ((f64::from(self.size.0)) * self.scale).ceil().max(1.0) as i32;
        let ph = ((f64::from(self.size.1)) * self.scale).ceil().max(1.0) as i32;
        unsafe {
            SetWindowPos(
                self.hwnd,
                ptr::null_mut(),
                0,
                0,
                pw,
                ph,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn set_visible(&mut self, visible: bool) {
        unsafe {
            ShowWindow(
                self.hwnd,
                if !visible {
                    SW_HIDE
                } else if self.spec.focusable {
                    SW_SHOW
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        if self.spec.fullscreen == fullscreen {
            return;
        }
        self.spec.fullscreen = fullscreen;
        self.fullscreen.store(fullscreen, Ordering::Release);
        unsafe {
            if fullscreen {
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(self.hwnd, &mut wp) != 0 {
                    self.saved_placement = Some(wp);
                }
                let style = GetWindowLongW(self.hwnd, GWL_STYLE);
                self.saved_style = Some(style);
                SetWindowLongW(
                    self.hwnd,
                    GWL_STYLE,
                    style & !((WS_CAPTION | WS_THICKFRAME) as i32),
                );
                let hmon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(hmon, &mut mi) != 0 {
                    let r = mi.rcMonitor;
                    SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                    );
                }
            } else {
                if let Some(style) = self.saved_style.take() {
                    SetWindowLongW(self.hwnd, GWL_STYLE, style);
                }
                if let Some(wp) = self.saved_placement.take() {
                    SetWindowPlacement(self.hwnd, &wp);
                }
                SetWindowPos(
                    self.hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
            }
        }
    }

    fn activate(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
    }

    fn begin_move_drag(&mut self) {
        unsafe {
            ReleaseCapture();
            SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
        }
    }

    fn set_cursor(&mut self, cursor: CursorKind) {
        let id = match cursor {
            CursorKind::Default => IDC_ARROW,
            CursorKind::Pointer | CursorKind::Grab | CursorKind::Grabbing => IDC_HAND,
            CursorKind::Text => IDC_IBEAM,
            CursorKind::Move => IDC_SIZEALL,
            CursorKind::EwResize => IDC_SIZEWE,
            CursorKind::NsResize => IDC_SIZENS,
            CursorKind::Crosshair => IDC_CROSS,
        };
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(LoadCursorW(
                ptr::null_mut(),
                id,
            ));
        }
    }

    fn set_allow_drop(&mut self, allow: bool) {
        self.spec.allow_drop = allow;
        unsafe {
            DragAcceptFiles(self.hwnd, i32::from(allow));
        }
    }

    fn request_redraw(&mut self) {
        self.pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::RedrawRequested(self.spec.role));
    }

    fn start_file_drag(&mut self, _paths: &[PathBuf]) -> DragOutcome {
        DragOutcome::None
    }

    fn close(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

struct WindowUserData {
    role: SurfaceRole,
    scale: f64,
    decorations: bool,
    min_size: Option<(u32, u32)>,
    fullscreen: Arc<AtomicBool>,
    pending: Arc<Mutex<VecDeque<HostEvent>>>,
    /// The pointer is over the window and `WM_MOUSELEAVE` is armed.
    pointer_inside: bool,
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowUserData;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let ud = unsafe { &mut *ptr };
    let has_frame = ud.decorations && !ud.fullscreen.load(Ordering::Acquire);

    match msg {
        WM_NCCALCSIZE if wparam != 0 && !has_frame => 0,
        WM_NCHITTEST if !has_frame => HTCLIENT as LRESULT,
        WM_GETMINMAXINFO => {
            if !ud.fullscreen.load(Ordering::Acquire)
                && let Some((mw, mh)) = ud.min_size
            {
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: ((f64::from(mw.max(1)) * ud.scale).round() as i32).max(1),
                    bottom: ((f64::from(mh.max(1)) * ud.scale).round() as i32).max(1),
                };
                if ud.decorations {
                    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 };
                    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
                    let dpi = (ud.scale * 96.0).round() as u32;
                    unsafe {
                        AdjustWindowRectExForDpi(&mut r, style, 0, ex_style, dpi);
                    }
                }
                mmi.ptMinTrackSize.x = r.right - r.left;
                mmi.ptMinTrackSize.y = r.bottom - r.top;
                0
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_PAINT => {
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::RedrawRequested(ud.role));
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOVE => {
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Moved {
                    role: ud.role,
                    x,
                    y,
                });
            0
        }
        WM_SIZE => {
            let pw = (lparam & 0xFFFF) as u32;
            let ph = ((lparam >> 16) & 0xFFFF) as u32;
            let lw = ((f64::from(pw) / ud.scale).round() as u32).max(1);
            let lh = ((f64::from(ph) / ud.scale).round() as u32).max(1);
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Resized {
                    role: ud.role,
                    width: lw,
                    height: lh,
                    scale: ud.scale,
                });
            0
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xFFFF) as f64;
            ud.scale = (dpi / 96.0).clamp(0.5, 4.0);
            let rect = unsafe { &*(lparam as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            0
        }
        WM_SETFOCUS => {
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Focused {
                    role: ud.role,
                    focused: true,
                });
            0
        }
        WM_KILLFOCUS => {
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Focused {
                    role: ud.role,
                    focused: false,
                });
            0
        }
        WM_MOUSEMOVE => {
            let x = f64::from((lparam & 0xFFFF) as i16) / ud.scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / ud.scale;
            let mut pending = ud.pending.lock().unwrap_or_else(|e| e.into_inner());
            // Windows has no enter message: the first move is the enter, and it arms the leave.
            // Without this pair the notch never opens on hover (X11 and Wayland send both).
            // Not while a drag holds the capture: outside the window the leave would fire at once.
            // SAFETY: plain capture query on this thread.
            if !ud.pointer_inside && unsafe { GetCapture() } != hwnd {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: `track` is a valid, correctly sized TRACKMOUSEEVENT for this window.
                ud.pointer_inside = unsafe { TrackMouseEvent(&mut track) } != 0;
                pending.push_back(HostEvent::PointerEnter {
                    role: ud.role,
                    x,
                    y,
                });
            }
            pending.push_back(HostEvent::PointerMove {
                role: ud.role,
                x,
                y,
            });
            0
        }
        WM_MOUSELEAVE => {
            ud.pointer_inside = false;
            // During a drag the button-up reports the leave, if the pointer is still outside then.
            // SAFETY: plain capture query on this thread.
            if unsafe { GetCapture() } == hwnd {
                return 0;
            }
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::PointerLeave(ud.role));
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let x = f64::from((lparam & 0xFFFF) as i16) / ud.scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / ud.scale;
            let button = match msg {
                WM_LBUTTONDOWN => PointerButton::Left,
                WM_RBUTTONDOWN => PointerButton::Right,
                _ => PointerButton::Middle,
            };
            if msg == WM_LBUTTONDOWN {
                // A drag (slider, scroll bar) keeps getting moves outside the window's region,
                // and no leave arrives until the button is up: the notch stays open meanwhile.
                // SAFETY: `hwnd` is this thread's own window.
                unsafe { SetCapture(hwnd) };
            }
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::PointerDown {
                    role: ud.role,
                    x,
                    y,
                    button,
                    click_count: 1,
                });
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let x = f64::from((lparam & 0xFFFF) as i16) / ud.scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / ud.scale;
            let button = match msg {
                WM_LBUTTONUP => PointerButton::Left,
                WM_RBUTTONUP => PointerButton::Right,
                _ => PointerButton::Middle,
            };
            // SAFETY: plain capture queries on this thread.
            if msg == WM_LBUTTONUP && unsafe { GetCapture() } == hwnd {
                unsafe { ReleaseCapture() };
                // Capture swallowed the leave tracking: the next move arms it again, or, with
                // the pointer already outside, tells the app now (after the button-up below).
                ud.pointer_inside = false;
            }
            let released_outside = msg == WM_LBUTTONUP && !ud.pointer_inside && {
                let mut pt = POINT { x: 0, y: 0 };
                // SAFETY: `pt` is a valid out pointer.
                unsafe { GetCursorPos(&mut pt) == 0 || WindowFromPoint(pt) != hwnd }
            };
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::PointerUp {
                    role: ud.role,
                    x,
                    y,
                    button,
                });
            if released_outside {
                ud.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::PointerLeave(ud.role));
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as f64 / 120.0;
            let mut pt = POINT {
                x: i32::from((lparam & 0xFFFF) as i16),
                y: i32::from(((lparam >> 16) & 0xFFFF) as i16),
            };
            unsafe {
                ScreenToClient(hwnd, &mut pt);
            }
            let x = f64::from(pt.x) / ud.scale;
            let y = f64::from(pt.y) / ud.scale;
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Wheel {
                    role: ud.role,
                    x,
                    y,
                    dx: 0.0,
                    dy: -delta * 32.0,
                });
            0
        }
        WM_KEYDOWN => {
            let modifiers = win32_modifiers();
            let key = win32_vk_to_key(wparam as u16);
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::KeyDown {
                    role: ud.role,
                    key,
                    modifiers,
                });
            0
        }
        WM_CHAR => {
            let ch_u16 = wparam as u16;
            if let Some(ch) = char::from_u32(u32::from(ch_u16))
                && !ch.is_control()
            {
                ud.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::TextInput {
                        role: ud.role,
                        text: ch.to_string(),
                    });
            }
            0
        }
        WM_DROPFILES => {
            let hdrop = wparam as HDROP;
            let count = unsafe { DragQueryFileW(hdrop, u32::MAX, ptr::null_mut(), 0) };
            let mut paths = Vec::new();
            for i in 0..count {
                let len = unsafe { DragQueryFileW(hdrop, i, ptr::null_mut(), 0) };
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1) };
                    paths.push(PathBuf::from(from_wide_nul(&buf)));
                }
            }
            unsafe { DragFinish(hdrop) };
            if !paths.is_empty() {
                ud.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::Drop {
                        role: ud.role,
                        x: 0.0,
                        y: 0.0,
                        paths,
                    });
            }
            0
        }
        WM_CLIPBOARDUPDATE => {
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::ClipboardReady);
            0
        }
        WM_DISPLAYCHANGE => {
            let mons = query_win32_monitors();
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::MonitorsChanged(mons));
            0
        }
        WM_CLOSE => {
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::CloseRequested(ud.role));
            0
        }
        WM_DESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn win32_modifiers() -> Modifiers {
    let mut m = Modifiers::empty();
    unsafe {
        if (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 {
            m |= Modifiers::SHIFT;
        }
        if (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 {
            m |= Modifiers::CTRL;
        }
        if (GetKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 {
            m |= Modifiers::ALT;
        }
        if ((GetKeyState(VK_LWIN as i32) | GetKeyState(VK_RWIN as i32)) as u16 & 0x8000) != 0 {
            m |= Modifiers::SUPER;
        }
    }
    m
}

fn win32_vk_to_key(vk: u16) -> KeyCode {
    match vk {
        VK_LEFT => KeyCode::Left,
        VK_RIGHT => KeyCode::Right,
        VK_UP => KeyCode::Up,
        VK_DOWN => KeyCode::Down,
        VK_HOME => KeyCode::Home,
        VK_END => KeyCode::End,
        VK_BACK => KeyCode::Backspace,
        VK_DELETE => KeyCode::Delete,
        VK_RETURN => KeyCode::Enter,
        VK_ESCAPE => KeyCode::Escape,
        VK_TAB => KeyCode::Tab,
        VK_SPACE => KeyCode::Space,
        0x41 => KeyCode::A,
        0x43 => KeyCode::C,
        0x4D => KeyCode::Char('m'),
        0x56 => KeyCode::V,
        0x58 => KeyCode::X,
        0x59 => KeyCode::Y,
        0x5A => KeyCode::Z,
        VK_F11 => KeyCode::F11,
        other => KeyCode::Other(u32::from(other)),
    }
}

fn query_win32_monitors() -> Vec<ScreenMonitorInfo> {
    screens()
        .into_iter()
        .map(|m| {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                rcWork: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                dwFlags: 0,
            };
            unsafe {
                GetMonitorInfoW(m.handle as HMONITOR, &mut info);
            }
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = unsafe {
                GetDpiForMonitor(m.handle as HMONITOR, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
            };
            let bounds = HitRect::new(m.left, m.top, m.right - m.left, m.bottom - m.top);
            let work = if info.rcWork.right > info.rcWork.left {
                HitRect::new(
                    info.rcWork.left,
                    info.rcWork.top,
                    info.rcWork.right - info.rcWork.left,
                    info.rcWork.bottom - info.rcWork.top,
                )
            } else {
                bounds
            };
            ScreenMonitorInfo {
                id: m.device.clone(),
                name: m.device,
                bounds_px: bounds,
                work_area_px: work,
                scale: (f64::from(dpi_x) / 96.0).clamp(0.5, 4.0),
                is_primary: m.primary,
            }
        })
        .collect()
}

pub struct Win32Session {
    hinstance: isize,
    class_name: Vec<u16>,
    waker: HostWaker,
    clipboard: Win32Clipboard,
    windows: HashMap<SurfaceRole, Win32Window>,
    pending_events: Arc<Mutex<VecDeque<HostEvent>>>,
    quit: bool,
}

impl HostSession for Win32Session {
    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        query_win32_monitors()
    }

    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let scale = self
            .primary_monitor()
            .map(|m| m.scale)
            .unwrap_or(1.0)
            .max(0.5);
        let mut pw = ((f64::from(spec.width.max(1))) * scale).ceil().max(1.0) as i32;
        let mut ph = ((f64::from(spec.height.max(1))) * scale).ceil().max(1.0) as i32;
        let (mut x, mut y) = spec.position.unwrap_or((0, 0));

        let (style, ex_style) = match spec.role {
            SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge => (
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            ),
            SurfaceRole::ColorPickerOverlay => {
                (WS_POPUP, WS_EX_TOPMOST | WS_EX_TOOLWINDOW)
            }
            SurfaceRole::HubWindow => (WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU, 0),
            SurfaceRole::StreamViewer => (
                WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_THICKFRAME,
                0,
            ),
            SurfaceRole::CallWindow => {
                if spec.decorations {
                    (WS_OVERLAPPEDWINDOW, 0)
                } else {
                    (
                        WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_THICKFRAME,
                        0,
                    )
                }
            }
        };

        if spec.decorations {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: pw,
                bottom: ph,
            };
            let dpi = (scale * 96.0).round() as u32;
            unsafe {
                AdjustWindowRectExForDpi(&mut r, style, 0, ex_style, dpi);
            }
            pw = r.right - r.left;
            ph = r.bottom - r.top;
            if spec.position.is_some() {
                x += r.left;
                y += r.top;
            }
        }

        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                self.class_name.as_ptr(),
                to_wide(&spec.title).as_ptr(),
                style,
                x,
                y,
                pw,
                ph,
                ptr::null_mut(),
                ptr::null_mut(),
                self.hinstance as _,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(HostError::Window("CreateWindowExW failed".to_string()));
        }

        let win_dpi = unsafe { GetDpiForWindow(hwnd) };
        let actual_scale = if win_dpi > 0 {
            (f64::from(win_dpi) / 96.0).clamp(0.5, 4.0)
        } else {
            scale
        };

        let fullscreen_flag = Arc::new(AtomicBool::new(spec.fullscreen));
        let ud = Box::new(WindowUserData {
            role: spec.role,
            scale: actual_scale,
            decorations: spec.decorations,
            min_size: spec.min_size,
            fullscreen: Arc::clone(&fullscreen_flag),
            pending: Arc::clone(&self.pending_events),
            pointer_inside: false,
        });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ud) as isize);
            if spec.transparent {
                let margins = Margins {
                    cx_left: -1,
                    cx_right: -1,
                    cy_top: -1,
                    cy_bottom: -1,
                };
                DwmExtendFrameIntoClientArea(hwnd, (&margins as *const Margins).cast());
            }
            if spec.topmost {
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
            if spec.allow_drop {
                DragAcceptFiles(hwnd, 1);
            }
            ShowWindow(
                hwnd,
                if spec.focusable {
                    SW_SHOW
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }

        let role = spec.role;
        let size = (spec.width.max(1), spec.height.max(1));
        let native = NativeWindow::win32(hwnd as isize, Some(self.hinstance))
            .unwrap_or(NativeWindow::Headless);
        self.windows.insert(
            role,
            Win32Window {
                hwnd,
                hinstance: self.hinstance,
                spec,
                size,
                scale: actual_scale,
                pending_events: Arc::clone(&self.pending_events),
                saved_placement: None,
                saved_style: None,
                fullscreen: fullscreen_flag,
            },
        );
        self.pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::WindowReady(role));
        Ok(native)
    }

    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }

    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }

    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(mut win) = self.windows.remove(&role) {
            win.close();
            self.pending_events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Closed(role));
        }
    }

    fn clipboard(&self) -> &dyn HostClipboard {
        &self.clipboard
    }

    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        x: f64,
        y: f64,
        items: &[MenuItemSpec],
    ) -> bool {
        let Some(win) = self.windows.get(&role) else {
            return false;
        };
        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return false;
            }
            let mut id_map = Vec::<String>::new();
            populate_win32_menu(hmenu, items, &mut id_map);

            let mut pt = POINT {
                x: (x * win.scale).round() as i32,
                y: (y * win.scale).round() as i32,
            };
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(win.hwnd, &mut pt);
            SetForegroundWindow(win.hwnd);
            let cmd = TrackPopupMenuEx(
                hmenu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                win.hwnd,
                ptr::null(),
            );
            PostMessageW(win.hwnd, WM_NULL, 0, 0);
            DestroyMenu(hmenu);

            let mut q = self
                .pending_events
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if cmd > 0
                && let Some(id) = id_map.get((cmd - 1) as usize)
            {
                q.push_back(HostEvent::MenuSelected {
                    role,
                    id: id.clone(),
                });
            }
            q.push_back(HostEvent::MenuClosed(role));
        }
        true
    }

    fn open_files(
        &mut self,
        parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
    ) -> Vec<PathBuf> {
        let owner = parent
            .and_then(|r| self.windows.get(&r))
            .map(|w| w.hwnd)
            .unwrap_or(ptr::null_mut());
        let mut buf = vec![0u16; 32768];
        let title_w = to_wide(&options.title);
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        if !options.title.is_empty() {
            ofn.lpstrTitle = title_w.as_ptr();
        }
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST;
        if options.allow_multiple {
            ofn.Flags |= OFN_ALLOWMULTISELECT;
        }
        if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
            return Vec::new();
        }
        // Parse single or multi-select NUL-delimited buffer
        let mut parts = Vec::new();
        let mut start = 0usize;
        while start < buf.len() {
            let end = buf[start..]
                .iter()
                .position(|&c| c == 0)
                .map(|p| start + p)
                .unwrap_or(buf.len());
            if end == start {
                break;
            }
            parts.push(String::from_utf16_lossy(&buf[start..end]));
            start = end + 1;
        }
        if parts.len() <= 1 {
            parts.into_iter().map(PathBuf::from).collect()
        } else {
            let dir = PathBuf::from(&parts[0]);
            parts[1..].iter().map(|f| dir.join(f)).collect()
        }
    }

    fn quit(&mut self) {
        self.quit = true;
        self.waker.wake();
    }
}

unsafe fn populate_win32_menu(
    hmenu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU,
    items: &[MenuItemSpec],
    id_map: &mut Vec<String>,
) {
    for item in items {
        match item {
            MenuItemSpec::Separator => unsafe {
                AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
            },
            MenuItemSpec::Action {
                id,
                label,
                enabled,
                checked,
            } => {
                id_map.push(id.clone());
                let cmd_id = id_map.len();
                let mut flags = MF_STRING;
                if !*enabled {
                    flags |= MF_GRAYED;
                }
                if *checked == Some(true) {
                    flags |= MF_CHECKED;
                }
                unsafe {
                    AppendMenuW(hmenu, flags, cmd_id, to_wide(label).as_ptr());
                }
            }
            MenuItemSpec::Submenu {
                label,
                enabled,
                items: sub_items,
            } => unsafe {
                let sub = CreatePopupMenu();
                if !sub.is_null() {
                    populate_win32_menu(sub, sub_items, id_map);
                    let mut flags = windows_sys::Win32::UI::WindowsAndMessaging::MF_POPUP;
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    AppendMenuW(hmenu, flags, sub as usize, to_wide(label).as_ptr());
                }
            },
        }
    }
}

pub struct Win32HostDriver {
    msg_hwnd: HWND,
    waker: HostWaker,
    session: Win32Session,
}

impl Win32HostDriver {
    pub fn new() -> Result<Self, HostError> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            OleInitialize(ptr::null());
        }
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) } as isize;
        let class_name = to_wide("HolmWindowClass");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0x0008, // CS_DBLCLKS
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance as _,
            hIcon: ptr::null_mut(),
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let msg_hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                to_wide("HolmWakeMsg").as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                hinstance as _,
                ptr::null(),
            )
        };
        let waker = HostWaker::new(Arc::new(Win32Waker {
            msg_hwnd: msg_hwnd as isize,
        }));

        Ok(Self {
            msg_hwnd,
            waker: waker.clone(),
            session: Win32Session {
                hinstance,
                class_name,
                waker,
                clipboard: Win32Clipboard,
                windows: HashMap::new(),
                pending_events: Arc::new(Mutex::new(VecDeque::new())),
                quit: false,
            },
        })
    }
}

impl Drop for Win32HostDriver {
    fn drop(&mut self) {
        if !self.msg_hwnd.is_null() {
            unsafe {
                DestroyWindow(self.msg_hwnd);
            }
        }
    }
}

impl HostEventLoopDriver for Win32HostDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Win32
    }

    fn session(&self) -> &dyn HostSession {
        &self.session
    }

    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }

    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        let drain_messages = |pending: &Arc<Mutex<VecDeque<HostEvent>>>| unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_APP_WAKE {
                    pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(HostEvent::Wakeup);
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        };

        drain_messages(&self.session.pending_events);

        let has_pending = !self
            .session
            .pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if !has_pending && !self.session.quit {
            let ms = timeout
                .map(|d| d.as_millis().min(u32::MAX as u128) as u32)
                .unwrap_or(INFINITE);
            unsafe {
                MsgWaitForMultipleObjectsEx(0, ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            drain_messages(&self.session.pending_events);
        }

        let mut q = self
            .session
            .pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        while let Some(ev) = q.pop_front() {
            out.push(ev);
        }
    }

    fn should_quit(&self) -> bool {
        self.session.quit
    }
}

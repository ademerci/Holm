#![cfg(target_os = "windows")]

//! Win32 native host backend (`CreateWindowExW`, `DwmExtendFrameIntoClientArea`,
//! PerMonitorV2 DPI, `GetMonitorInfoW`/`GetDpiForMonitor`, Win32 clipboard, OLE `IDropTarget`
//! (`WM_DROPFILES` as fallback), `TrackPopupMenuEx`, `GetOpenFileNameW`, and
//! `MsgWaitForMultipleObjectsEx` + `PostMessageW`).

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_platform_windows::win32::native::{from_wide_nul, screens, to_wide};
use holm_ui::{CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};
use windows_sys::Win32::Foundation::{
    E_NOINTERFACE, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, S_OK, WPARAM,
};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
use windows_sys::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats,
    GetClipboardData, GetClipboardFormatNameW, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_NONE, OleInitialize, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OPENFILENAMEW,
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
use windows_sys::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetClientRect, GetSystemMetrics, GetWindowRect, HCURSOR, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IMAGE_ICON,
    IsZoomed, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW, SIZE_MINIMIZED, SM_CXICON, SM_CXSMICON,
    SM_CYICON, SM_CYSMICON, WM_LBUTTONDBLCLK, WM_MBUTTONDBLCLK, WM_MOUSEHWHEEL,
    WM_RBUTTONDBLCLK, WM_SETCURSOR, WindowFromPoint,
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
    DragOutcome, FileFilterSpec, FilePickerOptions, HostBackendKind, HostClipboard, HostError,
    HostEvent,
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

/// State the window proc and `Win32Window` both use. One copy, so a DPI change or a resize by
/// the user reaches `scale()`, `logical_size()`, `set_size` and the context menu too.
struct WindowShared {
    scale: Cell<f64>,
    size: Cell<(u32, u32)>,
    cursor: Cell<HCURSOR>,
    allow_drop: Cell<bool>,
}

pub struct Win32Window {
    hwnd: HWND,
    hinstance: isize,
    spec: HostWindowSpec,
    shared: Rc<WindowShared>,
    /// An OLE drop target is registered; otherwise drops fall back to `WM_DROPFILES`.
    ole_drop: bool,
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
        self.shared.size.get()
    }

    fn scale(&self) -> f64 {
        self.shared.scale.get()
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
        let size = (width.max(1), height.max(1));
        self.shared.size.set(size);
        let scale = self.shared.scale.get();
        let pw = ((f64::from(size.0)) * scale).ceil().max(1.0) as i32;
        let ph = ((f64::from(size.1)) * scale).ceil().max(1.0) as i32;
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
        // SAFETY: system cursors need no instance and are never freed.
        let cursor = unsafe { LoadCursorW(ptr::null_mut(), id) };
        // `WM_SETCURSOR` sets it again on every move, so it doesn't flicker back to the arrow.
        self.shared.cursor.set(cursor);
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cursor);
        }
    }

    fn set_blur_behind(&mut self, blur: bool) -> bool {
        set_blur_behind(self.hwnd, blur)
    }

    fn set_allow_drop(&mut self, allow: bool) {
        self.spec.allow_drop = allow;
        self.shared.allow_drop.set(allow);
        if !self.ole_drop {
            unsafe {
                DragAcceptFiles(self.hwnd, i32::from(allow));
            }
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
    shared: Rc<WindowShared>,
    decorations: bool,
    resizable: bool,
    min_size: Option<(u32, u32)>,
    fullscreen: Arc<AtomicBool>,
    pending: Arc<Mutex<VecDeque<HostEvent>>>,
    /// The pointer is over the window and `WM_MOUSELEAVE` is armed.
    pointer_inside: bool,
    /// First half of a UTF-16 surrogate pair from `WM_CHAR`, waiting for the second.
    high_surrogate: Option<u16>,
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
    let scale = ud.shared.scale.get();

    match msg {
        WM_NCCALCSIZE if wparam != 0 && !has_frame => 0,
        WM_NCHITTEST if !has_frame => {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: `r` is a valid out pointer; `hwnd` is this window.
            let sizable = ud.resizable
                && !ud.fullscreen.load(Ordering::Acquire)
                && unsafe { IsZoomed(hwnd) } == 0
                && unsafe { GetWindowRect(hwnd, &mut r) } != 0;
            if !sizable {
                return HTCLIENT as LRESULT;
            }
            let x = i32::from((lparam & 0xFFFF) as i16) - r.left;
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16) - r.top;
            // Grips as in the C# hub: 6 px edges, 12 px corners.
            let px = |v: f64| (v * scale).round() as i32;
            resize_hit(x, y, r.right - r.left, r.bottom - r.top, px(6.0), px(12.0)) as LRESULT
        }
        WM_SETCURSOR if (lparam & 0xFFFF) as u32 == HTCLIENT => {
            // SAFETY: the cursor is a shared system cursor.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(ud.shared.cursor.get());
            }
            1
        }
        WM_GETMINMAXINFO => {
            if !ud.fullscreen.load(Ordering::Acquire)
                && let Some((mw, mh)) = ud.min_size
            {
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: ((f64::from(mw.max(1)) * scale).round() as i32).max(1),
                    bottom: ((f64::from(mh.max(1)) * scale).round() as i32).max(1),
                };
                if ud.decorations {
                    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 };
                    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
                    let dpi = (scale * 96.0).round() as u32;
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
            // Minimized reports 0×0: keep the last size rather than shrink the surface to a pixel.
            if wparam as u32 != SIZE_MINIMIZED {
                let pw = (lparam & 0xFFFF) as u32;
                let ph = ((lparam >> 16) & 0xFFFF) as u32;
                push_resized(ud, pw, ph);
            }
            0
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xFFFF) as f64;
            ud.shared.scale.set((dpi / 96.0).clamp(0.5, 4.0));
            // SAFETY: for WM_DPICHANGED, lparam points at the suggested window RECT.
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
            // The pixel size may not change (no WM_SIZE), but the logical size does.
            let mut c = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: `c` is a valid out pointer.
            if unsafe { GetClientRect(hwnd, &mut c) } != 0 {
                push_resized(ud, (c.right - c.left) as u32, (c.bottom - c.top) as u32);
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
            let x = f64::from((lparam & 0xFFFF) as i16) / scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / scale;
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
        // CS_DBLCLKS turns every second quick press into a DBLCLK instead of a DOWN.
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK
        | WM_MBUTTONDBLCLK => {
            let x = f64::from((lparam & 0xFFFF) as i16) / scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / scale;
            let button = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => PointerButton::Left,
                WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => PointerButton::Right,
                _ => PointerButton::Middle,
            };
            let double = matches!(msg, WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK);
            let click_count = if double { 2 } else { 1 };
            if button == PointerButton::Left {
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
                    click_count,
                });
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let x = f64::from((lparam & 0xFFFF) as i16) / scale;
            let y = f64::from(((lparam >> 16) & 0xFFFF) as i16) / scale;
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
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wparam >> 16) as i16) as f64 / 120.0;
            // Wheel forward scrolls up (negative dy); tilting right scrolls right (positive dx).
            let (dx, dy) = if msg == WM_MOUSEHWHEEL {
                (delta * 32.0, 0.0)
            } else {
                (0.0, -delta * 32.0)
            };
            let mut pt = POINT {
                x: i32::from((lparam & 0xFFFF) as i16),
                y: i32::from(((lparam >> 16) & 0xFFFF) as i16),
            };
            unsafe {
                ScreenToClient(hwnd, &mut pt);
            }
            let x = f64::from(pt.x) / scale;
            let y = f64::from(pt.y) / scale;
            ud.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(HostEvent::Wheel {
                    role: ud.role,
                    x,
                    y,
                    dx,
                    dy,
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
            if let Some(ch) = utf16_char(&mut ud.high_surrogate, wparam as u16)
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
            // SAFETY: `hdrop` comes with WM_DROPFILES and is released once, here.
            let paths = unsafe { hdrop_paths(hdrop) };
            let mut pt = POINT { x: 0, y: 0 };
            unsafe {
                DragQueryPoint(hdrop, &mut pt);
                DragFinish(hdrop);
            }
            if !paths.is_empty() {
                ud.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(HostEvent::Drop {
                        role: ud.role,
                        x: f64::from(pt.x) / scale,
                        y: f64::from(pt.y) / scale,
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
                // Both fail harmlessly when the window never registered.
                RevokeDragDrop(hwnd);
                RemoveClipboardFormatListener(hwnd);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Stores the new client size (physical px) as logical size and tells the app.
fn push_resized(ud: &WindowUserData, pw: u32, ph: u32) {
    let scale = ud.shared.scale.get();
    let size = (
        ((f64::from(pw) / scale).round() as u32).max(1),
        ((f64::from(ph) / scale).round() as u32).max(1),
    );
    ud.shared.size.set(size);
    ud.pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(HostEvent::Resized {
            role: ud.role,
            width: size.0,
            height: size.1,
            scale,
        });
}

/// Hit-test code for `(x, y)` in a borderless `w`×`h` window: `edge`-wide strips along the sides,
/// `corner`-sized squares in the corners, the rest client.
fn resize_hit(x: i32, y: i32, w: i32, h: i32, edge: i32, corner: i32) -> u32 {
    let (cl, cr, ct, cb) = (x < corner, x >= w - corner, y < corner, y >= h - corner);
    match () {
        _ if ct && cl => HTTOPLEFT,
        _ if ct && cr => HTTOPRIGHT,
        _ if cb && cl => HTBOTTOMLEFT,
        _ if cb && cr => HTBOTTOMRIGHT,
        _ if x < edge => HTLEFT,
        _ if x >= w - edge => HTRIGHT,
        _ if y < edge => HTTOP,
        _ if y >= h - edge => HTBOTTOM,
        _ => HTCLIENT,
    }
}

/// Joins the UTF-16 units `WM_CHAR` sends one by one: a high surrogate waits for its low half
/// (emoji from Win+. or an IME), a stray half is dropped.
fn utf16_char(pending_high: &mut Option<u16>, unit: u16) -> Option<char> {
    if (0xD800..0xDC00).contains(&unit) {
        *pending_high = Some(unit);
        return None;
    }
    match pending_high.take() {
        Some(high) => char::decode_utf16([high, unit]).next()?.ok(),
        None => char::from_u32(u32::from(unit)),
    }
}

/// The open-file dialog's `lpstrFilter`: `Name\0*.a;*.b\0…\0\0`, then "All files".
fn ofn_filter(filters: &[FileFilterSpec]) -> Vec<u16> {
    let mut out = String::new();
    for f in filters.iter().filter(|f| !f.extensions.is_empty()) {
        let pattern = f
            .extensions
            .iter()
            .map(|e| format!("*.{}", e.trim_start_matches('.')))
            .collect::<Vec<_>>()
            .join(";");
        out.push_str(&format!("{}\0{pattern}\0", f.name));
    }
    out.push_str("All files\0*.*\0\0");
    out.encode_utf16().collect()
}

/// Windows 11: the system's acrylic backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`); Windows 10: the
/// accent blur of `SetWindowCompositionAttribute`, which user32 exports without a header.
fn set_blur_behind(hwnd: HWND, blur: bool) -> bool {
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3;
    let kind = if blur { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&kind as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    };
    if hr >= 0 {
        return true;
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct CompositionAttribData {
        attribute: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionAttribData) -> i32;
    let user32 = to_wide("user32.dll");
    let module = unsafe { GetModuleHandleW(user32.as_ptr()) };
    if module.is_null() {
        return false;
    }
    let Some(proc) = (unsafe { GetProcAddress(module, c"SetWindowCompositionAttribute".as_ptr().cast()) }) else {
        return false;
    };
    // SAFETY: the documented-by-use signature of user32's SetWindowCompositionAttribute.
    let set_wca: SetWca = unsafe { std::mem::transmute(proc) };
    let mut policy = AccentPolicy {
        accent_state: if blur { ACCENT_ENABLE_BLURBEHIND } else { ACCENT_DISABLED },
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = CompositionAttribData {
        attribute: WCA_ACCENT_POLICY,
        data: (&mut policy as *mut AccentPolicy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    unsafe { set_wca(hwnd, &mut data) != 0 }
}

/// The files in a `CF_HDROP` handle. Does not release it.
///
/// # Safety
/// `hdrop` must be a valid `HDROP`.
unsafe fn hdrop_paths(hdrop: HDROP) -> Vec<PathBuf> {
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
    paths
}

/// Start of the `IDataObject` vtable, up to `GetData`.
#[repr(C)]
struct DataObjectVtbl {
    _query_interface: usize,
    _add_ref: usize,
    _release: usize,
    get_data: unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
}

/// The files a drag carries (`CF_HDROP`), empty for text, images and other data.
///
/// # Safety
/// `data` must be null or a live `IDataObject`.
unsafe fn data_object_paths(data: *mut c_void) -> Vec<PathBuf> {
    if data.is_null() {
        return Vec::new();
    }
    let format = FORMATETC {
        cfFormat: CF_HDROP,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    };
    // `STGMEDIUM` needs windows-sys' `Win32_System_Com_StructuredStorage`, which
    // holm-platform-windows enables for the whole build.
    // SAFETY: `data` is an IDataObject (caller); its vtable starts as declared above.
    unsafe {
        let mut medium: STGMEDIUM = std::mem::zeroed();
        let vtbl = *(data as *const *const DataObjectVtbl);
        if ((*vtbl).get_data)(data, &format, &mut medium) < 0 {
            return Vec::new();
        }
        let paths = if medium.tymed == TYMED_HGLOBAL as u32 {
            hdrop_paths(medium.u.hGlobal as HDROP)
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&mut medium);
        paths
    }
}

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IDROPTARGET: GUID = GUID::from_u128(0x00000122_0000_0000_c000_000000000046);

#[repr(C)]
struct DropTargetVtbl {
    query_interface:
        unsafe extern "system" fn(*mut DropTarget, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut DropTarget) -> u32,
    release: unsafe extern "system" fn(*mut DropTarget) -> u32,
    drag_enter:
        unsafe extern "system" fn(*mut DropTarget, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
    drag_over: unsafe extern "system" fn(*mut DropTarget, u32, POINTL, *mut u32) -> HRESULT,
    drag_leave: unsafe extern "system" fn(*mut DropTarget) -> HRESULT,
    drop: unsafe extern "system" fn(*mut DropTarget, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
}

/// OLE `IDropTarget` for one window: tells the app where a file drag is while it hovers
/// (the notch opens its Beam drop zone), not only when it is dropped. OLE calls it on the
/// UI thread (the window's STA), so the `Rc`/`Cell` state is never shared across threads.
#[repr(C)]
struct DropTarget {
    vtbl: *const DropTargetVtbl,
    refs: AtomicU32,
    hwnd: HWND,
    role: SurfaceRole,
    shared: Rc<WindowShared>,
    pending: Arc<Mutex<VecDeque<HostEvent>>>,
    /// The drag in progress carries files and the window accepts them.
    entered: Cell<bool>,
}

static DROP_TARGET_VTBL: DropTargetVtbl = DropTargetVtbl {
    query_interface: drop_target_query_interface,
    add_ref: drop_target_add_ref,
    release: drop_target_release,
    drag_enter: drop_target_drag_enter,
    drag_over: drop_target_drag_over,
    drag_leave: drop_target_drag_leave,
    drop: drop_target_drop,
};

impl DropTarget {
    /// Registers a new drop target on `hwnd`; false when OLE refuses (then `WM_DROPFILES` is used).
    fn register(
        hwnd: HWND,
        role: SurfaceRole,
        shared: Rc<WindowShared>,
        pending: Arc<Mutex<VecDeque<HostEvent>>>,
    ) -> bool {
        let target = Box::into_raw(Box::new(DropTarget {
            vtbl: &DROP_TARGET_VTBL,
            refs: AtomicU32::new(1),
            hwnd,
            role,
            shared,
            pending,
            entered: Cell::new(false),
        }));
        // SAFETY: `target` is a valid IDropTarget; OLE takes its own reference on success,
        // and ours is released right after (RevokeDragDrop in WM_DESTROY drops OLE's).
        unsafe {
            let ok = RegisterDragDrop(hwnd, target.cast()) == S_OK;
            drop_target_release(target);
            ok
        }
    }

    /// Screen point to logical client coordinates.
    fn client_pos(&self, pt: POINTL) -> (f64, f64) {
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: `p` is a valid in/out pointer.
        unsafe { ScreenToClient(self.hwnd, &mut p) };
        let scale = self.shared.scale.get();
        (f64::from(p.x) / scale, f64::from(p.y) / scale)
    }

    fn push(&self, event: HostEvent) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(event);
    }
}

unsafe extern "system" fn drop_target_query_interface(
    this: *mut DropTarget,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: OLE passes valid pointers.
    unsafe {
        let iid = &*iid;
        let known = |g: &GUID| {
            g.data1 == iid.data1
                && g.data2 == iid.data2
                && g.data3 == iid.data3
                && g.data4 == iid.data4
        };
        if known(&IID_IUNKNOWN) || known(&IID_IDROPTARGET) {
            drop_target_add_ref(this);
            *out = this.cast();
            S_OK
        } else {
            *out = ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn drop_target_add_ref(this: *mut DropTarget) -> u32 {
    // SAFETY: `this` is alive while someone holds a reference.
    unsafe { (*this).refs.fetch_add(1, Ordering::AcqRel) + 1 }
}

unsafe extern "system" fn drop_target_release(this: *mut DropTarget) -> u32 {
    // SAFETY: `this` came from `Box::into_raw` in `register`; the last release frees it.
    unsafe {
        let left = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            drop(Box::from_raw(this));
        }
        left
    }
}

/// Copy when the drag source allows it (the input effect), else refuse.
fn copy_effect(allowed: u32) -> u32 {
    if allowed & DROPEFFECT_COPY != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE }
}

unsafe extern "system" fn drop_target_drag_enter(
    this: *mut DropTarget,
    data: *mut c_void,
    _keys: u32,
    pt: POINTL,
    effect: *mut u32,
) -> HRESULT {
    // SAFETY: OLE passes a live target, data object and effect pointer.
    unsafe {
        let t = &*this;
        let paths = if t.shared.allow_drop.get() { data_object_paths(data) } else { Vec::new() };
        t.entered.set(!paths.is_empty());
        if t.entered.get() {
            let (x, y) = t.client_pos(pt);
            t.push(HostEvent::DragEnter { role: t.role, x, y, paths });
            *effect = copy_effect(*effect);
        } else {
            *effect = DROPEFFECT_NONE;
        }
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_over(
    this: *mut DropTarget,
    _keys: u32,
    pt: POINTL,
    effect: *mut u32,
) -> HRESULT {
    // SAFETY: OLE passes a live target and effect pointer.
    unsafe {
        let t = &*this;
        if t.entered.get() {
            let (x, y) = t.client_pos(pt);
            t.push(HostEvent::DragOver { role: t.role, x, y, paths: Vec::new() });
            *effect = copy_effect(*effect);
        } else {
            *effect = DROPEFFECT_NONE;
        }
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_leave(this: *mut DropTarget) -> HRESULT {
    // SAFETY: OLE passes a live target.
    let t = unsafe { &*this };
    if t.entered.replace(false) {
        t.push(HostEvent::DragLeave(t.role));
    }
    S_OK
}

unsafe extern "system" fn drop_target_drop(
    this: *mut DropTarget,
    data: *mut c_void,
    _keys: u32,
    pt: POINTL,
    effect: *mut u32,
) -> HRESULT {
    // SAFETY: OLE passes a live target, data object and effect pointer.
    unsafe {
        let t = &*this;
        let allowed = copy_effect(*effect);
        *effect = DROPEFFECT_NONE;
        if t.entered.replace(false) {
            let paths = data_object_paths(data);
            if paths.is_empty() {
                t.push(HostEvent::DragLeave(t.role));
            } else {
                let (x, y) = t.client_pos(pt);
                t.push(HostEvent::Drop { role: t.role, x, y, paths });
                *effect = allowed;
            }
        }
    }
    S_OK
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
            // WS_THICKFRAME lets the edge hit-test codes resize; WM_NCCALCSIZE hides the frame.
            SurfaceRole::HubWindow => (WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU | WS_THICKFRAME, 0),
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
        let shared = Rc::new(WindowShared {
            scale: Cell::new(actual_scale),
            size: Cell::new((spec.width.max(1), spec.height.max(1))),
            // SAFETY: system cursors need no instance and are never freed.
            cursor: Cell::new(unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) }),
            allow_drop: Cell::new(spec.allow_drop),
        });
        let ud = Box::new(WindowUserData {
            role: spec.role,
            shared: Rc::clone(&shared),
            decorations: spec.decorations,
            resizable: spec.resizable,
            min_size: spec.min_size,
            fullscreen: Arc::clone(&fullscreen_flag),
            pending: Arc::clone(&self.pending_events),
            pointer_inside: false,
            high_surrogate: None,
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
        }
        let ole_drop = DropTarget::register(
            hwnd,
            spec.role,
            Rc::clone(&shared),
            Arc::clone(&self.pending_events),
        );
        unsafe {
            if !ole_drop && spec.allow_drop {
                DragAcceptFiles(hwnd, 1);
            }
            // Clipboard history, password wipe and 2FA codes listen through the notch.
            if spec.role == SurfaceRole::OverlayNotch {
                AddClipboardFormatListener(hwnd);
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
        let native = NativeWindow::win32(hwnd as isize, Some(self.hinstance))
            .unwrap_or(NativeWindow::Headless);
        self.windows.insert(
            role,
            Win32Window {
                hwnd,
                hinstance: self.hinstance,
                spec,
                shared,
                ole_drop,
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

            let scale = win.shared.scale.get();
            let mut pt = POINT {
                x: (x * scale).round() as i32,
                y: (y * scale).round() as i32,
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
        request: u64,
    ) {
        let paths = self.pick_files_modal(parent, options);
        self.pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::FilesPicked { request, paths });
    }

    fn quit(&mut self) {
        self.quit = true;
        self.waker.wake();
    }
}

impl Win32Session {
    /// `GetOpenFileNameW`: modal, it runs its own message loop until the user answers.
    fn pick_files_modal(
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
        let filter_w = ofn_filter(&options.filters);
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        if !options.title.is_empty() {
            ofn.lpstrTitle = title_w.as_ptr();
        }
        ofn.lpstrFilter = filter_w.as_ptr();
        ofn.nFilterIndex = 1;
        // NOCHANGEDIR: relative paths elsewhere in the app keep meaning the same folder.
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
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
        // Icon 1 is the exe's own (build.rs embeds Holm.App/Assets/notch.ico); null: default icon.
        // SAFETY: LR_SHARED icons belong to the system and are never destroyed by us.
        let icon = |cx, cy| unsafe {
            LoadImageW(
                hinstance as _,
                1 as _,
                IMAGE_ICON,
                GetSystemMetrics(cx),
                GetSystemMetrics(cy),
                LR_DEFAULTCOLOR | LR_SHARED,
            )
        };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0x0008, // CS_DBLCLKS
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance as _,
            hIcon: icon(SM_CXICON, SM_CYICON),
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon(SM_CXSMICON, SM_CYSMICON),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_char_joins_surrogate_pairs() {
        let mut high = None;
        let units: Vec<u16> = "a😀é".encode_utf16().collect();
        let got: String = units.iter().filter_map(|&u| utf16_char(&mut high, u)).collect();
        assert_eq!(got, "a😀é");
        // A lone low half, or a high half followed by a normal unit, yields nothing broken.
        assert_eq!(utf16_char(&mut high, 0xDE00), None);
        assert_eq!(utf16_char(&mut high, 0xD83D), None);
        assert_eq!(utf16_char(&mut high, u16::from(b'x')), None);
        assert_eq!(utf16_char(&mut high, u16::from(b'y')), Some('y'));
    }

    #[test]
    fn resize_hit_matches_the_hub_grips() {
        let hit = |x, y| resize_hit(x, y, 800, 600, 6, 12);
        assert_eq!(hit(0, 0), HTTOPLEFT);
        assert_eq!(hit(11, 11), HTTOPLEFT);
        assert_eq!(hit(799, 0), HTTOPRIGHT);
        assert_eq!(hit(0, 599), HTBOTTOMLEFT);
        assert_eq!(hit(799, 599), HTBOTTOMRIGHT);
        assert_eq!(hit(3, 300), HTLEFT);
        assert_eq!(hit(796, 300), HTRIGHT);
        assert_eq!(hit(400, 5), HTTOP);
        assert_eq!(hit(400, 594), HTBOTTOM);
        assert_eq!(hit(400, 300), HTCLIENT);
        assert_eq!(hit(6, 300), HTCLIENT);
    }

    #[test]
    fn ofn_filter_lists_patterns_then_all_files() {
        let f = ofn_filter(&[FileFilterSpec {
            name: "Images".to_string(),
            extensions: vec!["png".to_string(), ".jpg".to_string()],
        }]);
        assert_eq!(
            String::from_utf16(&f).unwrap(),
            "Images\0*.png;*.jpg\0All files\0*.*\0\0"
        );
    }
}

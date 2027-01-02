//! C.2: the Holm windows. The program makes each window with `winit` and hands its handle to `attach`; the backend
//! sets the styles, subclasses the window and, for the notch and its kin, presents pixels with one
//! `UpdateLayeredWindowIndirect` (`overlay-window.md` step 3, conflicts 1 and 2).
//!
//! Locks: the subclass procedure runs on the main thread inside system calls made from here (`ShowWindow`,
//! `SetWindowPos`, `UpdateLayeredWindowIndirect` send `WM_WINDOWPOSCHANGED` at once), so no lock of `wins` is held
//! across a system call. The presenter state (`pres`) is never touched by the subclass.

use std::ffi::c_void;
use std::sync::{Arc, OnceLock, Weak};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, CreateRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, HDC, HGDIOBJ, SelectObject, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use holm_platform::{PlatformEvent, Rect, WindowId, WindowKind};

use crate::pure::present::Bitmap;

use super::WindowsPlatform;

/// What `present` answers (`overlay-window.md` *The presenter is not an effect*); Windows never answers `NotYet`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    Done,
    Failed,
}

/// One attached window, as the subclass and the calls see it.
#[derive(Clone, Copy)]
pub(super) struct Win {
    hwnd: isize,
    kind: WindowKind,
    /// Extended styles of the kind, set again at every `Show` and `ReassertKinds`.
    ex: u32,
    shown: bool,
    /// `TakeKeyboard` under way: `WM_MOUSEACTIVATE` may activate.
    taking: bool,
    held: bool,
    size_state: (bool, bool),
}

/// The presenter of one window: its box, the bitmap and the DIB section handed to the system.
#[derive(Default)]
pub(super) struct Pres {
    placed: Option<Rect>,
    hit: Option<Rect>,
    bmp: Bitmap,
    dib: Option<Dib>,
    show_pending: bool,
    done_once: bool,
}

struct Dib {
    dc: isize,
    bitmap: isize,
    old: isize,
    bits: usize,
    w: i32,
    h: i32,
}

// SAFETY: the handles and the bits pointer are used only on the main thread, under the `pres` lock.
unsafe impl Send for Dib {}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let dc = HDC(self.dc as *mut c_void);
            SelectObject(dc, HGDIOBJ(self.old as *mut c_void));
            let _ = DeleteObject(HGDIOBJ(self.bitmap as *mut c_void));
            let _ = DeleteDC(dc);
        }
    }
}

fn dib(w: i32, h: i32) -> Option<Dib> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap.into());
        Some(Dib {
            dc: dc.0 as isize,
            bitmap: bitmap.0 as isize,
            old: old.0 as isize,
            bits: bits as usize,
            w,
            h,
        })
    }
}

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut c_void)
}

/// Kinds drawn by the presenter, with the notch's `WM_MOUSEACTIVATE` answer where `WS_EX_NOACTIVATE` is set.
fn presented(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::Overlay | WindowKind::Badge | WindowKind::Menu | WindowKind::Tooltip
    )
}

fn taskbar_created() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// The subclassed windows by handle: backend, id and the procedure before ours. A plain `GWLP_WNDPROC` swap, because
/// `SetWindowSubclass` by name needs the common controls 6 manifest.
type Hooked = (Weak<WindowsPlatform>, WindowId, isize);
static HOOKED: std::sync::Mutex<Vec<(isize, Hooked)>> = std::sync::Mutex::new(Vec::new());

fn hooked(h: isize) -> Option<Hooked> {
    HOOKED
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.0 == h)
        .map(|e| e.1.clone())
}

/// Puts the old procedure back, if ours is still the one in force.
fn unhook(h: isize) {
    let mut all = HOOKED.lock().unwrap();
    if let Some(i) = all.iter().position(|e| e.0 == h) {
        let (_, (_, _, old)) = all.remove(i);
        unsafe { SetWindowLongPtrW(hwnd(h), GWLP_WNDPROC, old) };
    }
}

impl WindowsPlatform {
    fn win(&self, id: WindowId) -> Option<Win> {
        self.wins.lock().unwrap().get(&id).copied()
    }

    fn edit(&self, id: WindowId, f: impl FnOnce(&mut Win)) {
        if let Some(w) = self.wins.lock().unwrap().get_mut(&id) {
            f(w);
        }
    }

    /// C.2 `attach(WindowId, WindowKind, handle, owner)`, on the main thread, before the window is first shown.
    pub fn attach(
        self: &Arc<Self>,
        id: WindowId,
        kind: WindowKind,
        handle: isize,
        owner: Option<isize>,
    ) -> Result<(), &'static str> {
        let h = hwnd(handle);
        if handle == 0 || !unsafe { IsWindow(Some(h)) }.as_bool() {
            return Err("no window");
        }
        let of_notch = owner.is_some() && owner == self.win(WindowId::Notch).map(|w| w.hwnd);
        let base = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let ex = match kind {
            WindowKind::Overlay | WindowKind::Badge => Some(base | WS_EX_NOACTIVATE),
            WindowKind::Menu if of_notch => Some(base | WS_EX_NOACTIVATE),
            WindowKind::Menu => Some(base),
            WindowKind::Tooltip => Some(base | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT),
            WindowKind::Picker => Some(WS_EX_TOOLWINDOW | WS_EX_TOPMOST),
            WindowKind::Normal | WindowKind::Viewer | WindowKind::Call => None,
        };
        unsafe {
            if let Some(ex) = ex {
                SetWindowLongPtrW(h, GWL_STYLE, WS_POPUP.0 as isize);
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex.0 as isize);
                if let Some(o) = owner {
                    SetWindowLongPtrW(h, GWLP_HWNDPARENT, o);
                }
                // `WS_EX_TOPMOST` is set by the z-order, not by the style value.
                let f = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, f);
            }
        }
        unhook(handle);
        let old = unsafe {
            SetWindowLongPtrW(
                h,
                GWLP_WNDPROC,
                subclass as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT as usize
                    as isize,
            )
        };
        if old == 0 {
            return Err("subclass refused");
        }
        HOOKED
            .lock()
            .unwrap()
            .push((handle, (Arc::downgrade(self), id, old)));
        let ex = ex.map_or(0, |e| e.0);
        let w = Win {
            hwnd: handle,
            kind,
            ex,
            shown: false,
            taking: false,
            held: false,
            size_state: (false, false),
        };
        self.wins.lock().unwrap().insert(id, w);
        self.pres.lock().unwrap().insert(id, Pres::default());
        taskbar_created();
        Ok(())
    }

    /// Styles of the kind again and topmost, without showing or activating.
    fn kinds(&self, w: &Win) {
        if w.ex == 0 {
            return;
        }
        let h = hwnd(w.hwnd);
        unsafe {
            SetWindowLongPtrW(h, GWL_EXSTYLE, w.ex as isize);
            let _ = SetWindowPos(
                h,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub(super) fn ov_show(&self, id: WindowId) {
        let Some(w) = self.win(id) else { return };
        self.edit(id, |w| w.shown = true);
        let h = hwnd(w.hwnd);
        if presented(w.kind) {
            self.kinds(&w);
            {
                let mut all = self.pres.lock().unwrap();
                let p = all.entry(id).or_default();
                if !p.done_once {
                    p.show_pending = true;
                    return;
                }
            }
            let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
        } else if w.kind == WindowKind::Picker {
            self.kinds(&w);
            let _ = unsafe { ShowWindow(h, SW_SHOW) };
        } else {
            unsafe {
                let _ = ShowWindow(h, SW_SHOW);
                let _ = SetForegroundWindow(h);
            }
        }
    }

    pub(super) fn ov_hide(&self, id: WindowId) {
        let Some(w) = self.win(id) else { return };
        self.edit(id, |w| w.shown = false);
        if let Some(p) = self.pres.lock().unwrap().get_mut(&id) {
            p.show_pending = false;
        }
        let _ = unsafe { ShowWindow(hwnd(w.hwnd), SW_HIDE) };
    }

    /// `ReassertKinds` and the `TaskbarCreated` message: the kinds of every shown window again.
    pub(super) fn ov_reassert(&self) {
        let shown: Vec<Win> = self
            .wins
            .lock()
            .unwrap()
            .values()
            .filter(|w| w.shown)
            .copied()
            .collect();
        shown.iter().for_each(|w| self.kinds(w));
    }

    /// `Place`: presenter windows move at once when the size stays; a new size comes with the next present.
    pub(super) fn ov_place(&self, id: WindowId, r: Rect) {
        let Some(w) = self.win(id) else { return };
        let h = hwnd(w.hwnd);
        if presented(w.kind) {
            let same = {
                let mut all = self.pres.lock().unwrap();
                let p = all.entry(id).or_default();
                p.placed = Some(r);
                p.done_once && (p.bmp.w, p.bmp.h) == (r.width, r.height)
            };
            if same {
                let f = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = unsafe { SetWindowPos(h, None, r.x, r.y, 0, 0, f) };
            }
        } else {
            let f = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.width, r.height, f) };
        }
    }

    /// `SetHitRect`: the window region; refused for an empty rectangle or when the system says no (the old stays).
    pub(super) fn ov_hit(&self, id: WindowId, r: Rect) {
        let Some(w) = self.win(id) else { return };
        let ok = !r.is_empty()
            && unsafe {
                let rgn = CreateRectRgn(r.x, r.y, r.x + r.width, r.y + r.height);
                let set = !rgn.is_invalid() && SetWindowRgn(hwnd(w.hwnd), Some(rgn), true) != 0;
                if !set && !rgn.is_invalid() {
                    let _ = DeleteObject(rgn.into());
                }
                set
            };
        if ok {
            self.pres.lock().unwrap().entry(id).or_default().hit = Some(r);
        }
        self.send(PlatformEvent::HitAreaSet(id, ok));
    }

    /// `TakeKeyboard`: no-activate lifted, `SetForegroundWindow`; a refusal puts the style back.
    pub(super) fn ov_take(&self, id: WindowId) {
        let Some(w) = self.win(id) else { return };
        let h = hwnd(w.hwnd);
        self.edit(id, |w| w.taking = true);
        let ok = unsafe {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (w.ex & !WS_EX_NOACTIVATE.0) as isize);
            SetForegroundWindow(h).as_bool()
        };
        self.edit(id, |w| {
            w.taking = false;
            w.held = ok;
        });
        if !ok {
            unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, w.ex as isize) };
        }
        self.send(PlatformEvent::KeyboardGranted(id, ok));
    }

    /// `GiveKeyboard`: only no-activate back; the notch stays the front window until the user clicks elsewhere.
    pub(super) fn ov_give(&self, id: WindowId) {
        let Some(w) = self.win(id) else { return };
        self.edit(id, |w| w.held = false);
        if w.ex != 0 {
            unsafe { SetWindowLongPtrW(hwnd(w.hwnd), GWL_EXSTYLE, w.ex as isize) };
        }
    }

    pub(super) fn ov_raise(&self, id: WindowId) {
        if let Some(w) = self.win(id) {
            let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(hwnd(w.hwnd), Some(HWND_TOPMOST), 0, 0, 0, 0, f) };
        }
    }

    /// `Destroy(WindowId)`: subclass and presenter go; the program then drops the `winit` window.
    pub(super) fn ov_destroy(&self, id: WindowId) {
        let w = self.wins.lock().unwrap().remove(&id);
        self.pres.lock().unwrap().remove(&id);
        if let Some(w) = w {
            unhook(w.hwnd);
        }
    }

    /// `present(buffer, offset, changed rectangles)` (C.2): `buffer` premultiplied BGRA of `area`'s size, `area` its
    /// place in the box of the last `Place`, `changed` relative to the buffer. Place, size and picture in one call.
    pub fn present(&self, id: WindowId, buffer: &[u8], area: Rect, changed: &[Rect]) -> Presented {
        let Some(w) = self.win(id) else {
            return Presented::Failed;
        };
        let show = {
            let mut all = self.pres.lock().unwrap();
            let Some(p) = all.get_mut(&id) else {
                return Presented::Failed;
            };
            let Some(placed) = p.placed else {
                return Presented::Failed;
            };
            let Some(dirty) =
                p.bmp
                    .compose(placed.width, placed.height, buffer, area, changed, p.hit)
            else {
                return Presented::Failed;
            };
            if p.dib
                .as_ref()
                .is_none_or(|d| (d.w, d.h) != (placed.width, placed.height))
            {
                p.dib = dib(placed.width, placed.height);
            }
            let Some(d) = &p.dib else {
                return Presented::Failed;
            };
            // The DIB follows the bitmap row by row, only where it changed (a new DIB gets all of it).
            let fresh = p.bmp.px.len();
            let dirty = if dirty.is_empty() {
                Rect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                }
            } else {
                dirty
            };
            unsafe {
                let bits = std::slice::from_raw_parts_mut(d.bits as *mut u8, fresh);
                for y in dirty.y..dirty.y + dirty.height {
                    let s = ((y * placed.width + dirty.x) * 4) as usize;
                    let n = (dirty.width * 4) as usize;
                    bits[s..s + n].copy_from_slice(&p.bmp.px[s..s + n]);
                }
                let _ = GdiFlush();
            }
            let pos = POINT {
                x: placed.x,
                y: placed.y,
            };
            let size = SIZE {
                cx: placed.width,
                cy: placed.height,
            };
            let src = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let rc = RECT {
                left: dirty.x,
                top: dirty.y,
                right: dirty.x + dirty.width,
                bottom: dirty.y + dirty.height,
            };
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: HDC::default(),
                pptDst: &pos,
                psize: &size,
                hdcSrc: HDC(d.dc as *mut c_void),
                pptSrc: &src,
                crKey: Default::default(),
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: if dirty.is_empty() {
                    std::ptr::null()
                } else {
                    &rc
                },
            };
            if !unsafe { UpdateLayeredWindowIndirect(hwnd(w.hwnd), &info) }.as_bool() {
                return Presented::Failed;
            }
            p.done_once = true;
            std::mem::take(&mut p.show_pending)
        };
        if show {
            let _ = unsafe { ShowWindow(hwnd(w.hwnd), SW_SHOWNOACTIVATE) };
        }
        Presented::Done
    }

    /// The bitmap of the last present (tests).
    #[cfg(test)]
    pub(super) fn presented_pixels(&self, id: WindowId) -> Option<(i32, i32, Vec<u8>)> {
        let all = self.pres.lock().unwrap();
        all.get(&id).map(|p| (p.bmp.w, p.bmp.h, p.bmp.px.clone()))
    }

    fn on_message(&self, id: WindowId, h: HWND, msg: u32, wp: WPARAM) -> Option<LRESULT> {
        let w = self.win(id)?;
        match msg {
            WM_MOUSEACTIVATE if w.ex & WS_EX_NOACTIVATE.0 != 0 && !w.taking => {
                return Some(LRESULT(MA_NOACTIVATE as isize));
            }
            WM_KILLFOCUS if w.held => {
                self.edit(id, |w| w.held = false);
                if w.ex != 0 {
                    unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, w.ex as isize) };
                }
                self.send(PlatformEvent::KeyboardGone(id));
            }
            WM_WINDOWPOSCHANGED if id != WindowId::Notch => {
                let mut r = RECT::default();
                let visible = unsafe { IsWindowVisible(h) }.as_bool();
                let bounds =
                    (visible && unsafe { GetWindowRect(h, &mut r) }.is_ok()).then(|| Rect {
                        x: r.left,
                        y: r.top,
                        width: r.right - r.left,
                        height: r.bottom - r.top,
                    });
                self.send(PlatformEvent::WindowBounds(id, bounds));
            }
            WM_SIZE
                if matches!(
                    w.kind,
                    WindowKind::Normal | WindowKind::Viewer | WindowKind::Call
                ) =>
            {
                let now = (wp.0 as u32 == SIZE_MINIMIZED, wp.0 as u32 == SIZE_MAXIMIZED);
                if now != w.size_state {
                    self.edit(id, |w| w.size_state = now);
                    self.send(PlatformEvent::WindowState {
                        window: id,
                        minimized: now.0,
                        maximized: now.1,
                    });
                }
            }
            WM_NCDESTROY => {
                // No `Destroy` asked for this: the system destroyed the window (F2).
                self.wins.lock().unwrap().remove(&id);
                self.pres.lock().unwrap().remove(&id);
                self.send(PlatformEvent::WindowLost(id));
            }
            m if m == taskbar_created() => self.ov_reassert(),
            _ => {}
        }
        None
    }
}

unsafe extern "system" fn subclass(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some((me, id, old)) = hooked(h.0 as isize) else {
        return unsafe { DefWindowProcW(h, msg, wp, lp) };
    };
    if msg == WM_NCDESTROY {
        unhook(h.0 as isize);
    }
    if let Some(r) = me.upgrade().and_then(|p| p.on_message(id, h, msg, wp)) {
        return r;
    }
    // SAFETY: `old` is the window procedure `GWLP_WNDPROC` gave before ours.
    let old: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(old) };
    unsafe { CallWindowProcW(old, h, msg, wp, lp) }
}

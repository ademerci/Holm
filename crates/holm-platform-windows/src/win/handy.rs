//! Handy (WIN-041, WIN-042, C.20): finding and starting it, and seeing it listen while `Dictation` is wanted. The
//! window hooks live on the system events thread (its message loop delivers them); the state is that thread's.

use std::cell::RefCell;
use std::path::PathBuf;

use holm_platform::PlatformEvent;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, PWSTR};

use super::WindowsPlatform;
use super::calls;
use crate::pure::handy;

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Handy";
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
/// The 1 s check while listening, a timer on window *H*.
pub const TIMER: usize = 2;

fn plain_file(p: &str) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file())
}

/// Where Handy is (10.2), `None` if it is not installed.
pub fn find() -> Option<String> {
    handy::find(
        calls::reg_get_string(UNINSTALL, "InstallLocation").as_deref(),
        calls::reg_get_string(UNINSTALL, "DisplayIcon").as_deref(),
        std::env::var("LOCALAPPDATA").ok().as_deref(),
        plain_file,
    )
}

/// `Job(FindHandy)`: `HandyFound`, and `HandyOverlayOff` when Handy's bar is off.
pub fn find_events() -> Vec<PlatformEvent> {
    let mut out = vec![PlatformEvent::HandyFound(find().map(PathBuf::from))];
    if let Ok(appdata) = std::env::var("APPDATA")
        && let Ok(b) = std::fs::read(format!(r"{appdata}\com.pais.handy\settings_store.json"))
        && handy::overlay_off(&b) == Some(true)
    {
        out.push(PlatformEvent::HandyOverlayOff);
    }
    out
}

/// `StartHandy(path)` (10.3): hidden, no shell, with `--start-hidden`. False when it was not started.
pub fn start(path: &str) -> bool {
    if !handy::may_start(calls::runs("handy"), find().as_deref(), path) {
        return false;
    }
    let app = calls::wide(path);
    let mut line = calls::wide(&format!("\"{path}\" --start-hidden"));
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let ok = unsafe {
        CreateProcessW(
            PCWSTR(app.as_ptr()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        )
    }
    .is_ok();
    if ok {
        unsafe {
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        }
    }
    ok
}

/// The listening state of the system events thread.
#[derive(Default)]
struct Watch {
    p: Option<std::sync::Arc<WindowsPlatform>>,
    h: isize,
    hook: Option<HWINEVENTHOOK>,
    location: Option<HWINEVENTHOOK>,
    bar: Option<isize>,
}

thread_local! {
    static W: RefCell<Watch> = RefCell::default();
}

/// Whether a window is Handy's bar; the title is read with `SendMessageTimeoutW` so a hanging Handy never blocks.
fn is_bar(w: HWND) -> bool {
    let mut class = [0u16; 65];
    let n = unsafe { GetClassNameW(w, &mut class) }.max(0) as usize;
    if String::from_utf16_lossy(&class[..n]) != "Tauri Window" {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
    let Some(program) = calls::process_name(pid) else {
        return false;
    };
    let mut title = [0u16; 65];
    let mut got = 0usize;
    let r = unsafe {
        SendMessageTimeoutW(
            w,
            WM_GETTEXT,
            WPARAM(title.len()),
            LPARAM(title.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut got),
        )
    };
    if r.0 == 0 {
        return false;
    }
    handy::is_bar(&class[..n], &title[..got.min(64)], &program)
}

fn visible(w: HWND) -> bool {
    unsafe { IsWindow(Some(w)).as_bool() && IsWindowVisible(w).as_bool() }
}

fn on_screen(w: HWND) -> bool {
    !unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// Starts or ends the watch to match `on` (called on the system events thread).
pub fn sync(p: &std::sync::Arc<WindowsPlatform>, h: HWND, on: bool) {
    let started = W.with(|w| {
        let mut w = w.borrow_mut();
        if on && w.hook.is_none() {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_HIDE,
                    None,
                    Some(event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if hook.is_invalid() {
                p.log("window hook", calls::last_error());
                return false;
            }
            *w = Watch {
                p: Some(p.clone()),
                h: h.0 as isize,
                hook: Some(hook),
                ..Default::default()
            };
            true
        } else {
            if !on && let Some(hook) = w.hook.take() {
                unsafe {
                    let _ = UnhookWinEvent(hook);
                }
                end_listening(&mut w, false);
                w.p = None;
            }
            false
        }
    });
    // A bar there already at the start of the topic: one `EnumWindows`.
    if started {
        let _ = unsafe { EnumWindows(Some(each), LPARAM(0)) };
    }
}

unsafe extern "system" fn each(w: HWND, _: LPARAM) -> BOOL {
    if visible(w) && is_bar(w) {
        found(w);
        return BOOL(0);
    }
    BOOL(1)
}

/// The bar became visible: listening, a location hook for Handy's process only, the 1 s check.
fn found(bar: HWND) {
    W.with(|w| {
        let mut w = w.borrow_mut();
        let Some(p) = w.p.clone() else { return };
        if w.bar.is_none() {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(bar, Some(&mut pid)) };
            let loc = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(event),
                    pid,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            w.location = (!loc.is_invalid()).then_some(loc);
            unsafe { SetTimer(Some(HWND(w.h as *mut _)), TIMER, 1000, None) };
            w.bar = Some(bar.0 as isize);
            p.send(PlatformEvent::HandyListening(true));
        } else if on_screen(bar) {
            // Found back on a screen: the core answers with `MoveHandyBar` again.
            p.send(PlatformEvent::HandyListening(true));
        }
    });
}

fn end_listening(w: &mut Watch, send: bool) {
    if w.bar.take().is_some() {
        if let Some(l) = w.location.take() {
            unsafe {
                let _ = UnhookWinEvent(l);
            }
        }
        unsafe {
            let _ = KillTimer(Some(HWND(w.h as *mut _)), TIMER);
        }
        if send && let Some(p) = &w.p {
            p.send(PlatformEvent::HandyListening(false));
        }
    }
}

/// The 1 s check: the bar still exists and is visible.
pub fn tick() {
    W.with(|w| {
        let mut w = w.borrow_mut();
        if let Some(b) = w.bar
            && !visible(HWND(b as *mut _))
        {
            end_listening(&mut w, true);
        }
    });
}

/// `MoveHandyBar`: to (−32000, −32000), size, order and focus unchanged, asynchronously; never hidden or closed.
pub fn move_bar() {
    let bar = W.with(|w| w.borrow().bar);
    if let Some(b) = bar {
        let _ = unsafe {
            SetWindowPos(
                HWND(b as *mut _),
                None,
                -32000,
                -32000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
        };
    }
}

unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    ev: u32,
    win: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != 0 || child != 0 || win.is_invalid() {
        return;
    }
    let bar = W.with(|w| w.borrow().bar);
    match ev {
        EVENT_OBJECT_SHOW if bar.is_none() && is_bar(win) => found(win),
        EVENT_OBJECT_LOCATIONCHANGE if bar == Some(win.0 as isize) && visible(win) => found(win),
        EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY if bar == Some(win.0 as isize) => {
            W.with(|w| end_listening(&mut w.borrow_mut(), true))
        }
        _ => {}
    }
}

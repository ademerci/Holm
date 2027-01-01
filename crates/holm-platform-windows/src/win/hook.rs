//! The input hook thread (B.3, C.4): `WH_KEYBOARD_LL` for Caps Lock, taken media keys and the Escape grab,
//! `WH_MOUSE_LL` for the click watch. The procedures read two atomics, call `keys::decide` and post; the system events
//! thread turns the posts into events. The thread starts when a cause appears and ends itself when none is left.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use holm_base::msg::WorkerId;
use holm_platform::{Button, Cap, Capability, PlatformEvent};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId,
    SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{WindowsPlatform, sys};
use crate::pure::keys::{self, Post, T_MOUSE};

/// Posted to window *H*: `wParam` is the kind (low byte), the key (second byte) and the repeat flag (third byte);
/// `lParam` the point of a click.
pub const HOOK: u32 = WM_APP + 4;
const K_MEDIA: usize = 1;
const K_CAPS: usize = 2;
const K_ESCAPE: usize = 3;
const K_LEFT: usize = 4;
const K_RIGHT: usize = 5;
const K_POLL: usize = 6;

/// Posted to the hook thread: look at the table again / clear all marks (desktop switch, unlock, resume).
const CHECK: u32 = WM_APP + 1;
const CLEAR: u32 = WM_APP + 2;

/// `HookTable` (written by the main thread) and `HookState` (written by the keyboard procedure only).
static TABLE: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU64 = AtomicU64::new(0);
/// Window *H*, where the procedures post.
static SYS: AtomicIsize = AtomicIsize::new(0);
/// The hook thread's id; 0 while it is not running, `STARTING` between its start and its first message loop.
static TID: AtomicU32 = AtomicU32::new(0);
const STARTING: u32 = u32::MAX;
/// Orders the thread's exit against a new start; never taken in a procedure.
static LIFE: Mutex<()> = Mutex::new(());
/// Each `WatchClicks(true)` adds one; a refused mouse hook is tried again only on a new arming.
static ARMED: AtomicU32 = AtomicU32::new(0);

fn keyboard_wanted(t: u64) -> bool {
    t & !T_MOUSE != 0
}

/// Sets the bits of `mask` to `on` (all of `mask` in `value`), then starts or pokes the thread.
pub fn set(p: &WindowsPlatform, mask: u64, value: u64) {
    let old = TABLE.load(Ordering::Acquire);
    let new = (old & !mask) | (value & mask);
    TABLE.store(new, Ordering::Release);
    if new & T_MOUSE != 0 && old & T_MOUSE == 0 {
        ARMED.fetch_add(1, Ordering::AcqRel);
    }
    if let Some(h) = p.hwnd() {
        SYS.store(h.0 as isize, Ordering::Release);
    }
    let _life = LIFE.lock().unwrap();
    match TID.load(Ordering::Acquire) {
        0 if new != 0 => {
            TID.store(STARTING, Ordering::Release);
            let me = p.me.upgrade();
            p.threads
                .spawn(WorkerId::Keyboard, 64 * 1024, Box::new(move || run(me)));
        }
        0 | STARTING => {}
        tid => {
            let _ = unsafe { PostThreadMessageW(tid, CHECK, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// On unlock and resume (posted by *H*): a release may have been lost.
pub fn clear_marks() {
    let tid = TID.load(Ordering::Acquire);
    if tid != 0 && tid != STARTING {
        let _ = unsafe { PostThreadMessageW(tid, CLEAR, WPARAM(0), LPARAM(0)) };
    }
}

fn post(kind: usize, key: usize, repeat: bool, lp: isize) {
    let h = SYS.load(Ordering::Acquire);
    if h != 0 {
        let wp = kind | key << 8 | (repeat as usize) << 16;
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), HOOK, WPARAM(wp), LPARAM(lp)) };
    }
}

fn point(x: i32, y: i32) -> isize {
    ((x as u32 as u64) << 32 | y as u32 as u64) as isize
}

fn unpoint(lp: isize) -> (i32, i32) {
    ((lp as u64 >> 32) as u32 as i32, lp as u64 as u32 as i32)
}

/// Rule 1 of B.3: two atomics, `decide`, at most two posts. A panic is caught here and the key passed on (T14).
unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let swallow = std::panic::catch_unwind(|| {
            // SAFETY: with `HC_ACTION` the system hands a `KBDLLHOOKSTRUCT`.
            let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let old = STATE.load(Ordering::Relaxed);
            let (swallow, what, new) =
                keys::decide(TABLE.load(Ordering::Acquire), old, k.vkCode, down);
            STATE.store(new, Ordering::Relaxed);
            match what {
                Some(Post::MediaKey(m, repeat)) => post(K_MEDIA, m as usize, repeat, 0),
                Some(Post::CapsDown) => post(K_CAPS, 0, false, 0),
                Some(Post::Escape) => post(K_ESCAPE, 0, false, 0),
                None => {}
            }
            if keys::any_taken(old) && !keys::any_taken(new) {
                let _ = unsafe {
                    PostThreadMessageW(GetCurrentThreadId(), CHECK, WPARAM(0), LPARAM(0))
                };
            }
            swallow
        })
        .unwrap_or(false);
        if swallow {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && TABLE.load(Ordering::Acquire) & T_MOUSE != 0 {
        let kind = match wp.0 as u32 {
            WM_LBUTTONDOWN => K_LEFT,
            WM_RBUTTONDOWN => K_RIGHT,
            _ => 0,
        };
        if kind != 0 {
            // SAFETY: with `HC_ACTION` the system hands an `MSLLHOOKSTRUCT`.
            let m = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
            post(kind, 0, false, point(m.pt.x, m.pt.y));
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn desktop(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), CLEAR, WPARAM(0), LPARAM(0)) };
}

fn run(p: Option<std::sync::Arc<WindowsPlatform>>) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // makes the queue before the id is known
        TID.store(GetCurrentThreadId(), Ordering::Release);
        let desk = SetWinEventHook(
            EVENT_SYSTEM_DESKTOPSWITCH,
            EVENT_SYSTEM_DESKTOPSWITCH,
            None,
            Some(desktop),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let mut kb: Option<HHOOK> = None;
        let mut ms: Option<HHOOK> = None;
        let mut tried = 0u32;
        // A refused keyboard hook is tried again at the next table change only (D: hooks, `Failed`).
        let mut kb_failed = false;
        loop {
            let t = TABLE.load(Ordering::Acquire);
            let taken = keys::any_taken(STATE.load(Ordering::Relaxed));
            match ((keyboard_wanted(t) && !kb_failed) || taken, kb) {
                (true, None) => match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0) {
                    Ok(h) => kb = Some(h),
                    Err(_) => {
                        kb_failed = true;
                        if let Some(p) = &p {
                            p.log("keyboard hook", super::calls::last_error());
                        }
                    }
                },
                (false, Some(h)) => {
                    let _ = UnhookWindowsHookEx(h);
                    kb = None;
                }
                _ => {}
            }
            let armed = ARMED.load(Ordering::Acquire);
            match (t & T_MOUSE != 0, ms) {
                (true, None) if armed != tried => {
                    tried = armed;
                    match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0) {
                        Ok(h) => {
                            ms = Some(h);
                            if let Some(p) = &p {
                                p.set_cap(Cap::ClickWatch, Capability::Available);
                            }
                        }
                        Err(_) => {
                            if let Some(p) = &p {
                                p.log("mouse hook", super::calls::last_error());
                                p.set_cap(Cap::ClickWatch, Capability::Limited("clicks by poll"));
                            }
                            post(K_POLL, 0, false, 0);
                        }
                    }
                }
                (false, Some(h)) => {
                    let _ = UnhookWindowsHookEx(h);
                    ms = None;
                }
                _ => {}
            }
            if kb.is_none() && ms.is_none() {
                let _life = LIFE.lock().unwrap();
                let t = TABLE.load(Ordering::Acquire);
                let wanted = (keyboard_wanted(t) && !kb_failed)
                    || (t & T_MOUSE != 0 && ARMED.load(Ordering::Acquire) != tried);
                if !wanted {
                    TID.store(0, Ordering::Release);
                    break;
                }
                continue;
            }
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                break;
            }
            match m.message {
                CLEAR => STATE.store(0, Ordering::Relaxed),
                CHECK => kb_failed = false,
                _ => {}
            }
        }
        for h in [kb, ms].into_iter().flatten() {
            let _ = UnhookWindowsHookEx(h);
        }
        if !desk.is_invalid() {
            let _ = UnhookWinEvent(desk);
        }
        let _life = LIFE.lock().unwrap();
        if TID.load(Ordering::Acquire) == GetCurrentThreadId() {
            TID.store(0, Ordering::Release);
        }
    }
}

/// On the system events thread: one post of a procedure becomes one event.
pub fn on_post(p: &WindowsPlatform, wp: usize, lp: isize) {
    let kind = wp & 0xFF;
    match kind {
        K_MEDIA => {
            if let Some(&k) = keys::ALL_KEYS.get(wp >> 8 & 0xFF) {
                p.send(PlatformEvent::MediaKey(k, wp >> 16 & 1 != 0));
            }
        }
        // The toggle is read 60 ms later, on this thread (C.4, T14).
        K_CAPS => sys::after(Duration::from_millis(60), || {
            let on = caps_state();
            if let Some(p) = sys::platform() {
                p.send(PlatformEvent::CapsLock(on));
            }
        }),
        K_ESCAPE => p.send(PlatformEvent::EscapePressed),
        K_LEFT | K_RIGHT => {
            let (x, y) = unpoint(lp);
            click(
                p,
                if kind == K_LEFT {
                    Button::Left
                } else {
                    Button::Right
                },
                x,
                y,
            );
        }
        K_POLL => poll(buttons()),
        _ => {}
    }
}

/// `GetKeyState` answers from this thread's own input state, which no keyboard input reaches; joined for a moment to
/// the input of the front window's thread it reads the real toggle (T14).
fn caps_state() -> bool {
    unsafe {
        let me = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let joined = front != 0 && front != me && AttachThreadInput(me, front, true).as_bool();
        let on = GetKeyState(keys::VK_CAPITAL as i32) & 1 != 0;
        if joined {
            let _ = AttachThreadInput(me, front, false);
        }
        on
    }
}

/// `WindowFromPoint`: a window of Holm's process is `in_holm`; no window, no event.
fn click(p: &WindowsPlatform, button: Button, x: i32, y: i32) {
    let w = unsafe { WindowFromPoint(POINT { x, y }) };
    if w.is_invalid() {
        return;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
    p.send(PlatformEvent::PointerPressed {
        button,
        x,
        y,
        in_holm: pid == unsafe { GetCurrentProcessId() },
    });
}

fn buttons() -> [bool; 2] {
    // VK_LBUTTON, VK_RBUTTON
    [1, 2].map(|vk| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0)
}

/// The refused-hook fallback: both buttons every 35 ms while the watch is armed; only presses after arming count.
fn poll(was: [bool; 2]) {
    if TABLE.load(Ordering::Acquire) & T_MOUSE == 0 {
        return;
    }
    sys::after(Duration::from_millis(35), move || {
        let now = buttons();
        if let Some(p) = sys::platform() {
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            for (i, b) in [Button::Left, Button::Right].into_iter().enumerate() {
                if now[i] && !was[i] {
                    click(&p, b, pt.x, pt.y);
                }
            }
        }
        poll(now);
    });
}

#[cfg(test)]
pub fn running() -> bool {
    TID.load(Ordering::Acquire) != 0
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_point_goes_through_lparam() {
        for (x, y) in [(0, 0), (-1920, 5), (3839, -1), (i32::MIN, i32::MAX)] {
            assert_eq!(super::unpoint(super::point(x, y)), (x, y));
        }
    }
}

//! Dedicated Win32 message-pump thread (`"holm-win32-msg"`) hosting hidden broadcast windows,
//! `HWND_MESSAGE` listeners (`HotKey`, `Clipboard`), `WH_KEYBOARD_LL` hooks (`CapsLock`, `MediaKeys`),
//! and `SetWinEventHook` watchers (`Foreground`, `HandyBridge`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::size_of;
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

use holm_platform::{MediaKey, RemovableDrive};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardOwner, RemoveClipboardFormatListener,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow,
    DispatchMessageW, FindWindowExW, GetClassNameW, GetMessageW, GetWindowTextW,
    GetWindowThreadProcessId, HHOOK, HWND_MESSAGE, IsWindowVisible, KBDLLHOOKSTRUCT, KillTimer,
    MSG, PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, RegisterClassExW, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_NOZORDER, SendMessageW, SetTimer, SetWindowPos, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_CLIPBOARDUPDATE, WM_DEVICECHANGE, WM_HOTKEY,
    WM_POWERBROADCAST, WM_TIMER, WM_USER, WNDCLASSEXW, WS_EX_TOOLWINDOW,
};

use crate::logic::clipboard::PidNameCache;
use crate::logic::drives::{
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, VolumeEvent, decode_volume_event,
    to_removable_drive,
};
use crate::logic::handy::{OVERLAY_CLASS, OVERLAY_TITLE};
use crate::logic::input::{CapsKey, is_key_down, is_key_up, map_media_vk};
use crate::win32::native::{from_wide_nul, process_name_of, to_wide};

const WM_RUN_CMD: u32 = WM_USER + 1;
const HOTKEY_ID: i32 = 0x484F; // "HO"
const VK_H: u32 = 0x48;
const CAPS_TIMER_ID: usize = 1;
const HANDY_TIMER_ID: usize = 2;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

const GUID_BATTERY_PERCENTAGE_REMAINING: windows_sys::core::GUID =
    windows_sys::core::GUID::from_u128(0xA7AD8041_B45A_4CAE_87A3_EECBB468A9E1);
const GUID_ACDC_POWER_SOURCE: windows_sys::core::GUID =
    windows_sys::core::GUID::from_u128(0x5D3E9A59_E9D5_4B00_A6BD_FF34FF516548);

type CmdFn = Box<dyn FnOnce() + Send>;

struct LoopHandle {
    control_hwnd: isize,
}

static MSG_LOOP: OnceLock<LoopHandle> = OnceLock::new();

fn ensure_loop() -> HWND {
    let handle = MSG_LOOP.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<isize>();
        std::thread::Builder::new()
            .name("holm-win32-msg".to_string())
            .spawn(move || unsafe { run_message_thread(tx) })
            .expect("failed to start holm-win32-msg thread");
        let hwnd = rx.recv().expect("holm-win32-msg failed to initialize");
        LoopHandle { control_hwnd: hwnd }
    });
    handle.control_hwnd as HWND
}

/// Synchronously executes `f` on the `"holm-win32-msg"` thread.
pub fn run_on_msg_thread<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let hwnd = ensure_loop();
    let result: Arc<Mutex<Option<R>>> = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    let boxed: CmdFn = Box::new(move || {
        let value = f();
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(value);
    });
    let raw = Box::into_raw(Box::new(boxed)) as LPARAM;
    unsafe {
        SendMessageW(hwnd, WM_RUN_CMD, 0, raw);
    }
    result
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .expect("msg loop command did not execute")
}

#[derive(Default, PartialEq, Eq)]
enum RegState {
    #[default]
    Stopped,
    Starting(u64),
    Running(isize),
}

#[derive(Default)]
struct RegSlotInner {
    next_generation: u64,
    state: RegState,
}

/// Lock-ordering-safe registration slot: never holds its internal `Mutex` across
/// `run_on_msg_thread` (`SendMessageW`), preventing deadlocks if a message-thread
/// callback calls `stop()` concurrently.
#[derive(Default)]
pub struct MsgRegSlot {
    inner: Mutex<RegSlotInner>,
}

impl MsgRegSlot {
    pub fn start(
        &self,
        register: impl FnOnce() -> Option<isize>,
        unregister: impl FnOnce(isize),
    ) -> bool {
        let generation = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            match guard.state {
                RegState::Running(_) => return true,
                RegState::Starting(_) => return false,
                RegState::Stopped => {
                    guard.next_generation = guard.next_generation.wrapping_add(1);
                    let generation = guard.next_generation;
                    guard.state = RegState::Starting(generation);
                    generation
                }
            }
        };
        let registered = register();
        let (ok, stale_id) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.state == RegState::Starting(generation) {
                if let Some(id) = registered {
                    guard.state = RegState::Running(id);
                    (true, None)
                } else {
                    guard.state = RegState::Stopped;
                    (false, None)
                }
            } else {
                (false, registered)
            }
        };
        if let Some(id) = stale_id {
            unregister(id);
        }
        ok
    }

    pub fn stop(&self, unregister: impl FnOnce(isize)) {
        let id = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::mem::replace(&mut guard.state, RegState::Stopped);
            match prev {
                RegState::Running(id) => Some(id),
                RegState::Stopped | RegState::Starting(_) => None,
            }
        };
        if let Some(id) = id {
            unregister(id);
        }
    }
}

// ---------------- Thread-local state hosted exclusively on holm-win32-msg ----------------

struct HotKeyEntry {
    hwnd: HWND,
    cb: Arc<dyn Fn() + Send + Sync>,
}

struct ClipboardEntry {
    hwnd: HWND,
    owner: Arc<Mutex<Option<String>>>,
    pid_cache: PidNameCache,
    cb: Arc<dyn Fn() + Send + Sync>,
}

struct DrivesEntry {
    hwnd: HWND,
    arrived: Arc<dyn Fn(&RemovableDrive) + Send + Sync>,
    removed: Arc<dyn Fn(&str) + Send + Sync>,
}

struct PowerEntry {
    hwnd: HWND,
    reg_batt: HPOWERNOTIFY,
    reg_ac: HPOWERNOTIFY,
    on_changed: Arc<dyn Fn() + Send + Sync>,
    on_sleeping: Arc<dyn Fn(bool) + Send + Sync>,
}

struct CapsState {
    hook: HHOOK,
    key: CapsKey,
    last: bool,
    cb: Option<Arc<dyn Fn(bool) + Send + Sync>>,
}

struct MediaKeysState {
    hook: HHOOK,
    takes: Option<Arc<dyn Fn(MediaKey) -> bool + Send + Sync>>,
    press: Option<Arc<dyn Fn(MediaKey) + Send + Sync>>,
}

struct ForegroundState {
    hook: HWINEVENTHOOK,
    callbacks: Vec<Arc<dyn Fn() + Send + Sync>>,
}

struct HandyState {
    show_hook: HWINEVENTHOOK,
    move_hook: HWINEVENTHOOK,
    overlay: HWND,
    overlay_pid: u32,
    dictating: bool,
    hide_overlay: bool,
    pid_cache: PidNameCache,
    on_changed: Option<Arc<dyn Fn(bool) + Send + Sync>>,
}

struct MsgThreadState {
    control_hwnd: HWND,
    hotkeys: HashMap<isize, HotKeyEntry>,
    clipboards: HashMap<isize, ClipboardEntry>,
    drives: HashMap<isize, DrivesEntry>,
    powers: HashMap<isize, PowerEntry>,
    caps: CapsState,
    media_keys: MediaKeysState,
    foreground: ForegroundState,
    handy: HandyState,
}

impl Default for MsgThreadState {
    fn default() -> Self {
        Self {
            control_hwnd: ptr::null_mut(),
            hotkeys: HashMap::new(),
            clipboards: HashMap::new(),
            drives: HashMap::new(),
            powers: HashMap::new(),
            caps: CapsState {
                hook: ptr::null_mut(),
                key: CapsKey::new(),
                last: false,
                cb: None,
            },
            media_keys: MediaKeysState {
                hook: ptr::null_mut(),
                takes: None,
                press: None,
            },
            foreground: ForegroundState {
                hook: ptr::null_mut(),
                callbacks: Vec::new(),
            },
            handy: HandyState {
                show_hook: ptr::null_mut(),
                move_hook: ptr::null_mut(),
                overlay: ptr::null_mut(),
                overlay_pid: 0,
                dictating: false,
                hide_overlay: false,
                pid_cache: PidNameCache::new(),
                on_changed: None,
            },
        }
    }
}

thread_local! {
    static STATE: RefCell<MsgThreadState> = RefCell::new(MsgThreadState::default());
}

unsafe fn run_message_thread(ready_tx: std::sync::mpsc::Sender<isize>) {
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let ctrl_class = to_wide("HolmMsgControl");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(control_wnd_proc),
        hInstance: instance,
        lpszClassName: ctrl_class.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    unsafe { RegisterClassExW(&wc) };

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            ctrl_class.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    STATE.with(|s| s.borrow_mut().control_hwnd = hwnd);
    let _ = ready_tx.send(hwnd as isize);

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn control_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_RUN_CMD && lparam != 0 {
        let boxed = unsafe { Box::from_raw(lparam as *mut CmdFn) };
        boxed();
        return 0;
    }
    if msg == WM_TIMER {
        if wparam == CAPS_TIMER_ID {
            unsafe {
                KillTimer(hwnd, CAPS_TIMER_ID);
            }
            let notify = STATE.with(|s| {
                let mut st = s.borrow_mut();
                let on = (unsafe { GetKeyState(CapsKey::VIRTUAL_KEY as i32) } & 1) != 0;
                if on != st.caps.last {
                    st.caps.last = on;
                    st.caps.cb.clone().map(|cb| (cb, on))
                } else {
                    None
                }
            });
            if let Some((cb, on)) = notify {
                cb(on);
            }
            return 0;
        }
        if wparam == HANDY_TIMER_ID {
            handy_update();
            return 0;
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

// ---------------- HotKey ----------------

unsafe extern "system" fn hotkey_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_HOTKEY && wparam as i32 == HOTKEY_ID {
        let cb = STATE.with(|s| {
            s.borrow()
                .hotkeys
                .get(&(hwnd as isize))
                .map(|e| Arc::clone(&e.cb))
        });
        if let Some(cb) = cb {
            cb();
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn register_hotkey(cb: Arc<dyn Fn() + Send + Sync>) -> Option<isize> {
    register_hotkey_combo(MOD_CONTROL, VK_H, cb)
}

pub fn register_hotkey_combo(
    modifiers: u32,
    vk: u32,
    cb: Arc<dyn Fn() + Send + Sync>,
) -> Option<isize> {
    run_on_msg_thread(move || unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let cls = to_wide("HolmHotKey");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(hotkey_wnd_proc),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        if RegisterHotKey(hwnd, HOTKEY_ID, modifiers | MOD_NOREPEAT, vk) == 0 {
            DestroyWindow(hwnd);
            return None;
        }
        let id = hwnd as isize;
        STATE.with(|s| {
            s.borrow_mut().hotkeys.insert(id, HotKeyEntry { hwnd, cb });
        });
        Some(id)
    })
}

pub fn unregister_hotkey(id: isize) {
    run_on_msg_thread(move || unsafe {
        let entry = STATE.with(|s| s.borrow_mut().hotkeys.remove(&id));
        if let Some(e) = entry {
            UnregisterHotKey(e.hwnd, HOTKEY_ID);
            DestroyWindow(e.hwnd);
        }
    });
}

// ---------------- Clipboard ----------------

unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        let cb = STATE.with(|s| {
            let mut st = s.borrow_mut();
            if let Some(entry) = st.clipboards.get_mut(&(hwnd as isize)) {
                let owner_hwnd = unsafe { GetClipboardOwner() };
                let proc_name = process_name_of(owner_hwnd, &mut entry.pid_cache);
                let val = if proc_name.is_empty() {
                    None
                } else {
                    Some(proc_name)
                };
                *entry.owner.lock().unwrap_or_else(|e| e.into_inner()) = val;
                Some(Arc::clone(&entry.cb))
            } else {
                None
            }
        });
        if let Some(cb) = cb {
            cb();
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn register_clipboard(
    owner: Arc<Mutex<Option<String>>>,
    cb: Arc<dyn Fn() + Send + Sync>,
) -> Option<isize> {
    run_on_msg_thread(move || unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let cls = to_wide("HolmClipboardListener");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(clipboard_wnd_proc),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        if AddClipboardFormatListener(hwnd) == 0 {
            DestroyWindow(hwnd);
            return None;
        }
        let id = hwnd as isize;
        STATE.with(|s| {
            s.borrow_mut().clipboards.insert(
                id,
                ClipboardEntry {
                    hwnd,
                    owner,
                    pid_cache: PidNameCache::new(),
                    cb,
                },
            );
        });
        Some(id)
    })
}

pub fn unregister_clipboard(id: isize) {
    run_on_msg_thread(move || unsafe {
        let entry = STATE.with(|s| s.borrow_mut().clipboards.remove(&id));
        if let Some(e) = entry {
            RemoveClipboardFormatListener(e.hwnd);
            DestroyWindow(e.hwnd);
        }
    });
}

// ---------------- Removable Drives (top-level WS_EX_TOOLWINDOW) ----------------

unsafe extern "system" fn drives_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_DEVICECHANGE {
        if (wparam == DBT_DEVICEARRIVAL || wparam == DBT_DEVICEREMOVECOMPLETE) && lparam != 0 {
            let hdr_bytes = unsafe { std::slice::from_raw_parts(lparam as *const u8, 4) };
            let dbch_size =
                u32::from_le_bytes([hdr_bytes[0], hdr_bytes[1], hdr_bytes[2], hdr_bytes[3]]);
            if dbch_size >= 20 {
                let bytes = unsafe { std::slice::from_raw_parts(lparam as *const u8, 20) };
                if let Some(ev) = decode_volume_event(wparam, bytes) {
                    let cbs = STATE.with(|s| {
                        s.borrow()
                            .drives
                            .get(&(hwnd as isize))
                            .map(|e| (Arc::clone(&e.arrived), Arc::clone(&e.removed)))
                    });
                    if let Some((on_arrived, on_removed)) = cbs {
                        match ev {
                            VolumeEvent::Arrived(letters) => {
                                std::thread::spawn(move || {
                                    for letter in letters {
                                        if let Some(usb) = crate::drives::read_drive(letter) {
                                            on_arrived(&to_removable_drive(&usb));
                                        }
                                    }
                                });
                            }
                            VolumeEvent::Removed(letters) => {
                                for letter in letters {
                                    on_removed(&letter.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        return 1;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn register_drives(
    arrived: Arc<dyn Fn(&RemovableDrive) + Send + Sync>,
    removed: Arc<dyn Fn(&str) + Send + Sync>,
) -> Option<isize> {
    run_on_msg_thread(move || unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let cls = to_wide("HolmDrives");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(drives_wnd_proc),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        // Top-level WS_EX_TOOLWINDOW (parent = null): message-only windows do not receive WM_DEVICECHANGE.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let id = hwnd as isize;
        STATE.with(|s| {
            s.borrow_mut().drives.insert(
                id,
                DrivesEntry {
                    hwnd,
                    arrived,
                    removed,
                },
            );
        });
        Some(id)
    })
}

pub fn unregister_drives(id: isize) {
    run_on_msg_thread(move || unsafe {
        let entry = STATE.with(|s| s.borrow_mut().drives.remove(&id));
        if let Some(e) = entry {
            DestroyWindow(e.hwnd);
        }
    });
}

// ---------------- Power (top-level WS_EX_TOOLWINDOW) ----------------

unsafe extern "system" fn power_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_POWERBROADCAST {
        let cbs = STATE.with(|s| {
            s.borrow()
                .powers
                .get(&(hwnd as isize))
                .map(|e| (Arc::clone(&e.on_changed), Arc::clone(&e.on_sleeping)))
        });
        if let Some((on_changed, on_sleeping)) = cbs {
            match wparam as u32 {
                PBT_APMSUSPEND => on_sleeping(true),
                PBT_APMRESUMEAUTOMATIC => on_sleeping(false),
                PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE => on_changed(),
                _ => {}
            }
        }
        return 1;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn register_power(
    on_changed: Arc<dyn Fn() + Send + Sync>,
    on_sleeping: Arc<dyn Fn(bool) + Send + Sync>,
) -> Option<isize> {
    run_on_msg_thread(move || unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let cls = to_wide("HolmPower");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(power_wnd_proc),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let reg_batt = RegisterPowerSettingNotification(
            hwnd,
            &GUID_BATTERY_PERCENTAGE_REMAINING,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        let reg_ac = RegisterPowerSettingNotification(
            hwnd,
            &GUID_ACDC_POWER_SOURCE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        let id = hwnd as isize;
        STATE.with(|s| {
            s.borrow_mut().powers.insert(
                id,
                PowerEntry {
                    hwnd,
                    reg_batt,
                    reg_ac,
                    on_changed,
                    on_sleeping,
                },
            );
        });
        Some(id)
    })
}

pub fn unregister_power(id: isize) {
    run_on_msg_thread(move || unsafe {
        let entry = STATE.with(|s| s.borrow_mut().powers.remove(&id));
        if let Some(e) = entry {
            if e.reg_batt != 0 {
                UnregisterPowerSettingNotification(e.reg_batt);
            }
            if e.reg_ac != 0 {
                UnregisterPowerSettingNotification(e.reg_ac);
            }
            DestroyWindow(e.hwnd);
        }
    });
}

// ---------------- CapsLock WH_KEYBOARD_LL ----------------

unsafe extern "system" fn caps_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let msg = wparam as u32;
        let trigger = STATE.with(|s| {
            let mut st = s.borrow_mut();
            let pressed = st.caps.key.pressed(kb.vkCode, is_key_down(msg), is_key_up(msg));
            if pressed {
                Some(st.control_hwnd)
            } else {
                None
            }
        });
        if let Some(ctrl) = trigger
            && !ctrl.is_null()
        {
            unsafe {
                SetTimer(ctrl, CAPS_TIMER_ID, 60, None);
            }
        }
    }
    let hook = STATE.with(|s| s.borrow().caps.hook);
    unsafe { CallNextHookEx(hook, code, wparam, lparam) }
}

pub fn start_caps_lock(cb: Arc<dyn Fn(bool) + Send + Sync>) {
    run_on_msg_thread(move || unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.caps.cb = Some(cb);
            if !st.caps.hook.is_null() {
                return;
            }
            st.caps.last = (GetKeyState(CapsKey::VIRTUAL_KEY as i32) & 1) != 0;
            let module = GetModuleHandleW(ptr::null());
            st.caps.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(caps_hook_proc), module, 0);
        });
    });
}

pub fn stop_caps_lock() {
    run_on_msg_thread(|| unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if !st.caps.hook.is_null() {
                UnhookWindowsHookEx(st.caps.hook);
                st.caps.hook = ptr::null_mut();
            }
            st.caps.cb = None;
        });
    });
}

// ---------------- MediaKeys WH_KEYBOARD_LL ----------------

unsafe extern "system" fn media_keys_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if let Some(key) = map_media_vk(kb.vkCode) {
            let handlers = STATE.with(|s| {
                let st = s.borrow();
                (st.media_keys.takes.clone(), st.media_keys.press.clone())
            });
            if let (Some(takes), press) = handlers
                && takes(key)
            {
                if is_key_down(wparam as u32)
                    && let Some(press_cb) = press
                {
                    press_cb(key);
                }
                return 1;
            }
        }
    }
    let hook = STATE.with(|s| s.borrow().media_keys.hook);
    unsafe { CallNextHookEx(hook, code, wparam, lparam) }
}

pub fn start_media_keys(
    takes: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
    press: Arc<dyn Fn(MediaKey) + Send + Sync>,
) -> bool {
    run_on_msg_thread(move || unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if !st.media_keys.hook.is_null() {
                UnhookWindowsHookEx(st.media_keys.hook);
                st.media_keys.hook = ptr::null_mut();
            }
            st.media_keys.takes = Some(takes);
            st.media_keys.press = Some(press);
            let module = GetModuleHandleW(ptr::null());
            st.media_keys.hook =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(media_keys_hook_proc), module, 0);
            !st.media_keys.hook.is_null()
        })
    })
}

pub fn stop_media_keys() {
    run_on_msg_thread(|| unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if !st.media_keys.hook.is_null() {
                UnhookWindowsHookEx(st.media_keys.hook);
                st.media_keys.hook = ptr::null_mut();
            }
            st.media_keys.takes = None;
            st.media_keys.press = None;
        });
    });
}

// ---------------- Foreground SetWinEventHook ----------------

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let callbacks = STATE.with(|s| s.borrow().foreground.callbacks.clone());
    for cb in callbacks {
        cb();
    }
}

pub fn watch_foreground(cb: Arc<dyn Fn() + Send + Sync>) {
    run_on_msg_thread(move || unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.foreground.callbacks.push(cb);
            if st.foreground.hook.is_null() {
                st.foreground.hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    ptr::null_mut(),
                    Some(foreground_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
            }
        });
    });
}

// ---------------- HandyBridge SetWinEventHook + off-screen move ----------------

unsafe fn is_handy_overlay(hwnd: HWND, cache: &mut PidNameCache) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 || String::from_utf16_lossy(&buf[..n as usize]) != OVERLAY_CLASS {
        return false;
    }
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 || String::from_utf16_lossy(&buf[..n as usize]) != OVERLAY_TITLE {
        return false;
    }
    process_name_of(hwnd, cache).eq_ignore_ascii_case("handy")
}

unsafe extern "system" fn handy_event_proc(
    _hook: HWINEVENTHOOK,
    evt: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 || id_child != 0 || hwnd.is_null() {
        return;
    }
    enum Action {
        None,
        ForgetAndUpdate,
        MoveAway,
        AdoptAndUpdate,
        Update,
    }
    let action = STATE.with(|s| {
        let mut st = s.borrow_mut();
        if hwnd != st.handy.overlay {
            if evt != EVENT_OBJECT_SHOW {
                return Action::None;
            }
            if !unsafe { is_handy_overlay(hwnd, &mut st.handy.pid_cache) } {
                return Action::None;
            }
            return Action::AdoptAndUpdate;
        }
        if evt == EVENT_OBJECT_DESTROY {
            Action::ForgetAndUpdate
        } else if evt == EVENT_OBJECT_LOCATIONCHANGE {
            Action::MoveAway
        } else {
            Action::Update
        }
    });

    match action {
        Action::None => {}
        Action::AdoptAndUpdate => {
            handy_adopt(hwnd);
            handy_update();
        }
        Action::ForgetAndUpdate => {
            handy_forget();
            handy_update();
        }
        Action::MoveAway => handy_move_away(),
        Action::Update => handy_update(),
    }
}

fn handy_adopt(hwnd: HWND) {
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if tid == 0 || pid == 0 {
        return;
    }
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        st.handy.overlay = hwnd;
        if pid == st.handy.overlay_pid && !st.handy.move_hook.is_null() {
            return;
        }
        if !st.handy.move_hook.is_null() {
            unsafe {
                UnhookWinEvent(st.handy.move_hook);
            }
        }
        st.handy.overlay_pid = pid;
        st.handy.move_hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                ptr::null_mut(),
                Some(handy_event_proc),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
    });
}

fn handy_forget() {
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if !st.handy.move_hook.is_null() {
            unsafe {
                UnhookWinEvent(st.handy.move_hook);
            }
            st.handy.move_hook = ptr::null_mut();
        }
        st.handy.overlay = ptr::null_mut();
        st.handy.overlay_pid = 0;
    });
}

fn handy_move_away() {
    let overlay = STATE.with(|s| {
        let st = s.borrow();
        if !st.handy.hide_overlay || st.handy.overlay.is_null() {
            return None;
        }
        Some(st.handy.overlay)
    });
    let Some(hwnd) = overlay else {
        return;
    };
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return;
    }
    let monitor = unsafe {
        windows_sys::Win32::Graphics::Gdi::MonitorFromWindow(
            hwnd,
            windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL,
        )
    };
    if monitor.is_null() {
        return;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            -32000,
            -32000,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

fn handy_update() {
    let (on, notify, ctrl_hwnd) = STATE.with(|s| {
        let mut st = s.borrow_mut();
        let on = !st.handy.overlay.is_null() && unsafe { IsWindowVisible(st.handy.overlay) } != 0;
        let changed = on != st.handy.dictating;
        if changed {
            st.handy.dictating = on;
        }
        (
            on,
            if changed {
                st.handy.on_changed.clone()
            } else {
                None
            },
            st.control_hwnd,
        )
    });
    if on {
        handy_move_away();
    }
    if let Some(cb) = notify {
        if !ctrl_hwnd.is_null() {
            unsafe {
                if on {
                    SetTimer(ctrl_hwnd, HANDY_TIMER_ID, 1000, None);
                } else {
                    KillTimer(ctrl_hwnd, HANDY_TIMER_ID);
                }
            }
        }
        cb(on);
    }
}

pub fn start_handy_bridge(hide_overlay: bool, on_changed: Arc<dyn Fn(bool) + Send + Sync>) {
    run_on_msg_thread(move || unsafe {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.handy.hide_overlay = hide_overlay;
            st.handy.on_changed = Some(on_changed);
            if st.handy.show_hook.is_null() {
                st.handy.show_hook = SetWinEventHook(
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_HIDE,
                    ptr::null_mut(),
                    Some(handy_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
            }
        });
        let cls = to_wide(OVERLAY_CLASS);
        let title = to_wide(OVERLAY_TITLE);
        let mut w = FindWindowExW(ptr::null_mut(), ptr::null_mut(), cls.as_ptr(), title.as_ptr());
        let mut cache = PidNameCache::new();
        while !w.is_null() {
            if process_name_of(w, &mut cache).eq_ignore_ascii_case("handy") {
                handy_adopt(w);
                break;
            }
            w = FindWindowExW(ptr::null_mut(), w, cls.as_ptr(), title.as_ptr());
        }
        handy_update();
    });
}

pub fn stop_handy_bridge() {
    run_on_msg_thread(|| unsafe {
        let ctrl = STATE.with(|s| {
            let mut st = s.borrow_mut();
            if !st.handy.move_hook.is_null() {
                UnhookWinEvent(st.handy.move_hook);
                st.handy.move_hook = ptr::null_mut();
            }
            if !st.handy.show_hook.is_null() {
                UnhookWinEvent(st.handy.show_hook);
                st.handy.show_hook = ptr::null_mut();
            }
            st.handy.overlay = ptr::null_mut();
            st.handy.overlay_pid = 0;
            st.handy.dictating = false;
            st.handy.on_changed = None;
            st.control_hwnd
        });
        if !ctrl.is_null() {
            KillTimer(ctrl, HANDY_TIMER_ID);
        }
    });
}

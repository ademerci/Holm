//! The system events thread and its hidden window *H* (B.1): suspend, resume, unlock, clock change and session end for
//! the whole run (C.9), instant power notices while `Power` is wanted, the hot key (C.5), the clipboard listener (C.12)
//! and USB drives (C.16). What was asked for lives in `Wants` in the backend value; one `SYNC` message makes the thread
//! match it, so a restarted thread registers everything again by itself.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use holm_base::msg::OpId;
use holm_platform::{Adapter, HotKeyCombo, PlatformEvent};
use windows::Win32::Foundation::{
    HANDLE, HWND, LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardSequenceNumber, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    HPOWERNOTIFY, RegisterPowerSettingNotification, RegisterSuspendResumeNotification,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::WindowsPlatform;
use super::{calls, net};
use crate::pure::{clip, keys, net::LastOnline, power, wait};

pub const SYNC: u32 = WM_APP + 1;
/// Runs a boxed job (`lParam` = `Box<Job>`) on the thread, so waits are registered where they are waited on.
pub const RUN: u32 = WM_APP + 2;
const NET: u32 = WM_APP + 3;
pub const HANDY_MOVE: u32 = WM_APP + 6;
/// Timers that settle a burst of notices for 1 s (C.10, C.15).
const NET_TIMER: usize = 7;
const BT_TIMER: usize = 8;
const DBT_DEVNODES_CHANGED: u32 = 0x0007;

pub type Job = Box<dyn FnOnce() + Send>;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const PBT_POWERSETTINGCHANGE: u32 = 0x8013;
const PBT_APMRESUMESUSPEND: u32 = 0x0007;
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;
const WTS_SESSION_UNLOCK: u32 = 0x8;
const DBT_DEVICEARRIVAL: u32 = 0x8000;
const DBT_DEVICEREMOVECOMPLETE: u32 = 0x8004;
const DBT_DEVTYP_VOLUME: u32 = 2;
const ERROR_HOTKEY_ALREADY_REGISTERED: i64 = 1409;

/// What the core asked for, outside every thread (*State*).
#[derive(Default)]
pub struct Wants {
    pub power: bool,
    pub clipboard: bool,
    pub drives: bool,
    pub dictation: bool,
    pub connectivity: bool,
    pub bluetooth: bool,
    pub volume: bool,
    /// `AppVolume` (C.6, per-app volume).
    pub apps: bool,
    pub front: bool,
    /// Folder watches (C.26).
    pub downloads: bool,
    pub shots: bool,
    pub hot: HotAsk,
    /// The registered shortcut, registered again by a restarted thread.
    pub hot_current: Option<(u32, u32)>,
}

#[derive(Default)]
pub enum HotAsk {
    #[default]
    Keep,
    Register(OpId, HotKeyCombo),
    Unregister,
}

/// What the thread has registered.
#[derive(Default)]
struct Applied {
    power: Vec<HPOWERNOTIFY>,
    clipboard: bool,
    clip_seq: u32,
    drives: Option<BTreeSet<String>>,
    hot: bool,
    connectivity: bool,
    online: LastOnline,
    adapters: Option<Vec<Adapter>>,
    audio: Option<super::audio::Watch>,
    outputs: Option<Vec<holm_platform::Output>>,
    apps: Option<super::audio::Sessions>,
    /// Counts session notices; a read runs 150 ms after the last (`media.md` X1).
    apps_gen: u64,
}

type Handler = Box<dyn FnMut()>;

/// The thread's waits (B.1): handles with their handler, and due times.
#[derive(Default)]
struct Waits {
    handles: Vec<(HANDLE, Option<Handler>)>,
    timers: Vec<(Instant, Box<dyn FnOnce()>)>,
}

thread_local! {
    static WAITS: RefCell<Waits> = RefCell::default();
    static CTX: RefCell<Option<(Arc<WindowsPlatform>, Applied)>> = const { RefCell::new(None) };
}

/// The body of the system events thread.
pub fn run(p: Arc<WindowsPlatform>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("HolmSystemEvents");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: inst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc); // A second start finds the class already there; that is fine.
        // Not message-only (WIN-032): device and power broadcasts reach only top-level windows.
        let Ok(h) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        ) else {
            p.log("system window", calls::last_error());
            return;
        };
        CTX.with(|c| *c.borrow_mut() = Some((p.clone(), Applied::default())));
        if RegisterSuspendResumeNotification(HANDLE(h.0), DEVICE_NOTIFY_WINDOW_HANDLE).is_err() {
            p.log("suspend notice", calls::last_error());
        }
        if WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION).is_err() {
            p.log("session notice", calls::last_error());
        }
        // For the whole run, with or without the topic (C.15).
        if !net::watch(h, NET) {
            p.log("ip watch", calls::last_error());
        }
        with(|_, a| a.adapters = Some(net::adapters()));
        p.h.store(h.0 as isize, Ordering::Release);
        sync(h);
        wait_loop();
    }
}

/// Calls `f` on this thread each time `h` is signalled, until `stop_handle(h)`. Only on the system events thread.
/// Returns false when the 64 slots of the wait are full.
#[cfg_attr(not(test), allow(dead_code))] // shortcut: test-only until C.6/C.17/C.18 wait on handles
pub fn on_handle(h: HANDLE, f: impl FnMut() + 'static) -> bool {
    WAITS.with(|w| {
        let mut w = w.borrow_mut();
        if w.handles.len() + super::watch::handles().len() >= wait::MAX_HANDLES {
            return false;
        }
        w.handles.push((h, Some(Box::new(f))));
        true
    })
}

/// Stops waiting on `h`; the caller still owns and closes it.
#[cfg_attr(not(test), allow(dead_code))]
pub fn stop_handle(h: HANDLE) {
    WAITS.with(|w| w.borrow_mut().handles.retain(|(x, _)| *x != h));
}

/// Calls `f` once on this thread after `d` (the settle times and checks of B.1).
#[cfg_attr(not(test), allow(dead_code))]
pub fn after(d: Duration, f: impl FnOnce() + 'static) {
    WAITS.with(|w| {
        w.borrow_mut()
            .timers
            .push((Instant::now() + d, Box::new(f)))
    });
}

/// B.1: wait on the message queue, the handles and the earliest due time; no timeout when nothing is due.
fn wait_loop() {
    loop {
        let folders = super::watch::handles().len();
        let (hs, ms) = WAITS.with(|w| {
            let w = w.borrow();
            // The folder watches' events first (C.26), then the registered handles.
            let hs: Vec<HANDLE> = super::watch::handles()
                .into_iter()
                .chain(w.handles.iter().map(|(h, _)| *h))
                .collect();
            (
                hs,
                wait::timeout(Instant::now(), w.timers.iter().map(|(t, _)| *t)),
            )
        });
        let r =
            unsafe { MsgWaitForMultipleObjectsEx(Some(&hs), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if i < folders {
            // Out of CTX, so the watch may reach the thread's state itself.
            if let Some(p) = with(|p, _| p.clone()) {
                super::watch::fired(&p, i);
            }
        } else if i < hs.len() {
            signalled(hs[i]);
        } else if r == WAIT_FAILED {
            with(|p, _| p.log("wait", calls::last_error()));
            std::thread::sleep(Duration::from_millis(100)); // never spin on a closed handle
        }
        due();
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            if m.message == WM_QUIT {
                return;
            }
            unsafe {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// Takes the handler out while it runs, so it may add or stop waits itself.
fn signalled(h: HANDLE) {
    let f = WAITS.with(|w| {
        w.borrow_mut()
            .handles
            .iter_mut()
            .find(|(x, _)| *x == h)
            .and_then(|(_, f)| f.take())
    });
    if let Some(mut f) = f {
        f();
        WAITS.with(|w| {
            if let Some(slot) = w.borrow_mut().handles.iter_mut().find(|(x, _)| *x == h) {
                slot.1.get_or_insert(f);
            }
        });
    }
}

fn due() {
    let now = Instant::now();
    let ready: Vec<_> = WAITS.with(|w| {
        let mut w = w.borrow_mut();
        let (ready, keep) = std::mem::take(&mut w.timers)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        w.timers = keep;
        ready
    });
    for (_, f) in ready {
        f();
    }
}

/// `OutputsChanged` when the list or the default changed (or always, with `force`).
fn send_outputs(p: &WindowsPlatform, a: &mut Applied, force: bool) {
    let (raw, current) = super::audio::outputs();
    let list = crate::pure::audio::outputs(raw, current.as_deref());
    if force || a.outputs.as_ref() != Some(&list) {
        a.outputs = Some(list.clone());
        p.send(PlatformEvent::OutputsChanged(list));
    }
}

/// A burst of session changes is read once, 150 ms after the last (`media.md` X1).
fn settle_apps(a: &mut Applied) {
    if a.apps.is_none() {
        return;
    }
    a.apps_gen += 1;
    let n = a.apps_gen;
    after(Duration::from_millis(150), move || {
        with(|p, a| {
            if a.apps_gen == n
                && let Some(s) = a.apps.as_mut()
            {
                p.send(PlatformEvent::AppVolumes(Some(s.read())));
            }
        });
    });
}

/// The backend value, on this thread only.
pub fn platform() -> Option<Arc<WindowsPlatform>> {
    with(|p, _| p.clone())
}

fn with<R>(f: impl FnOnce(&Arc<WindowsPlatform>, &mut Applied) -> R) -> Option<R> {
    CTX.with(|c| c.borrow_mut().as_mut().map(|(p, a)| f(p, a)))
}

/// Brings the registrations in line with `Wants`.
fn sync(h: HWND) {
    with(|p, a| {
        let mut w = p.wants.lock().unwrap();
        // Power notices.
        if w.power && a.power.is_empty() {
            for g in [&GUID_BATTERY_PERCENTAGE_REMAINING, &GUID_ACDC_POWER_SOURCE] {
                match unsafe {
                    RegisterPowerSettingNotification(HANDLE(h.0), g, DEVICE_NOTIFY_WINDOW_HANDLE)
                } {
                    Ok(n) => a.power.push(n),
                    Err(_) => p.log("power notice", calls::last_error()),
                }
            }
        } else if !w.power {
            for n in a.power.drain(..) {
                let _ = unsafe { UnregisterPowerSettingNotification(n) };
            }
        }
        // Volume and output notices (C.6); the current value at the start (D).
        if w.volume && a.audio.is_none() {
            match super::audio::Watch::start(h) {
                Some(watch) => {
                    a.audio = Some(watch);
                    p.send(WindowsPlatform::volume_event());
                    send_outputs(p, a, true);
                }
                None => p.log("volume notice", calls::last_error()),
            }
        } else if !w.volume {
            a.audio = None;
            a.outputs = None;
        }
        // Per-app volume (C.6): the rows at the start (D); no sound service is `AppVolumes(None)`.
        if w.apps && a.apps.is_none() {
            match super::audio::Sessions::start(h) {
                Some(mut s) => {
                    p.send(PlatformEvent::AppVolumes(Some(s.read())));
                    a.apps = Some(s);
                }
                None => p.send(PlatformEvent::AppVolumes(None)),
            }
        } else if !w.apps {
            a.apps = None;
        }
        // Clipboard listener.
        if w.clipboard != a.clipboard {
            let ok = unsafe {
                if w.clipboard {
                    AddClipboardFormatListener(h).is_ok()
                } else {
                    RemoveClipboardFormatListener(h).is_ok()
                }
            };
            if ok {
                a.clipboard = w.clipboard;
                a.clip_seq = unsafe { GetClipboardSequenceNumber() };
            } else {
                p.log("clipboard listener", calls::last_error());
            }
        }
        super::watch::sync(p, w.downloads, w.shots);
        // Drives: those already there are listed once at each start of the topic.
        if w.drives && a.drives.is_none() {
            let mut seen = BTreeSet::new();
            for root in clip::roots(calls::logical_drives()) {
                if let Some(d) = calls::drive(&root, true) {
                    seen.insert(root);
                    p.send(PlatformEvent::DriveArrived(d));
                }
            }
            a.drives = Some(seen);
        } else if !w.drives {
            a.drives = None;
        }
        // Handy's window hooks (C.20).
        super::handy::sync(p, h, w.dictation);
        // Connectivity: `Online` and `Adapters` once at every start of the topic.
        if w.connectivity && !a.connectivity {
            a.online.reset();
            send_online(p, a);
            let list = net::adapters();
            a.adapters = Some(list.clone());
            p.send(PlatformEvent::Adapters(list));
        }
        a.connectivity = w.connectivity;
        // Hot key: `UnregisterHotKey` before every new registration.
        match std::mem::take(&mut w.hot) {
            HotAsk::Keep => {
                if let (Some((m, k)), false) = (w.hot_current, a.hot) {
                    a.hot = unsafe { RegisterHotKey(Some(h), 1, HOT_KEY_MODIFIERS(m), k) }.is_ok();
                }
            }
            HotAsk::Unregister => {
                let _ = unsafe { UnregisterHotKey(Some(h), 1) };
                a.hot = false;
                w.hot_current = None;
            }
            HotAsk::Register(op, combo) => {
                let _ = unsafe { UnregisterHotKey(Some(h), 1) };
                a.hot = false;
                w.hot_current = None;
                let ok = match keys::hot_key(&combo) {
                    Some((m, k)) => {
                        let ok =
                            unsafe { RegisterHotKey(Some(h), 1, HOT_KEY_MODIFIERS(m), k) }.is_ok();
                        if ok {
                            a.hot = true;
                            w.hot_current = Some((m, k));
                        } else {
                            let e = calls::last_error();
                            if e != ERROR_HOTKEY_ALREADY_REGISTERED {
                                p.log("hot key", e);
                            }
                        }
                        ok
                    }
                    None => false,
                };
                p.send(PlatformEvent::HotKeyResult(op, ok));
            }
        }
    });
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = match msg {
        SYNC => {
            sync(h);
            Some(0)
        }
        super::audio::NOTICE => {
            with(|p, a| {
                match wp.0 {
                    super::audio::APPS_DEFAULT => {
                        if let Some(s) = a.apps.as_mut() {
                            s.follow_default();
                        }
                        settle_apps(a);
                        return;
                    }
                    super::audio::APPS => {
                        settle_apps(a);
                        return;
                    }
                    _ if a.audio.is_none() => return,
                    _ => {}
                }
                match wp.0 {
                    super::audio::OUTSIDE => {
                        let (level, muted) = super::audio::unpack(lp.0);
                        p.send(PlatformEvent::Volume {
                            level: Some(level),
                            muted,
                            cause: holm_platform::VolumeCause::Outside,
                        });
                    }
                    super::audio::NEW_DEFAULT => {
                        if let Some(w) = a.audio.as_mut() {
                            w.follow_default();
                        }
                        p.send(WindowsPlatform::volume_event());
                        send_outputs(p, a, true);
                    }
                    _ => send_outputs(p, a, false),
                }
            });
            Some(0)
        }
        super::hook::HOOK => {
            if let Some(p) = platform() {
                super::hook::on_post(&p, wp.0, lp.0);
            }
            Some(0)
        }
        RUN => {
            let job = unsafe { Box::from_raw(lp.0 as *mut Job) };
            job();
            Some(0)
        }
        HANDY_MOVE => {
            super::handy::move_bar();
            Some(0)
        }
        WM_TIMER if wp.0 == super::handy::TIMER => {
            super::handy::tick();
            Some(0)
        }
        WM_POWERBROADCAST => {
            with(|p, _| {
                let e = wp.0 as u32;
                if e == PBT_APMRESUMEAUTOMATIC || e == PBT_APMRESUMESUSPEND {
                    super::hook::clear_marks();
                }
                if e == PBT_POWERSETTINGCHANGE {
                    p.send_power();
                } else if let Some(ev) = power::broadcast(Some(e), None) {
                    p.send(ev);
                }
            });
            Some(1)
        }
        WM_WTSSESSION_CHANGE => {
            if wp.0 as u32 == WTS_SESSION_UNLOCK {
                super::hook::clear_marks();
            }
            with(|p, _| {
                if let Some(ev) = power::broadcast(None, Some(wp.0 as u32)) {
                    p.send(ev);
                }
            });
            Some(0)
        }
        // Monitors added, moved, rescaled, or the work area changed (C.3).
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            with(|p, _| {
                if p.wants.lock().unwrap().front {
                    let e = crate::pure::screens::event(p.screens());
                    if let Some(e) = p.last_screens.lock().unwrap().changed(e) {
                        p.send(e);
                    }
                }
            });
            None
        }
        WM_TIMECHANGE => {
            with(|p, _| p.send(PlatformEvent::ClockChanged));
            Some(0)
        }
        // Another program may still cancel the end; answer yes and do nothing else.
        WM_QUERYENDSESSION => Some(1),
        WM_ENDSESSION => {
            if wp.0 != 0 {
                with(|p, _| p.send(PlatformEvent::SessionEnding));
            }
            Some(0)
        }
        WM_HOTKEY => {
            with(|p, _| p.send(PlatformEvent::HotKeyPressed));
            Some(0)
        }
        WM_CLIPBOARDUPDATE => {
            with(|p, a| {
                let seq = unsafe { GetClipboardSequenceNumber() };
                if seq != a.clip_seq {
                    a.clip_seq = seq;
                    p.send(PlatformEvent::ClipboardChanged {
                        seq: seq as u64,
                        owner: Some(calls::clipboard_owner().unwrap_or_default()),
                    });
                }
            });
            Some(0)
        }
        NET => {
            unsafe { SetTimer(Some(h), NET_TIMER, 1000, None) };
            Some(0)
        }
        WM_TIMER if wp.0 == NET_TIMER => {
            let _ = unsafe { KillTimer(Some(h), NET_TIMER) };
            with(|p, a| {
                let list = net::adapters();
                if a.adapters.as_ref() != Some(&list) {
                    a.adapters = Some(list.clone());
                    p.send(PlatformEvent::NetworkChanged);
                    if a.connectivity {
                        p.send(PlatformEvent::Adapters(list));
                    }
                }
                if a.connectivity {
                    send_online(p, a);
                }
            });
            Some(0)
        }
        WM_TIMER if wp.0 == BT_TIMER => {
            let _ = unsafe { KillTimer(Some(h), BT_TIMER) };
            with(|p, _| {
                if p.wants.lock().unwrap().bluetooth {
                    p.send(PlatformEvent::BluetoothChanged);
                }
            });
            Some(0)
        }
        WM_DEVICECHANGE => {
            let e = wp.0 as u32;
            if e == DBT_DEVNODES_CHANGED {
                unsafe { SetTimer(Some(h), BT_TIMER, 1000, None) };
            }
            if (e == DBT_DEVICEARRIVAL || e == DBT_DEVICEREMOVECOMPLETE) && lp.0 != 0 {
                // SAFETY: Windows hands a `DEV_BROADCAST_HDR` with these two events; a volume one is
                // `DEV_BROADCAST_VOLUME` (size, type, reserved, unit mask, flags: five u32 values in a row).
                let hdr = lp.0 as *const u32;
                if unsafe { *hdr.add(1) } == DBT_DEVTYP_VOLUME {
                    let mask = unsafe { *hdr.add(3) };
                    with(|p, a| drives_changed(p, a, mask, e == DBT_DEVICEARRIVAL));
                }
            }
            Some(1)
        }
        _ => None,
    };
    match handled {
        Some(r) => LRESULT(r),
        None => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn drives_changed(p: &WindowsPlatform, a: &mut Applied, mask: u32, arrived: bool) {
    let Some(seen) = a.drives.as_mut() else {
        return;
    };
    for root in clip::roots(mask) {
        if arrived {
            if let Some(d) = calls::drive(&root, false) {
                seen.insert(root);
                p.send(PlatformEvent::DriveArrived(d));
            }
        } else if seen.remove(&root) {
            p.send(PlatformEvent::DriveGone(root));
        }
    }
}

/// `Online` when it changed; COM is up on this thread (`run`).
fn send_online(p: &WindowsPlatform, a: &mut Applied) {
    if let Some(e) = a
        .online
        .changed(crate::pure::net::online(net::connectivity()))
    {
        p.send(e);
    }
}

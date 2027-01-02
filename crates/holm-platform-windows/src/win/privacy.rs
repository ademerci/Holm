//! Microphone and camera in use (WIN-033 to WIN-035, C.17), on a thread of its own while `Privacy` is wanted: the
//! microphone sessions, the camera monitor (`sessions.rs`) and the registry records, merged as C.17 says.

use std::collections::HashMap;
use std::sync::Arc;

use holm_base::msg::Wall;
use holm_platform::{Cap, Capability, InUse, PlatformEvent};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows::core::PCWSTR;

use super::WindowsPlatform;
use super::calls;
use super::sessions::{self, CameraMonitor, MicSessions};
use crate::pure::front::program_name;
use crate::pure::privacy::{self, Record};

/// Where the records live; tests use their own root under `HKCU\Software`.
pub const CONSENT_STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

const SETTLE_MS: u32 = 300;
/// A session change is sent after 150 ms without further change.
const SESSION_SETTLE_MS: u32 = 150;
const CHECK_MS: u32 = 5000;

/// The stop event of a running watch, as `isize` so the backend value stays `Send`.
pub fn stop(h: isize) {
    unsafe {
        let _ = SetEvent(HANDLE(h as *mut _));
    }
}

/// Starts the watch; returns its stop event.
pub fn start(p: &Arc<WindowsPlatform>) -> Option<isize> {
    let stop = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
    let s = stop.0 as isize;
    let me = p.clone();
    std::thread::Builder::new()
        .name("privacy".into())
        .stack_size(256 * 1024)
        .spawn(move || run(me, HANDLE(s as *mut _)))
        .ok()?;
    Some(s)
}

fn records(root: &str, which: &str) -> Vec<Record> {
    let base = format!(r"{root}\{which}");
    let read = |key: String, sub: &str, non_packaged: bool| Record {
        start: calls::reg_get_qword(&format!(r"{key}\{sub}"), "LastUsedTimeStart").unwrap_or(0),
        stop: calls::reg_get_qword(&format!(r"{key}\{sub}"), "LastUsedTimeStop").unwrap_or(0),
        key: sub.to_string(),
        non_packaged,
    };
    let mut out = Vec::new();
    for sub in calls::reg_subkeys(&base) {
        if sub.eq_ignore_ascii_case("NonPackaged") {
            let np = format!(r"{base}\NonPackaged");
            for s in calls::reg_subkeys(&np) {
                out.push(read(np.clone(), &s, true));
            }
        } else {
            out.push(read(base.clone(), &sub, false));
        }
    }
    out
}

/// The creation time of a running process with that full path, as wall time.
fn started(path: &str) -> Option<Wall> {
    let file = path.rsplit('\\').next()?;
    calls::processes()
        .into_iter()
        .filter(|(_, f)| f.eq_ignore_ascii_case(file))
        .filter_map(|(pid, _)| calls::process_path_and_start(pid))
        .filter(|(p, _)| p.eq_ignore_ascii_case(path))
        .map(|(_, t)| privacy::wall_from_filetime(t))
        .min()
}

/// One list from the records, each with its package family; Holm's own program is left out.
fn list(recs: &[Record], own: &str) -> Vec<(InUse, Option<String>)> {
    let now = privacy::wall_from_filetime(calls::now_filetime());
    privacy::live_records(recs, now, started)
        .into_iter()
        .filter_map(|r| {
            let since = privacy::wall_from_filetime(r.start);
            match (r.path(), r.package()) {
                (Some(path), _) => {
                    let program = program_name(&path);
                    (!program.eq_ignore_ascii_case(own)).then(|| {
                        let d = calls::file_description(&path);
                        let e = InUse {
                            name: privacy::program_label(&program, d.as_deref()),
                            key: program,
                            since,
                        };
                        (e, None)
                    })
                }
                (None, Some(pkg)) => Some((
                    InUse {
                        name: privacy::package_label(pkg),
                        key: pkg.to_string(),
                        since,
                    },
                    Some(r.key.clone()),
                )),
                _ => None,
            }
        })
        .collect()
}

fn entries(v: Vec<(InUse, Option<String>)>) -> Vec<InUse> {
    v.into_iter().map(|(e, _)| e).collect()
}

/// Entries for the processes a live source names; "since" is when this backend first saw the process. A program that
/// cannot be read: left out for the microphone (WIN-033), listed with empty name and key for the camera (conflict 4).
fn from_pids(
    pids: &[u32],
    first: &mut HashMap<u32, holm_base::msg::Wall>,
    own: &str,
    keep_unreadable: bool,
) -> Vec<(InUse, Option<String>)> {
    let now = privacy::wall_from_filetime(calls::now_filetime());
    first.retain(|p, _| pids.contains(p));
    let me = std::process::id();
    pids.iter()
        .filter(|&&p| p != me)
        .filter_map(|&pid| {
            let since = *first.entry(pid).or_insert(now);
            match calls::process_path_and_start(pid) {
                Some((path, _)) => {
                    let program = program_name(&path);
                    if program.eq_ignore_ascii_case(own) {
                        return None;
                    }
                    let d = calls::file_description(&path);
                    Some((
                        InUse {
                            name: privacy::program_label(&program, d.as_deref()),
                            key: program,
                            since,
                        },
                        sessions::family_of(pid),
                    ))
                }
                None => keep_unreadable.then(|| {
                    (
                        InUse {
                            name: String::new(),
                            key: String::new(),
                            since,
                        },
                        None,
                    )
                }),
            }
        })
        .collect()
}

/// Opens a key for change notices; `None` when it is not there.
fn open(path: &str) -> Option<HKEY> {
    let k = calls::wide(path);
    let mut h = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            None,
            KEY_NOTIFY,
            &mut h,
        )
    }
    .is_ok()
    .then_some(h)
}

fn arm(key: Option<HKEY>, ev: HANDLE) {
    if let Some(k) = key {
        let _ = unsafe {
            RegNotifyChangeKeyValue(
                k,
                true,
                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                Some(ev),
                true,
            )
        };
    }
}

fn run(p: Arc<WindowsPlatform>, stop: HANDLE) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    watch(&p, stop);
    unsafe { CoUninitialize() };
}

fn watch(p: &Arc<WindowsPlatform>, stop: HANDLE) {
    let root = p.consent_root.clone();
    let own = program_name(&WindowsPlatform::exe());
    let keys = [
        open(&format!(r"{root}\microphone")),
        open(&format!(r"{root}\webcam")),
    ];
    // Registry microphone, registry camera, sessions, camera monitor.
    let evs: Vec<HANDLE> = (0..4)
        .filter_map(|_| unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok())
        .collect();
    if evs.len() < 4 {
        p.log("privacy events", calls::last_error());
        return;
    }
    for (k, e) in keys.iter().zip(&evs) {
        arm(*k, *e);
    }
    // A test root checks the records alone, the fallback of C.17; the live sources see the real devices.
    let live = root == CONSENT_STORE;
    let mut mic_src = live
        .then(|| MicSessions::start(evs[2].0 as isize))
        .flatten();
    let cam_src = live
        .then(|| CameraMonitor::start(evs[3].0 as isize))
        .flatten();
    p.set_cap(
        Cap::CameraMonitor,
        if cam_src.is_some() {
            Capability::Available
        } else {
            Capability::Limited("registry only")
        },
    );
    let (mut mic_first, mut cam_first) = (HashMap::new(), HashMap::new());
    let mut named = privacy::Named::default();
    let (mut mic, mut cam): (Vec<InUse>, Vec<InUse>) = (Vec::new(), Vec::new());
    let mut first = true;
    loop {
        let (mr, cr) = (records(&root, "microphone"), records(&root, "webcam"));
        // Microphone: while the session source works its list is the list, else the records.
        let m = match mic_src.as_mut() {
            Some(src) => entries(from_pids(&src.active(), &mut mic_first, &own, false)),
            None => entries(list(&mr, &own)),
        };
        let c = match &cam_src {
            Some(src) => privacy::camera_list(
                from_pids(&src.pids(), &mut cam_first, &own, true),
                list(&cr, &own),
                &mut named,
            ),
            None => entries(list(&cr, &own)),
        };
        let (m, c) = (privacy::merge(m, &mic), privacy::merge(c, &cam));
        if first || m != mic {
            p.send(PlatformEvent::Recording(m.clone()));
        }
        if first || c != cam {
            p.send(PlatformEvent::Camera(c.clone()));
        }
        first = false;
        (mic, cam) = (m, c);
        // No timer runs while nothing is in use.
        let timeout = if privacy::needs_timer(&mr) || privacy::needs_timer(&cr) {
            CHECK_MS
        } else {
            INFINITE
        };
        let handles = [stop, evs[0], evs[1], evs[2], evs[3]];
        let w = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
        if w == WAIT_OBJECT_0 {
            break;
        }
        if w == WAIT_TIMEOUT {
            continue;
        }
        let i = (w.0 - WAIT_OBJECT_0.0) as usize;
        // Settle: 300 ms after a registry notice, 150 ms after a session notice; further notices restart the wait.
        let settle = if i <= 2 { SETTLE_MS } else { SESSION_SETTLE_MS };
        loop {
            for e in &evs[2..] {
                let _ = unsafe { ResetEvent(*e) };
            }
            let w = unsafe { WaitForMultipleObjects(&[stop, evs[2], evs[3]], false, settle) };
            if w == WAIT_OBJECT_0 {
                return close(keys, evs, stop);
            }
            if w == WAIT_TIMEOUT {
                break;
            }
        }
        for (k, e) in keys.iter().zip(&evs) {
            let _ = unsafe { ResetEvent(*e) };
            arm(*k, *e);
        }
    }
    close(keys, evs, stop);
}

fn close(keys: [Option<HKEY>; 2], evs: Vec<HANDLE>, stop: HANDLE) {
    unsafe {
        for k in keys.into_iter().flatten() {
            let _ = RegCloseKey(k);
        }
        for e in evs {
            let _ = CloseHandle(e);
        }
        let _ = CloseHandle(stop);
    }
}

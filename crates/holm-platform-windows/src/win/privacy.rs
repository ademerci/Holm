//! Microphone and camera in use (WIN-033 to WIN-035, C.17), the registry record, on a thread of its own while `Privacy`
//! is wanted. The session source of the microphone and the camera monitor are not built (findings-pkg-1-2-g3 1), so
//! the records are the list for both, as C.17 says when those sources fail.

use std::sync::Arc;

use holm_base::msg::Wall;
use holm_platform::{InUse, PlatformEvent};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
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
use crate::pure::front::program_name;
use crate::pure::privacy::{self, Record};

/// Where the records live; tests use their own root under `HKCU\Software`.
pub const CONSENT_STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

const SETTLE_MS: u32 = 300;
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

/// One list from the records; Holm's own program is left out.
fn list(recs: &[Record], own: &str) -> Vec<InUse> {
    let now = privacy::wall_from_filetime(calls::now_filetime());
    privacy::live_records(recs, now, started)
        .into_iter()
        .filter_map(|r| {
            let since = privacy::wall_from_filetime(r.start);
            match (r.path(), r.package()) {
                (Some(path), _) => {
                    let program = program_name(&path);
                    // shortcut: the file description is not read yet (known name, else file name); add
                    // `GetFileVersionInfoW` when the session source is built.
                    (!program.eq_ignore_ascii_case(own)).then(|| InUse {
                        name: privacy::program_label(&program, None),
                        key: program,
                        since,
                    })
                }
                (None, Some(pkg)) => Some(InUse {
                    name: privacy::package_label(pkg),
                    key: pkg.to_string(),
                    since,
                }),
                _ => None,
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
    let root = p.consent_root.clone();
    let own = program_name(&WindowsPlatform::exe());
    let keys = [
        open(&format!(r"{root}\microphone")),
        open(&format!(r"{root}\webcam")),
    ];
    let evs: Vec<HANDLE> = (0..2)
        .filter_map(|_| unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok())
        .collect();
    if evs.len() < 2 {
        p.log("privacy events", calls::last_error());
        return;
    }
    for (k, e) in keys.iter().zip(&evs) {
        arm(*k, *e);
    }
    let (mut mic, mut cam): (Vec<InUse>, Vec<InUse>) = (Vec::new(), Vec::new());
    let mut first = true;
    loop {
        let (mr, cr) = (records(&root, "microphone"), records(&root, "webcam"));
        let m = privacy::merge(list(&mr, &own), &mic);
        let c = privacy::merge(list(&cr, &own), &cam);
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
        let handles = [stop, evs[0], evs[1]];
        let w = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
        if w == WAIT_OBJECT_0 {
            break;
        }
        if w != WAIT_TIMEOUT {
            // Settled 300 ms: let the writer finish, then arm again and read.
            let _ = unsafe { WaitForMultipleObjects(&[stop], false, SETTLE_MS) };
            for (k, e) in keys.iter().zip(&evs) {
                let _ = unsafe { ResetEvent(*e) };
                arm(*k, *e);
            }
        }
    }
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

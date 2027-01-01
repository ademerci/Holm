//! The notification database watch (WIN-038, C.18, architecture 3.5) on a thread of its own while `Notifications` is
//! wanted: a folder change notice, the fingerprint 0.7 s and 2.5 s after it and every 60 s, `NotificationsChanged`, and
//! the badges from a private copy of the database.

use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use holm_base::msg::{Mono, Wall};
use holm_platform::{Cap, Capability, PlatformEvent};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
use windows::core::PCWSTR;

use super::WindowsPlatform;
use super::env::mono_now;
use crate::pure::badges::{AFTER_EVENT_MS, Fingerprint, SAFETY_MS, Watch, badges};
use crate::pure::sqlite::Cell;

const QUERY: &str = "select h.PrimaryId, n.Payload, n.Id, n.ArrivalTime from Notification n join NotificationHandler h \
                     on h.RecordId = n.HandlerId where n.Type = 'badge' order by n.ArrivalTime, n.Id";
const SHARE_ALL: u32 = 7;
const REPARSE: u32 = 0x400;

/// `%LOCALAPPDATA%\Microsoft\Windows\Notifications`.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|l| PathBuf::from(l).join(r"Microsoft\Windows\Notifications"))
}

/// Starts the watch of `dir`; returns its stop event (see `privacy::stop`).
pub fn start(p: &Arc<WindowsPlatform>, dir: PathBuf) -> Option<isize> {
    let stop = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
    let s = stop.0 as isize;
    let me = p.clone();
    std::thread::Builder::new()
        .name("badges".into())
        .stack_size(256 * 1024)
        .spawn(move || run(me, dir, HANDLE(s as *mut _)))
        .ok()?;
    Some(s)
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect()
}

fn share_all(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .open(p)
}

fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.last_write_time()))
}

pub fn fingerprint(dir: &Path) -> Fingerprint {
    let mut shm_head = Vec::new();
    if let Ok(f) = share_all(&dir.join("wpndatabase.db-shm")) {
        let _ = f.take(48).read_to_end(&mut shm_head);
    }
    Fingerprint {
        db: stamp(&dir.join("wpndatabase.db")),
        wal: stamp(&dir.join("wpndatabase.db-wal")),
        shm_head,
    }
}

/// `%TEMP%\Holm\Badges` (formats-files 10.4); none if a level is a link.
fn temp_root() -> Option<PathBuf> {
    let holm = std::env::temp_dir().join("Holm");
    let badges = holm.join("Badges");
    for d in [&holm, &badges] {
        std::fs::create_dir_all(d).ok()?;
        let m = std::fs::symlink_metadata(d).ok()?;
        if m.file_type().is_symlink() || m.file_attributes() & REPARSE != 0 {
            return None;
        }
    }
    Some(badges)
}

/// Folders left over by a crash.
fn clean_leftovers() {
    if let Some(root) = temp_root() {
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Copies the database and its log into a new private folder, queries the copy and deletes the folder at once.
type Row = (String, Vec<u8>, i64, i64);

pub fn read(dir: &Path) -> Option<Vec<Row>> {
    static N: AtomicU32 = AtomicU32::new(0);
    let tmp = temp_root()?.join(format!(
        "{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&tmp).ok()?;
    let got = (|| {
        for name in ["wpndatabase.db", "wpndatabase.db-wal"] {
            let Ok(mut from) = share_all(&dir.join(name)) else {
                // The log may be missing; the database may not.
                if name.ends_with("-wal") {
                    continue;
                }
                return None;
            };
            let mut to = std::fs::File::create(tmp.join(name)).ok()?;
            std::io::copy(&mut from, &mut to).ok()?;
        }
        let rows = super::sqlite::copy_rows(&tmp.join("wpndatabase.db"), QUERY).ok()?;
        rows.into_iter()
            .map(|r| match r.as_slice() {
                [
                    Cell::Text(app),
                    payload,
                    Cell::Integer(id),
                    Cell::Integer(at),
                ] => {
                    let payload = match payload {
                        Cell::Bytes(b) => b.clone(),
                        Cell::Text(t) => t.clone().into_bytes(),
                        _ => Vec::new(),
                    };
                    Some((app.clone(), payload, *id, *at))
                }
                _ => None,
            })
            .collect()
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    got
}

fn now_wall() -> Wall {
    Wall(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0),
    )
}

struct State {
    watch: Watch,
    logged: bool,
    /// Last `NotificationsChanged` while reads fail (at most once a minute then).
    last_changed: Option<Mono>,
}

fn look(p: &WindowsPlatform, dir: &Path, s: &mut State) -> bool {
    let now = mono_now();
    let (changed, copy) = s.watch.compare(fingerprint(dir), now);
    if changed {
        // A changed fingerprint without a copy means reads failed: at most once a minute.
        let quiet = !copy && s.last_changed.is_some_and(|t| now.0 < t.0 + SAFETY_MS);
        if !quiet {
            s.last_changed = Some(now);
            p.send(PlatformEvent::NotificationsChanged);
        }
    }
    if !copy {
        return changed;
    }
    match read(dir) {
        Some(rows) => {
            s.logged = false;
            p.set_cap(Cap::BadgeCounts, Capability::Available);
            p.send(PlatformEvent::Badges(badges(&rows, now_wall())));
        }
        None => {
            s.watch.failed(now);
            p.set_cap(Cap::BadgeCounts, Capability::Limited("no numbers"));
            if !s.logged {
                s.logged = true;
                p.log("badges", 0);
            }
        }
    }
    changed
}

fn run(p: Arc<WindowsPlatform>, dir: PathBuf, stop: HANDLE) {
    clean_leftovers();
    // shortcut: a folder change notice instead of `ReadDirectoryChangesW` names; the fingerprint decides what changed.
    let change = unsafe {
        FindFirstChangeNotificationW(
            PCWSTR(wide(&dir).as_ptr()),
            false,
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
        )
    }
    .ok();
    let mut s = State {
        watch: Watch::default(),
        logged: false,
        last_changed: None,
    };
    // The first look reads and sends the whole set (start of the topic).
    look(&p, &dir, &mut s);
    // diag.log: safety looks that found a change no folder event announced.
    let mut unannounced: i64 = 0;
    let mut due: Vec<u64> = Vec::new();
    let mut safety = mono_now().0 + SAFETY_MS;
    loop {
        let now = mono_now().0;
        let next = due.iter().copied().min().unwrap_or(safety).min(safety);
        let wait = next.saturating_sub(now).min(u32::MAX as u64) as u32;
        let handles: Vec<HANDLE> = [Some(stop), change].into_iter().flatten().collect();
        let r = unsafe { WaitForMultipleObjects(&handles, false, wait) };
        if r == WAIT_OBJECT_0 {
            break;
        }
        let now = mono_now().0;
        if r.0 == WAIT_OBJECT_0.0 + 1 {
            if let Some(c) = change {
                let _ = unsafe { FindNextChangeNotification(c) };
            }
            due.retain(|&t| t > now);
            due.extend(AFTER_EVENT_MS.iter().map(|ms| now + ms));
            continue;
        }
        let was_due = due.iter().any(|&t| t <= now);
        due.retain(|&t| t > now);
        if (was_due || now >= safety) && look(&p, &dir, &mut s) && !was_due {
            unannounced += 1;
            p.log("badges unannounced change", unannounced);
        }
        if now >= safety {
            safety = now + SAFETY_MS;
        }
    }
    if let Some(c) = change {
        let _ = unsafe { FindCloseChangeNotification(c) };
    }
    let _ = unsafe { CloseHandle(stop) };
}

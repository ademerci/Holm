//! Folder watches (C.26) on the system events thread: `ReadDirectoryChangesW`, not recursive, overlapped, its event
//! handle waited on by the thread's loop. A missing folder: its parent is watched until it appears.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use holm_platform::KnownFolder;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::PCWSTR;

use super::WindowsPlatform;
use crate::pure::watch::{Kind, Tracker, parse};

struct Watch {
    tracker: Tracker,
    /// Watching the parent for the folder to appear.
    parent: bool,
    dir: HANDLE,
    event: HANDLE,
    ov: Box<OVERLAPPED>,
    buf: Box<[u32; 4096]>,
}

thread_local! {
    static W: RefCell<Vec<Watch>> = const { RefCell::new(Vec::new()) };
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain([0])
        .collect()
}

fn listing(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

fn open(dir: &Path) -> Option<HANDLE> {
    unsafe {
        CreateFileW(
            PCWSTR(wide(dir).as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
        .ok()
    }
}

impl Watch {
    fn arm(&mut self) -> bool {
        let filter = if self.parent {
            FILE_NOTIFY_CHANGE_DIR_NAME
        } else {
            FILE_NOTIFY_CHANGE_FILE_NAME
        };
        self.ov.hEvent = self.event;
        unsafe {
            ReadDirectoryChangesW(
                self.dir,
                self.buf.as_mut_ptr() as *mut _,
                (self.buf.len() * 4) as u32,
                false,
                filter,
                None,
                Some(&mut *self.ov),
                None,
            )
            .is_ok()
        }
    }

    fn close(&mut self) {
        unsafe {
            let _ = CancelIoEx(self.dir, Some(&*self.ov));
            let mut n = 0;
            let _ = GetOverlappedResult(self.dir, &*self.ov, &mut n, true);
            let _ = CloseHandle(self.dir);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.close();
        let _ = unsafe { CloseHandle(self.event) };
    }
}

fn folder(p: &WindowsPlatform, kind: Kind) -> Option<PathBuf> {
    let which = match kind {
        Kind::Downloads => KnownFolder::Downloads,
        Kind::Screenshots => KnownFolder::Screenshots,
    };
    #[cfg(test)]
    if let Some((_, f)) = p
        .test_folders
        .lock()
        .unwrap()
        .iter()
        .find(|(k, _)| *k == which)
    {
        return Some(f.clone());
    }
    let _ = p;
    super::calls::known_folder(which).or_else(|| {
        // Screenshots not made yet: its usual place under Pictures, watched through its parent.
        (kind == Kind::Screenshots)
            .then(|| std::env::var_os("USERPROFILE"))
            .flatten()
            .map(|u| PathBuf::from(u).join("Pictures").join("Screenshots"))
    })
}

/// Starts one watch; the folder is asked from Windows each time, so a moved folder is found.
fn start(p: &WindowsPlatform, kind: Kind) -> Option<Watch> {
    let Some(dir) = folder(p, kind) else {
        p.log("watch folder", 0);
        return None;
    };
    let mut tracker = Tracker::new(kind, &dir);
    let (parent, h, events) = if dir.is_dir() {
        let h = open(&dir)?;
        let ev = tracker.found(listing(&dir));
        (false, h, ev)
    } else {
        let Some(h) = dir.parent().and_then(open) else {
            p.log("watch parent", super::calls::last_error());
            return None;
        };
        (true, h, tracker.missing())
    };
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
    let mut w = Watch {
        tracker,
        parent,
        dir: h,
        event,
        ov: Box::default(),
        buf: Box::new([0; 4096]),
    };
    if !w.arm() {
        p.log("watch", super::calls::last_error());
        return None;
    }
    for e in events {
        p.send(e);
    }
    Some(w)
}

/// Brings the watches in line with what was asked.
pub fn sync(p: &Arc<WindowsPlatform>, downloads: bool, shots: bool) {
    W.with(|w| {
        let mut w = w.borrow_mut();
        for (kind, on) in [(Kind::Downloads, downloads), (Kind::Screenshots, shots)] {
            let has = w.iter().any(|x| x.tracker.kind == kind);
            if on && !has {
                w.extend(start(p, kind));
            } else if !on && has {
                w.retain(|x| x.tracker.kind != kind);
            }
        }
    });
}

pub fn handles() -> Vec<HANDLE> {
    W.with(|w| w.borrow().iter().map(|x| x.event).collect())
}

/// The event of watch `i` fired.
pub fn fired(p: &Arc<WindowsPlatform>, i: usize) {
    W.with(|cell| {
        let mut all = cell.borrow_mut();
        let Some(w) = all.get_mut(i) else { return };
        let mut n = 0u32;
        let ok = unsafe { GetOverlappedResult(w.dir, &*w.ov, &mut n, false) }.is_ok();
        let events = if !ok {
            // The folder went away or the handle broke: start over (the parent is watched if it is gone).
            p.log("watch lost", super::calls::last_error());
            let kind = w.tracker.kind;
            all.remove(i);
            all.extend(start(p, kind));
            return;
        } else if w.parent {
            if w.tracker.dir.is_dir() {
                let Some(h) = open(&w.tracker.dir) else {
                    return;
                };
                w.close();
                w.dir = h;
                w.parent = false;
                let names = listing(&w.tracker.dir);
                w.tracker.appeared(names)
            } else {
                Vec::new()
            }
        } else if n == 0 {
            // A lost batch: list and compare.
            let names = listing(&w.tracker.dir);
            w.tracker.relisted(names)
        } else {
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    w.buf.as_ptr() as *const u8,
                    (n as usize).min(w.buf.len() * 4),
                )
            };
            let changes = parse(bytes);
            w.tracker.changes(changes)
        };
        if !w.arm() {
            p.log("watch", super::calls::last_error());
        }
        for e in events {
            p.send(e);
        }
    });
}

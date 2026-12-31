//! Helper files from an earlier run (`storage.md` S5, SET-032; `formats-files.md` 3).

use crate::fsx;
use std::path::Path;

/// Where a sweep runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The data folder itself.
    Data,
    /// `designs/` and `gifs/`.
    Sub,
    /// The Linux autostart folder.
    Autostart,
}

fn hex_tail(s: &str, n: usize, end: &str) -> Option<usize> {
    let body = s.strip_suffix(end)?;
    let tail = body.get(body.len().checked_sub(n)?..)?;
    tail.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then_some(body.len() - n)
}

/// True only for the exact helper patterns; hex in either case.
pub fn is_helper(name: &str, place: Place) -> bool {
    let tmp12 = |name: &str| {
        hex_tail(name, 12, ".tmp").is_some_and(|i| i >= 2 && name.as_bytes()[i - 1] == b'.')
    };
    match place {
        Place::Autostart => {
            name.strip_prefix("holm.desktop.")
                .is_some_and(|r| r.len() == 16)
                && tmp12(name)
        }
        Place::Sub => tmp12(name),
        Place::Data => {
            tmp12(name)
                || name == "achievements.json.tmp"
                || name
                    .strip_prefix(".secret-")
                    .is_some_and(|r| r.len() == 20 && hex_tail(r, 16, ".tmp") == Some(0))
        }
    }
}

/// Deletes the helper files directly in `folder` (links themselves, never what they point to). Returns how many.
pub fn sweep(folder: &Path, place: Place) -> usize {
    if fsx::entry_is_link(folder) {
        return 0;
    }
    let Ok(dir) = std::fs::read_dir(folder) else {
        return 0;
    };
    let mut n = 0;
    for e in dir.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let is_dir = fsx::lstat(&e.path())
            .ok()
            .flatten()
            .is_some_and(|m| m.is_dir() && !fsx::is_link(&m));
        if !is_dir && is_helper(&name, place) && std::fs::remove_file(e.path()).is_ok() {
            n += 1;
        }
    }
    n
}

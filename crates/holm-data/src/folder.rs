//! The data folder and the other folders (`storage.md` S1 and S8, `formats-files.md` 2 and 10). The one function
//! that reads the real environment is in the program crate `holm`; these get every value from their caller.

use crate::{LoadFailure, fsx};
use std::path::{Path, PathBuf};

/// The data folder of S1, step 1. `holm_data` is read only by a developer build: a non-empty absolute path wins.
/// `system` is `%APPDATA%\Holm` on Windows or `linux_place` on Linux, from the caller.
pub fn choose(
    developer: bool,
    holm_data: Option<&str>,
    system: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(p) = holm_data.filter(|p| developer && !p.is_empty() && Path::new(p).is_absolute())
    {
        return Some(PathBuf::from(p));
    }
    system
}

/// Linux: `$XDG_CONFIG_HOME/Holm` if that is absolute, else `~/.config/Holm`.
pub fn linux_place(xdg_config_home: Option<&str>, home: Option<&Path>) -> Option<PathBuf> {
    match xdg_config_home.filter(|x| Path::new(x).is_absolute()) {
        Some(x) => Some(Path::new(x).join("Holm")),
        None => home.map(|h| h.join(".config").join("Holm")),
    }
}

/// Windows: `%APPDATA%\Holm` (the roaming folder comes from the backend's known folder).
pub fn windows_place(roaming: Option<&Path>) -> Option<PathBuf> {
    roaming.map(|r| r.join("Holm"))
}

/// `HOLM_DEV_TOP`: device pixels, may be negative; a release build never reads it, an unusable value is ignored.
pub fn dev_top(developer: bool, value: Option<&str>) -> Option<i32> {
    developer.then_some(())?;
    value?.trim().parse().ok()
}

/// Why the data folder cannot be used (S1, steps 2 and 3), with the path the message names.
#[derive(Debug, PartialEq, Eq)]
pub enum FolderFault {
    Link(PathBuf),
    NoFolder(PathBuf),
}

impl FolderFault {
    pub fn reason(&self) -> LoadFailure {
        match self {
            FolderFault::Link(_) => LoadFailure::Link,
            FolderFault::NoFolder(_) => LoadFailure::NoFolder,
        }
    }
}

/// S1, steps 2, 3 and 5. The folder itself and `settings.json` are checked without following links; nothing is
/// created or changed behind a link. Missing folders are created private. `tighten` (the Holm that holds the lock)
/// sets, on Linux, the folder to 0700 and each direct entry that is not a link to 0600 or 0700.
pub fn prepare(folder: &Path, tighten: bool) -> Result<(), FolderFault> {
    for p in [folder.to_path_buf(), folder.join("settings.json")] {
        if fsx::entry_is_link(&p) {
            return Err(FolderFault::Link(p));
        }
    }
    make_all(folder).map_err(|_| FolderFault::NoFolder(folder.to_path_buf()))?;
    if tighten {
        tighten_rights(folder);
    }
    Ok(())
}

fn make_all(folder: &Path) -> std::io::Result<()> {
    if let Some(parent) = folder.parent().filter(|p| !p.as_os_str().is_empty())
        && fsx::lstat(parent)?.is_none()
    {
        make_all(parent)?;
    }
    // Folders above may be links and are followed; only the data folder itself must not be one.
    match std::fs::metadata(folder) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(std::io::Error::other("not a folder")),
        Err(_) => fsx::ensure_private_dir(folder),
    }
}

#[cfg(unix)]
fn tighten_rights(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let set = |f: std::fs::File, mode| {
        let _ = f.set_permissions(std::fs::Permissions::from_mode(mode));
    };
    if let Ok(f) = std::fs::File::open(folder) {
        set(f, 0o700);
    }
    let Ok(dir) = std::fs::read_dir(folder) else {
        return;
    };
    for e in dir.flatten() {
        // Through a handle opened without following links; a link fails to open and is left alone.
        if let Ok(f) = fsx::open_nofollow(&e.path()) {
            let mode = if f.metadata().is_ok_and(|m| m.is_dir()) {
                0o700
            } else {
                0o600
            };
            set(f, mode);
        }
    }
}

#[cfg(not(unix))]
fn tighten_rights(_: &Path) {}

/// A temporary-folder purpose (10.4): not empty or white space, no `..`, `/` or `\`.
pub fn purpose_ok(purpose: &str) -> bool {
    !purpose.trim().is_empty() && !purpose.contains("..") && !purpose.contains(['/', '\\'])
}

/// A `Later/` id: exactly 32 hex digits (10.3).
pub fn later_id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

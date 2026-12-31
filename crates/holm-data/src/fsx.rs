//! Small file-system rules shared by every file: links, private creation, error kinds (`formats-files.md` 3).

use crate::{LoadFailure, SaveError};
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
#[cfg(windows)]
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86")))]
pub(crate) const O_NOFOLLOW: i32 = 0o400000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "x86_64", target_arch = "x86"))
))]
pub(crate) const O_NOFOLLOW: i32 = 0o100000;
#[cfg(all(unix, not(target_os = "linux")))]
pub(crate) const O_NOFOLLOW: i32 = 0x100;
#[cfg(unix)]
const ELOOP: i32 = 40;

/// A link: on Linux a symbolic link, on Windows any reparse point (`formats-files.md` 3, *Link*).
pub fn is_link(m: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

/// The entry itself, links not followed; `None` when it does not exist.
pub fn lstat(path: &Path) -> io::Result<Option<Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// True when the entry exists and is a link (also one that points nowhere).
pub fn entry_is_link(path: &Path) -> bool {
    matches!(lstat(path), Ok(Some(m)) if is_link(&m))
}

/// Why an open without following links failed.
#[derive(Debug)]
pub enum OpenFault {
    Missing,
    Link,
    Io(io::Error),
}

/// Opens an existing file for reading without following links; the link state is checked on the handle.
pub fn open_nofollow(path: &Path) -> Result<File, OpenFault> {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(O_NOFOLLOW);
    }
    match o.open(path) {
        Ok(f) => {
            let m = f.metadata().map_err(OpenFault::Io)?;
            if is_link(&m) {
                return Err(OpenFault::Link);
            }
            Ok(f)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(OpenFault::Missing),
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(ELOOP) => Err(OpenFault::Link),
        Err(e) => Err(OpenFault::Io(e)),
    }
}

/// Creates a new file, never opening one that exists, private from the first byte (0600 on Linux).
pub fn create_private_new(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(O_NOFOLLOW);
    }
    o.open(path)
}

/// Creates a folder private (0700 on Linux) if it is missing; an existing link is refused.
pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    match lstat(path)? {
        Some(m) if is_link(&m) => Err(io::Error::other("link")),
        Some(m) if m.is_dir() => Ok(()),
        Some(_) => Err(io::Error::other("not a folder")),
        None => {
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut b = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            match b.create(path) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => ensure_private_dir(path),
                r => r,
            }
        }
    }
}

/// Forces a folder's entries to the disk (Linux, after a rename); nothing on Windows.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

#[cfg(windows)]
const DISK_FULL: &[i32] = &[112, 39];
#[cfg(not(windows))]
const DISK_FULL: &[i32] = &[28, 122];
#[cfg(windows)]
const IN_USE: &[i32] = &[32, 33];
#[cfg(not(windows))]
const IN_USE: &[i32] = &[11, 16, 4, 26];

/// The kind of a write error (`storage.md` S10 row 13 for disk full).
pub fn save_error(e: &io::Error) -> SaveError {
    let n = e.raw_os_error();
    match n {
        Some(n) if DISK_FULL.contains(&n) => SaveError::DiskFull,
        Some(n) if IN_USE.contains(&n) => SaveError::Busy,
        _ if e.kind() == io::ErrorKind::PermissionDenied => SaveError::NoRights,
        Some(n) => SaveError::Other(n),
        None => SaveError::Other(0),
    }
}

/// The kind of a read error (`storage.md` S3, step 4): missing rights, else a passing error.
pub fn load_failure(e: &io::Error) -> LoadFailure {
    if e.kind() == io::ErrorKind::PermissionDenied {
        LoadFailure::NoRights
    } else {
        LoadFailure::Busy
    }
}

/// True for an error the Windows replace retries: a sharing violation or access denied.
pub fn replace_held(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

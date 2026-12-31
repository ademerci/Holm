//! One atomic write (`storage.md` S5, steps 2 to 7; `formats-files.md` 3).

use crate::{SaveError, fsx, hex};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The replacing rename the program hands in (`crates.md` E1 rule 5); Linux and tests use `std::fs::rename`.
pub type Replace<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

/// Checks the helper file's bytes before the rename.
pub type Verify<'a> = &'a dyn Fn(&[u8]) -> bool;

/// What the write checks besides the bytes.
#[derive(Default)]
pub struct Checks<'a> {
    /// S5, step 5: the SHA-256 of the target as last seen (`Some(None)`: it was missing). `None` skips the check
    /// (designs, GIFs, the journal and the other files).
    pub last_seen: Option<Option<[u8; 32]>>,
    /// S5, step 4: read the helper file again and check it before the rename (sealed `chats.json`).
    pub verify: Option<Verify<'a>>,
    /// The file's limit of *Limits*; bytes over it are not written (`TooLarge`).
    pub limit: Option<u64>,
}

/// The helper name `<name>.<12 hex>.tmp` (6 random bytes from `holm-crypto`, lower case).
pub fn helper_path(target: &Path) -> Result<PathBuf, SaveError> {
    let r = holm_crypto::random_bytes::<6>().map_err(|_| SaveError::Other(0))?;
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", hex(&r)));
    Ok(target.with_file_name(name))
}

/// Writes `bytes` to `target` all or nothing; returns the SHA-256 of what is now on disk.
/// On any error the helper file is deleted and the target is untouched.
pub fn atomic_write(
    target: &Path,
    bytes: &[u8],
    checks: &Checks,
    replace: Replace,
) -> Result<[u8; 32], SaveError> {
    if checks.limit.is_some_and(|l| bytes.len() as u64 > l) {
        return Err(SaveError::TooLarge);
    }
    let folder = target.parent().ok_or(SaveError::Other(0))?;
    if fsx::entry_is_link(folder) {
        return Err(SaveError::Link);
    }
    fsx::ensure_private_dir(folder).map_err(|e| fsx::save_error(&e))?;
    if fsx::entry_is_link(target) {
        return Err(SaveError::Link);
    }
    let helper = helper_path(target)?;
    let r = write_then_replace(target, &helper, bytes, checks, replace);
    if r.is_err() {
        let _ = std::fs::remove_file(&helper);
    }
    r
}

fn write_then_replace(
    target: &Path,
    helper: &Path,
    bytes: &[u8],
    checks: &Checks,
    replace: Replace,
) -> Result<[u8; 32], SaveError> {
    let err = |e: io::Error| fsx::save_error(&e);
    let mut f = fsx::create_private_new(helper).map_err(err)?;
    f.write_all(bytes).map_err(err)?;
    f.sync_all().map_err(err)?;
    drop(f);
    if let Some(verify) = checks.verify {
        let back = std::fs::read(helper).map_err(err)?;
        if !verify(&back) {
            return Err(SaveError::Seal);
        }
    }
    if let Some(seen) = checks.last_seen {
        // A missing target lets the write go on; a target that was missing and exists now was written by somebody else.
        match crate::read::current_sha(target) {
            Ok(None) => {}
            Ok(now) if now == seen => {}
            Ok(_) => return Err(SaveError::Changed),
            Err(crate::LoadFailure::Link) => return Err(SaveError::Link),
            Err(crate::LoadFailure::NoRights) => return Err(SaveError::NoRights),
            Err(_) => return Err(SaveError::Busy),
        }
    }
    replace_with_retry(helper, target, replace).map_err(err)?;
    let _ = fsx::sync_dir(target.parent().unwrap_or(Path::new(".")));
    Ok(holm_crypto::sha256(&[bytes]))
}

/// Windows: a sharing violation or access denied is tried again every 100 ms for 2 s (a virus scanner).
fn replace_with_retry(from: &Path, to: &Path, replace: Replace) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match replace(from, to) {
            Err(e) if cfg!(windows) && fsx::replace_held(&e) && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            r => return r,
        }
    }
}

/// The rename used on Linux and in tests.
pub fn std_rename(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

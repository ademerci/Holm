//! Set-aside copies of files that could not be read (`storage.md` S6, rule 5; `formats-files.md` 10.6).

use crate::read::{Read, read_file};
use crate::{LoadFailure, SaveError, fsx};
use std::io::Write as _;
use std::path::Path;

/// Civil UTC date and time of Unix seconds (proleptic Gregorian).
pub fn civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        m,
        d,
        (rest / 3600) as u32,
        (rest / 60 % 60) as u32,
        (rest % 60) as u32,
    )
}

/// The candidate names of a copy: `<file>.unreadable-<yyyyMMdd-HHmmss>` in UTC, then `-2`, `-3` and so on;
/// for `totp.json` first `totp.json.unreadable`.
pub fn names(file: &str, now_unix: i64) -> impl Iterator<Item = String> {
    let (y, mo, d, h, mi, s) = civil(now_unix);
    let base = format!("{file}.unreadable-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}");
    let first = (file == "totp.json").then(|| format!("{file}.unreadable"));
    first
        .into_iter()
        .chain(std::iter::once(base.clone()))
        .chain((2u32..).map(move |n| format!("{base}-{n}")))
}

/// Copies `folder/file` under a new name that is never reused: created new, private, forced to the disk, read back
/// and compared byte for byte. Never moves, never overwrites. Returns the copy's name.
pub fn set_aside(folder: &Path, file: &str, now_unix: i64) -> Result<String, SaveError> {
    let bytes = match read_file(&folder.join(file), u64::MAX / 2) {
        Read::Got { bytes, .. } => bytes,
        Read::Missing => return Err(SaveError::Other(2)),
        Read::Failed(LoadFailure::Link) => return Err(SaveError::Link),
        Read::Failed(LoadFailure::NoRights) => return Err(SaveError::NoRights),
        Read::Failed(_) => return Err(SaveError::Busy),
    };
    copy_new(folder, file, &bytes, now_unix)
}

/// The copy of `bytes` (also those of a file whose last-read bytes are held in memory).
pub fn copy_new(
    folder: &Path,
    file: &str,
    bytes: &[u8],
    now_unix: i64,
) -> Result<String, SaveError> {
    for name in names(file, now_unix).take(10_000) {
        let path = folder.join(&name);
        let mut f = match fsx::create_private_new(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fsx::save_error(&e)),
        };
        let done = f.write_all(bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = done {
            let _ = std::fs::remove_file(&path);
            return Err(fsx::save_error(&e));
        }
        return match std::fs::read(&path) {
            Ok(back) if back == bytes => Ok(name),
            // An incomplete copy is not a copy; it is left out of the way under its own name.
            Ok(_) => Err(SaveError::Other(0)),
            Err(e) => Err(fsx::save_error(&e)),
        };
    }
    Err(SaveError::Other(0))
}

/// True when a set-aside copy of `file` with exactly these bytes exists (`storage.md` S3, step 6).
pub fn has_copy(folder: &Path, file: &str, sha256: &[u8; 32]) -> bool {
    let prefix = format!("{file}.unreadable");
    let Ok(dir) = std::fs::read_dir(folder) else {
        return false;
    };
    dir.flatten().any(|e| {
        e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix))
            && matches!(read_file(&e.path(), u64::MAX / 2), Read::Got { sha256: s, .. } if s == *sha256)
    })
}

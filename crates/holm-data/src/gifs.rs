//! The GIF cache `gifs/` (`formats-files.md` 10.2, `storage.md` S8).

use crate::fsx;
use std::path::Path;

/// At most this many files are kept.
pub const KEEP: usize = 150;
/// One GIF at most, before sealing.
pub const MAX_GIF: u64 = 10 * 1024 * 1024;
/// The mark of a sealed cache file.
pub const MARK: &[u8] = b"HMG1\n";

/// `<first 32 of the upper-case hex SHA-256 of the cleaned link>.gif`.
pub fn file_name(clean_link: &str) -> String {
    let h = crate::hex(&holm_crypto::sha256(&[clean_link.as_bytes()])).to_uppercase();
    format!("{}.gif", &h[..32])
}

/// Keeps the `KEEP` `*.gif` files with the newest change time and deletes the rest (links themselves, never followed).
/// Returns how many were deleted. Needs the write permit; the caller checks it.
pub fn prune(folder: &Path) -> usize {
    if fsx::entry_is_link(folder) {
        return 0;
    }
    let Ok(dir) = std::fs::read_dir(folder) else {
        return 0;
    };
    let mut files: Vec<_> = dir
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.ends_with(".gif")))
        .filter_map(|e| {
            let m = fsx::lstat(&e.path()).ok()??;
            (!m.is_dir()).then(|| (m.modified().ok(), e.path()))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .iter()
        .skip(KEEP)
        .filter(|(_, p)| std::fs::remove_file(p).is_ok())
        .count()
}

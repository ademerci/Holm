//! Left-overs (`update.md` H, table T7, UPD-035): which names may be removed, and when. The job lists and deletes.

use crate::plan::is_id;

/// Nothing modified in the last 60 s is deleted (H).
pub const QUIET_SECONDS: u64 = 60;

/// A name beside the running program: `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`,
/// `.winnotch-failed-<id>.exe`. Never `.winnotch-previous-<id>.exe`.
pub fn is_program_leftover(name: &str) -> bool {
    let id_between = |pre: &str, post: &str| {
        name.strip_prefix(pre)
            .and_then(|r| r.strip_suffix(post))
            .is_some_and(is_id)
    };
    id_between(".winnotch-write-", "")
        || id_between(".winnotch-update-", ".tmp")
        || id_between(".winnotch-failed-", ".exe")
}

/// An outer download folder directly in `<temp>`: `Holm-update-<id>` or `WinNotch-update-<id>`.
pub fn is_download_folder(name: &str) -> bool {
    ["Holm-update-", "WinNotch-update-"]
        .iter()
        .any(|p| name.strip_prefix(p).is_some_and(is_id))
}

/// A file inside `<outer>/<id2>/`. `WinNotch-update-` folders hold only `Holm.exe`.
pub fn is_download_file(outer: &str, name: &str) -> bool {
    if outer.starts_with("WinNotch-update-") {
        name == "Holm.exe"
    } else {
        matches!(name, "Holm.exe" | "download.zip" | "download.sig")
    }
}

/// A file of a work folder `Updates/<id>/` (ours and the old updater's).
pub fn is_work_file(name: &str) -> bool {
    matches!(
        name,
        "install.ps1" | "helper.exe" | "plan.json" | "ready" | "go" | "cancel" | "error.txt"
    )
}

/// A badges folder directly in `<temp>`: `Holm-badges-<number>-<id>` or `WinNotch-badges-<number>-<id>`;
/// returns the process number, which must not run (SET-020).
pub fn badges_folder(name: &str) -> Option<u32> {
    let rest = name
        .strip_prefix("Holm-badges-")
        .or_else(|| name.strip_prefix("WinNotch-badges-"))?;
    let (number, id) = rest.split_once('-')?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) || !is_id(id) {
        return None;
    }
    number.parse().ok()
}

/// A file of a badges folder.
pub fn is_badges_file(name: &str) -> bool {
    matches!(
        name,
        "wpndatabase.db" | "wpndatabase.db-wal" | "wpndatabase.db-shm"
    )
}

/// T7 for an entry whose name matched: delete only a regular file, never a link, not modified in the last 60 s.
pub fn may_delete(is_link: bool, is_regular_file: bool, age_seconds: u64) -> bool {
    !is_link && is_regular_file && age_seconds >= QUIET_SECONDS
}

/// T7 for a folder after its known files are deleted: only when empty now, not a link, and, if it was already
/// empty before, not modified in the last 60 s (its time taken before its files were deleted).
pub fn may_remove_folder(
    is_link: bool,
    empty_now: bool,
    was_empty: bool,
    age_seconds: u64,
) -> bool {
    !is_link && empty_now && (!was_empty || age_seconds >= QUIET_SECONDS)
}

/// The row of a left `error.txt` (H): UTF-8, two lines ending in LF, the first one digit 1 to 6; else `None`
/// (an old updater's file, which is only deleted).
pub fn error_row(bytes: &[u8]) -> Option<u8> {
    let text = std::str::from_utf8(bytes).ok()?;
    let body = text.strip_suffix('\n')?;
    let (first, second) = body.split_once('\n')?;
    if second.contains('\n') {
        return None;
    }
    match first.as_bytes() {
        [d @ b'1'..=b'6'] => Some(d - b'0'),
        _ => None,
    }
}

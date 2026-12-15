//! Free and total bytes of the system drive, for the low-space card (`DriveInfo` in C#).

use std::path::Path;

/// `(free, total)` bytes the user may use on the drive holding `root`.
#[cfg(windows)]
pub fn space(root: &Path) -> Option<(i64, i64)> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is NUL-terminated UTF-16; the out-pointers are valid locals.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0 && total > 0).then(|| (clamp(free), clamp(total)))
}

#[cfg(target_os = "linux")]
pub fn space(root: &Path) -> Option<(i64, i64)> {
    let vfs = rustix::fs::statvfs(root).ok()?;
    let block = if vfs.f_frsize > 0 { vfs.f_frsize } else { vfs.f_bsize };
    let total = vfs.f_blocks.saturating_mul(block);
    (total > 0).then(|| (clamp(vfs.f_bavail.saturating_mul(block)), clamp(total)))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn space(_root: &Path) -> Option<(i64, i64)> {
    None
}

#[cfg(any(windows, target_os = "linux"))]
fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_drive_holding_this_folder_has_room_and_a_size() {
        let here = std::env::current_dir().unwrap();
        let root = here.ancestors().last().unwrap();
        let (free, total) = super::space(root).expect("space of the current drive");
        assert!(total > 0 && free >= 0 && free <= total);
    }
}

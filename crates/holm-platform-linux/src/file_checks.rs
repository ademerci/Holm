//! Bounded, non-symlink, regular-file checks and reads for untrusted local paths
//! (MPRIS `artUrl`, notification icons, `.desktop` files).
//!
//! Uses Linux `statx` with `AT_SYMLINK_NOFOLLOW` before opening so FIFOs, sockets,
//! symlinks, and device nodes such as `/dev/zero` are rejected without blocking or
//! traversing links.

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use rustix::fs::{AtFlags, StatxFlags, statx};

const STATX_TYPE: u32 = 0x0001;
const S_IFMT: u16 = 0o170000;
const S_IFREG: u16 = 0o100000;
const CHUNK_SIZE: usize = 16 * 1024;

/// Checks whether `path` is a non-empty, non-symlink regular file whose size is `<= max_bytes`.
pub fn is_regular_file(path: &Path, max_bytes: u64) -> bool {
    let Some(s) = path.to_str() else {
        return false;
    };
    if s.trim().is_empty() || s.contains('\0') {
        return false;
    }

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return false;
    }

    if !is_linux_regular_file(path) {
        return false;
    }

    meta.len() <= max_bytes
}

fn is_linux_regular_file(path: &Path) -> bool {
    match statx(
        rustix::fs::CWD,
        path,
        AtFlags::SYMLINK_NOFOLLOW,
        StatxFlags::TYPE,
    ) {
        Ok(st) => (st.stx_mask & STATX_TYPE) != 0 && (st.stx_mode & S_IFMT) == S_IFREG,
        Err(err) if err == rustix::io::Errno::NOSYS => true,
        Err(_) => false,
    }
}

/// Synchronously reads a regular non-symlink file into memory, rejecting empty files or files
/// larger than `max_bytes`.
pub fn read_bounded_file(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    if max_bytes == 0 || !is_regular_file(path, max_bytes as u64) {
        return None;
    }

    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;

    read_bounded_from_file(&mut file, max_bytes)
}

fn read_bounded_from_file(file: &mut File, max_bytes: usize) -> Option<Vec<u8>> {
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let len = usize::try_from(meta.len()).ok()?;
    if len == 0 || len > max_bytes {
        return None;
    }

    let mut out = Vec::with_capacity(len.min(64 * 1024));
    let mut buf = [0u8; CHUNK_SIZE];
    let mut total = 0usize;
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n)?;
        if total > max_bytes {
            return None;
        }
        out.extend_from_slice(&buf[..n]);
    }
    if total == 0 { None } else { Some(out) }
}

/// Asynchronously reads a regular non-symlink file with a bounded size and timeout.
pub async fn read_bounded_file_async(
    path: &Path,
    max_bytes: usize,
    timeout: Duration,
) -> Option<Vec<u8>> {
    if max_bytes == 0 || !is_regular_file(path, max_bytes as u64) {
        return None;
    }
    let owned = path.to_path_buf();
    let task = tokio::task::spawn_blocking(move || read_bounded_file(&owned, max_bytes));
    match tokio::time::timeout(timeout, task).await {
        Ok(Ok(res)) => res,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    #[test]
    fn rejects_symlinks_dirs_devices_fifos_empty_oversize_and_nul() {
        let dir = TempDir::new().unwrap();
        let valid = dir.path().join("ok.bin");
        fs::write(&valid, b"abc").unwrap();
        assert!(is_regular_file(&valid, 1024));
        assert_eq!(read_bounded_file(&valid, 1024), Some(b"abc".to_vec()));

        // Empty file rejected by read_bounded_file (is_regular_file checks <= max_bytes, read rejects 0)
        let empty = dir.path().join("empty.bin");
        fs::write(&empty, b"").unwrap();
        assert!(is_regular_file(&empty, 1024));
        assert_eq!(read_bounded_file(&empty, 1024), None);

        // Oversize rejected
        let big = dir.path().join("big.bin");
        fs::write(&big, vec![1u8; 64]).unwrap();
        assert!(!is_regular_file(&big, 32));
        assert_eq!(read_bounded_file(&big, 32), None);

        // Symlink rejected
        let link = dir.path().join("link.bin");
        symlink(&valid, &link).unwrap();
        assert!(!is_regular_file(&link, 1024));
        assert_eq!(read_bounded_file(&link, 1024), None);

        // Directory rejected
        assert!(!is_regular_file(dir.path(), 1024));
        assert_eq!(read_bounded_file(dir.path(), 1024), None);

        // Device nodes rejected
        assert!(!is_regular_file(Path::new("/dev/null"), 1024));
        assert!(!is_regular_file(Path::new("/dev/zero"), 1024));
        assert_eq!(read_bounded_file(Path::new("/dev/zero"), 1024), None);

        // FIFO rejected without blocking
        let fifo = dir.path().join("pipe.fifo");
        let c_fifo = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        let rc = unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) };
        assert_eq!(rc, 0);
        assert!(!is_regular_file(&fifo, 1024));
        assert_eq!(read_bounded_file(&fifo, 1024), None);

        // NUL byte / whitespace rejected
        assert!(!is_regular_file(Path::new("bad\0path"), 1024));
        assert!(!is_regular_file(Path::new("   "), 1024));
        assert!(!is_regular_file(Path::new(""), 1024));
    }

    #[tokio::test]
    async fn async_read_returns_valid_bytes_and_rejects_invalid() {
        let dir = TempDir::new().unwrap();
        let valid = dir.path().join("cover.jpg");
        fs::write(&valid, [1u8, 2, 3, 4]).unwrap();
        let data = read_bounded_file_async(&valid, 1024, Duration::from_secs(2)).await;
        assert_eq!(data, Some(vec![1, 2, 3, 4]));
        assert_eq!(
            read_bounded_file_async(Path::new("/dev/zero"), 1024, Duration::from_millis(200)).await,
            None
        );
    }
}

//! The logs (`storage.md` S9, SET-022, OVL-048). The functions take only `&'static str`, whole numbers and
//! `ErrorCode`, so no name, path, text or key can reach a log.

use crate::fsx;
use holm_base::ErrorCode;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A log file is renamed to `.1` before a line would take it over this size.
pub const MAX_LOG: u64 = 512 * 1024;

/// Local civil time: year, month, day, hour, minute, second.
pub type LocalNow = Box<dyn Fn() -> (i64, u32, u32, u32, u32, u32) + Send + Sync>;

/// One logger behind one lock.
pub struct Logger {
    folder: PathBuf,
    diag: bool,
    now: LocalNow,
    lock: Mutex<()>,
}

/// `diag.log` is on with `--diag` or any entry `diag.on` that is not a folder (also a link); it is not opened.
pub fn diag_wanted(folder: &Path, flag: bool) -> bool {
    flag || matches!(fsx::lstat(&folder.join("diag.on")), Ok(Some(m)) if fsx::is_link(&m) || !m.is_dir())
}

#[cfg(windows)]
const LINE_END: &str = "\r\n";
#[cfg(not(windows))]
const LINE_END: &str = "\n";

impl Logger {
    /// `diag` is looked at once, at start (S9, step 1); `now` is made by the backend.
    pub fn new(folder: PathBuf, diag: bool, now: LocalNow) -> Self {
        Self {
            folder,
            diag,
            now,
            lock: Mutex::new(()),
        }
    }

    pub fn diag_on(&self) -> bool {
        self.diag
    }

    /// `Log::Error(area, code, cause)` to `error.log`.
    pub fn error(&self, area: &'static str, code: Option<ErrorCode>, cause: &'static str) {
        let code = code.map_or("-", ErrorCode::as_str);
        self.line("error.log", &format!("{area} {code} {cause}"));
    }

    /// `Log::Diag(area, what, number)` to `diag.log`, only when it is on.
    pub fn diag(&self, area: &'static str, what: &'static str, number: i64) {
        if self.diag {
            self.line("diag.log", &format!("{area} - {what} {number}"));
        }
    }

    fn line(&self, name: &str, body: &str) {
        let (y, mo, d, h, mi, s) = (self.now)();
        let text = format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} {body}{LINE_END}");
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.append(name, text.as_bytes()); // any failure of logging is ignored
    }

    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.folder.join(name);
        if let Some(m) = fsx::lstat(&path)? {
            if fsx::is_link(&m) {
                return Ok(());
            }
            if m.len() + bytes.len() as u64 > MAX_LOG {
                std::fs::rename(&path, self.folder.join(format!("{name}.1")))?;
            }
        }
        let mut o = std::fs::OpenOptions::new();
        o.append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600).custom_flags(fsx::O_NOFOLLOW);
        }
        let mut f = o.open(&path)?;
        if fsx::is_link(&f.metadata()?) {
            return Ok(());
        }
        f.write_all(bytes) // one write call per line
    }
}

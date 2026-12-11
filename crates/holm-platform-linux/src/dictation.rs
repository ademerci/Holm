//! Handy dictation discovery & launching (`HOLM_HANDY_PATH`, `handy` on `$PATH`, or `Handy*.AppImage`).

use std::fs;
use std::future::ready;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use holm_core::diag::Diag;
use holm_platform::{
    BoxFuture, DictationPlatform, DictationTickerFactory, Subscription, UiDispatcher,
};

#[derive(Debug, Default)]
pub struct LinuxDictationPlatform;

impl LinuxDictationPlatform {
    pub fn new() -> Self {
        Self
    }

    pub fn installed_app_image_folders(home: &Path) -> [PathBuf; 2] {
        [home.join("Applications"), home.join(".local").join("bin")]
    }

    fn normalize_lexical(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other),
            }
        }
        out
    }

    fn try_pinned_path(path: &str) -> Option<String> {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return None;
        }
        let p = Path::new(trimmed);
        if !p.is_absolute() {
            return None;
        }
        let full = Self::normalize_lexical(p);
        if full.is_file() {
            Some(full.to_string_lossy().into_owned())
        } else {
            None
        }
    }

    fn is_link(path: &Path) -> bool {
        match fs::symlink_metadata(path) {
            Ok(meta) => meta.file_type().is_symlink(),
            Err(_) => true,
        }
    }

    fn is_handy_running() -> bool {
        let Ok(entries) = fs::read_dir("/proc") else {
            return false;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue };
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = fs::read_to_string(entry.path().join("comm"))
                && comm.trim() == "handy"
            {
                return true;
            }
        }
        false
    }
}

impl DictationPlatform for LinuxDictationPlatform {
    fn find_handy(&self) -> Option<String> {
        if let Some(pinned) = std::env::var("HOLM_HANDY_PATH")
            .ok()
            .filter(|v| !v.is_empty())
            && let Some(explicit) = Self::try_pinned_path(&pinned)
        {
            return Some(explicit);
        }

        let path_var = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin".to_string());
        for folder in path_var.split(':') {
            let dir = Path::new(folder);
            if !dir.is_absolute() {
                continue;
            }
            let candidate = Self::normalize_lexical(&dir.join("handy"));
            if let Ok(meta) = fs::metadata(&candidate)
                && meta.is_file()
                && (meta.permissions().mode() & 0o111) != 0
            {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }

        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)?;
        for folder in Self::installed_app_image_folders(&home) {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            let mut matches: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    if name.starts_with("Handy") && name.ends_with(".AppImage") {
                        Some(e.path())
                    } else {
                        None
                    }
                })
                .collect();
            matches.sort_by(|a, b| b.cmp(a));
            for candidate in matches {
                if !Self::is_link(&candidate) && candidate.is_file() {
                    return Some(
                        Self::normalize_lexical(&candidate)
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
        }
        None
    }

    fn reports_listening(&self) -> bool {
        false
    }

    fn subscribe_listening_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }

    fn start(
        &self,
        _dispatcher: Arc<dyn UiDispatcher>,
        _ticker_factory: Arc<dyn DictationTickerFactory>,
    ) {
    }

    fn stop(&self) {}

    fn overlay_off(&self) -> bool {
        false
    }

    fn launch(&self, program: &str) {
        if Self::is_handy_running() {
            return;
        }
        // Re-resolve at launch time: a stale path or an unpinned file planted in Downloads is never auto-executed.
        let Some(trusted) = self.find_handy() else {
            return;
        };
        let Some(supplied) = Self::try_pinned_path(program) else {
            return;
        };
        if supplied != trusted {
            return;
        }
        if let Err(err) = Command::new(&trusted)
            .arg("--start-hidden")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Diag::log(&format!("Handy didn't start: {err}"));
        }
    }

    fn install_async(&self, _cancel: Arc<AtomicBool>) -> BoxFuture<'_, bool> {
        Box::pin(ready(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_handy_scan_never_includes_downloads() {
        let home = PathBuf::from("/tmp/holm-test-home");
        let folders = LinuxDictationPlatform::installed_app_image_folders(&home);
        assert_eq!(
            folders,
            [home.join("Applications"), home.join(".local/bin")]
        );
        assert!(!folders.contains(&home.join("Downloads")));
    }
}

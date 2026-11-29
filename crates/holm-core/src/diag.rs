use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Zoned;

use crate::security::SecurityGuards;

static DIAG_ENABLED: AtomicBool = AtomicBool::new(false);
pub static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

/// Diagnostics logging and data-folder resolution (`HOLM_DATA` or `<config_dir>/Holm`).
pub struct Diag;

impl Diag {
    pub fn is_enabled() -> bool {
        DIAG_ENABLED.load(Ordering::Relaxed)
    }

    pub fn set_enabled(enabled: bool) {
        DIAG_ENABLED.store(enabled, Ordering::Relaxed);
    }

    pub fn test_env_lock() -> &'static Mutex<()> {
        &TEST_ENV_LOCK
    }

    /// Optional override from `HOLM_DATA` when set and non-empty.
    pub fn dev_folder() -> Option<PathBuf> {
        std::env::var_os("HOLM_DATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    /// Base per-user application data directory matching .NET `SpecialFolder.ApplicationData`.
    pub fn config_root() -> PathBuf {
        #[cfg(windows)]
        {
            if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
                return PathBuf::from(appdata);
            }
            if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
                return PathBuf::from(profile).join("AppData").join("Roaming");
            }
            std::env::temp_dir()
        }
        #[cfg(not(windows))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(xdg);
            }
            if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(home).join(".config");
            }
            std::env::temp_dir()
        }
    }

    /// Holm's data folder: `HOLM_DATA` if set, otherwise `<config_root>/Holm`.
    pub fn folder() -> PathBuf {
        Self::dev_folder().unwrap_or_else(|| Self::config_root().join("Holm"))
    }

    pub fn log(message: &str) {
        if Self::is_enabled() {
            Self::write_in(&Self::folder(), "diag.log", message);
        }
    }

    pub fn error(message: &str) {
        Self::write_in(&Self::folder(), "error.log", message);
    }

    pub fn log_in(folder: &Path, message: &str) {
        if Self::is_enabled() {
            Self::write_in(folder, "diag.log", message);
        }
    }

    pub fn error_in(folder: &Path, message: &str) {
        Self::write_in(folder, "error.log", message);
    }

    /// Appends a timestamped line to `<folder>/<file>` with private directory/file permissions.
    /// Swallows I/O errors just like the C# implementation.
    pub fn write_in(folder: &Path, file: &str, message: &str) {
        let _ = Self::try_write_in(folder, file, message);
    }

    fn try_write_in(folder: &Path, file: &str, message: &str) -> std::io::Result<()> {
        SecurityGuards::ensure_private_directory(folder)?;
        let log_path = folder.join(file);
        let now = Zoned::now();
        let stamp = now.strftime("%Y-%m-%d %H:%M:%S");
        let line = format!("{stamp} {message}\n");
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        f.write_all(line.as_bytes())?;
        SecurityGuards::set_private_permissions(&log_path);
        Ok(())
    }
}

/// WinNotch was renamed to Holm in 1.5.1: its `settings.json` carries over on first start.
pub struct FormerName;

impl FormerName {
    pub const NAME: &'static str = "WinNotch";

    /// Copies `<config_root>/WinNotch/settings.json` to `<Diag::folder()>/settings.json`
    /// only if the destination does not exist and the source does.
    pub fn migrate() {
        let before = Diag::config_root().join(Self::NAME);
        let now = Diag::folder();
        if let Err(err) = Self::migrate_dirs(&before, &now) {
            Diag::error(&err.to_string());
        }
    }

    /// Copies `<old_dir>/settings.json` to `<dest_dir>/settings.json` if destination is missing
    /// and source exists, ensuring `0700` on `dest_dir` and `0600` on the copied file.
    /// Returns `Ok(true)` if a file was migrated, `Ok(false)` otherwise.
    pub fn migrate_dirs(old_dir: &Path, dest_dir: &Path) -> std::io::Result<bool> {
        let before = old_dir.join("settings.json");
        let now = dest_dir.join("settings.json");
        if !now.exists() && before.exists() {
            SecurityGuards::ensure_private_directory(dest_dir)?;
            fs::copy(&before, &now)?;
            SecurityGuards::set_private_permissions(&now);
            return Ok(true);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-diag-test-{}-{}-{}",
            name,
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn holm_data_overrides_folder_and_default_uses_holm_subdir() {
        let _guard = TEST_ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let prev = std::env::var_os("HOLM_DATA");
        // SAFETY: serialized via ENV_LOCK across tests in this module.
        unsafe {
            std::env::set_var("HOLM_DATA", "/tmp/custom-holm-data");
        }
        assert_eq!(Diag::folder(), PathBuf::from("/tmp/custom-holm-data"));

        unsafe {
            std::env::remove_var("HOLM_DATA");
        }
        assert_eq!(Diag::folder(), Diag::config_root().join("Holm"));

        if let Some(val) = prev {
            unsafe {
                std::env::set_var("HOLM_DATA", val);
            }
        }
    }

    #[test]
    fn diag_write_creates_log_and_error_with_timestamp() {
        let dir = temp_dir("logs");
        Diag::set_enabled(true);
        Diag::log_in(&dir, "hello diag");
        Diag::error_in(&dir, "boom error");

        let diag_text = fs::read_to_string(dir.join("diag.log")).unwrap();
        let err_text = fs::read_to_string(dir.join("error.log")).unwrap();
        assert!(diag_text.contains("hello diag"));
        assert!(err_text.contains("boom error"));
        // Verify YYYY-MM-DD HH:MM:SS prefix
        assert_eq!(diag_text.chars().nth(4), Some('-'));
        assert_eq!(diag_text.chars().nth(10), Some(' '));
        assert_eq!(diag_text.chars().nth(13), Some(':'));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            let file_mode = fs::metadata(dir.join("error.log"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn former_name_migrates_only_when_dest_missing() {
        let root = temp_dir("migrate");
        let old_dir = root.join("WinNotch");
        let new_dir = root.join("Holm");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("settings.json"), r#"{"Bounce":false}"#).unwrap();

        assert!(FormerName::migrate_dirs(&old_dir, &new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join("settings.json")).unwrap(),
            r#"{"Bounce":false}"#
        );
        // Source is preserved (copied, not moved)
        assert!(old_dir.join("settings.json").exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&new_dir).unwrap().permissions().mode() & 0o777;
            let file_mode = fs::metadata(new_dir.join("settings.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }

        // Subsequent migration does NOT overwrite existing destination
        fs::write(new_dir.join("settings.json"), r#"{"Bounce":true}"#).unwrap();
        assert!(!FormerName::migrate_dirs(&old_dir, &new_dir).unwrap());
        assert_eq!(
            fs::read_to_string(new_dir.join("settings.json")).unwrap(),
            r#"{"Bounce":true}"#
        );

        let _ = fs::remove_dir_all(&root);
    }
}

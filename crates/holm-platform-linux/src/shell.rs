//! XDG folders (`user-dirs.dirs`), `xdg-open`, `gtk-launch`, `FileManager1.ShowItems`,
//! and storage-analyzer launching.

use std::fs;
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use holm_core::diag::Diag;
use holm_core::security::SecurityGuards;
use holm_platform::ShellPlatform;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{CreateFlags, ReadFlags, Reader, WatchFlags, add_watch, init};

use crate::bus::Bus;

#[derive(Debug, Default)]
pub struct LinuxShellPlatform;

impl LinuxShellPlatform {
    pub fn new() -> Self {
        Self
    }

    fn home_dir() -> PathBuf {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn config_dir(home: &Path) -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
    }

    pub fn download_dir(lines: &[&str], home: &str) -> Option<String> {
        Self::user_dir(lines, home, "XDG_DOWNLOAD_DIR")
    }

    pub fn user_dir(lines: &[&str], home: &str, name: &str) -> Option<String> {
        let prefix = format!("{name}=");
        for raw in lines {
            let line = raw.trim();
            if let Some(rest) = line.strip_prefix(&prefix) {
                let mut val = rest.trim().trim_matches('"').to_string();
                if let Some(suffix) = val.strip_prefix("$HOME") {
                    val = format!("{home}{suffix}");
                }
                if val.starts_with('/') {
                    let trimmed = val.trim_end_matches('/');
                    return Some(if trimmed.is_empty() {
                        "/".to_string()
                    } else {
                        trimmed.to_string()
                    });
                }
                return None;
            }
        }
        None
    }

    fn xdg_open(target: &Path) {
        let _ = Command::new("xdg-open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

impl ShellPlatform for LinuxShellPlatform {
    fn downloads_folder(&self) -> PathBuf {
        let home = Self::home_dir();
        let config = Self::config_dir(&home);
        let file = config.join("user-dirs.dirs");
        if let Ok(content) = fs::read_to_string(file) {
            let lines: Vec<&str> = content.lines().collect();
            if let Some(dir) = Self::download_dir(&lines, &home.to_string_lossy()) {
                return PathBuf::from(dir);
            }
        }
        home.join("Downloads")
    }

    /// Opens only what [`SecurityGuards::try_normalize_open_target`] accepts; anything else is
    /// refused and noted in the diagnostics log without the path (the C# app throws there).
    fn open(&self, path: &Path) {
        let Some(safe_target) =
            SecurityGuards::try_normalize_open_target(Some(&path.to_string_lossy()))
        else {
            Diag::log("Refused to open unsafe target.");
            return;
        };
        Self::xdg_open(Path::new(&safe_target));
    }

    fn open_app(&self, app_id: &str) -> bool {
        if !SecurityGuards::is_safe_linux_app_id(Some(app_id)) {
            return false;
        }
        let Ok(mut child) = Command::new("gtk-launch")
            .arg("--")
            .arg(app_id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => return false,
            }
        }
    }

    fn reveal(&self, path: &Path) {
        let Some(safe_path) =
            SecurityGuards::try_normalize_reveal_path(Some(&path.to_string_lossy()))
        else {
            Diag::log("Refused to reveal unsafe path.");
            return;
        };
        let abs = PathBuf::from(safe_path);
        let Ok(uri) = url::Url::from_file_path(&abs).map(|u| u.to_string()) else {
            return;
        };
        let fallback_dir = abs.parent().unwrap_or(&abs).to_path_buf();

        crate::spawn_task(async move {
            let uris = vec![uri];
            let ok = Bus::session()
                .call_unit(
                    "org.freedesktop.FileManager1",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1",
                    "ShowItems",
                    &(uris, ""),
                )
                .await;
            if !ok
                && let Some(safe_fallback) = SecurityGuards::try_normalize_open_target(Some(
                    &fallback_dir.to_string_lossy(),
                ))
            {
                Self::xdg_open(Path::new(&safe_fallback));
            }
        });
    }

    fn system_drive(&self) -> String {
        "/".to_string()
    }

    fn open_storage(&self) {
        for tool in ["baobab", "filelight", "qdirstat"] {
            if Command::new(tool)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
            {
                return;
            }
        }
        Self::xdg_open(&Self::home_dir());
    }

    fn screenshots_folder(&self) -> Option<PathBuf> {
        let home = Self::home_dir();
        let config = Self::config_dir(&home);
        let mut pictures = home.join("Pictures");
        let file = config.join("user-dirs.dirs");
        if let Ok(content) = fs::read_to_string(file) {
            let lines: Vec<&str> = content.lines().collect();
            if let Some(dir) = Self::user_dir(&lines, &home.to_string_lossy(), "XDG_PICTURES_DIR")
            {
                pictures = PathBuf::from(dir);
            }
        }
        let screenshots = pictures.join("Screenshots");
        if screenshots.is_dir() {
            Some(screenshots)
        } else if pictures.is_dir() {
            Some(pictures)
        } else {
            None
        }
    }

    fn is_screenshot(&self, _path: &Path) -> bool {
        true
    }

    fn folder_wait(&self, folder: &Path) -> Option<Box<dyn FnMut(Duration) -> bool + Send>> {
        let ino = init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok()?;
        add_watch(
            &ino,
            folder,
            WatchFlags::CREATE
                | WatchFlags::DELETE
                | WatchFlags::MOVED_FROM
                | WatchFlags::MOVED_TO
                | WatchFlags::DELETE_SELF
                | WatchFlags::MOVE_SELF
                | WatchFlags::ONLYDIR,
        )
        .ok()?;
        let mut gone = false;
        Some(Box::new(move |timeout| {
            // The folder itself was deleted or moved: its watch is dead, so read on the timer, as
            // without notifications (a new folder of that name is found again).
            if gone {
                std::thread::sleep(timeout);
                return true;
            }
            let Ok(limit) = Timespec::try_from(timeout) else {
                std::thread::sleep(timeout);
                return true;
            };
            let mut pfd = [PollFd::new(&ino, PollFlags::IN)];
            match poll(&mut pfd, Some(&limit)) {
                Ok(0) => false,
                Ok(_) => {
                    // Which entry changed does not matter: empty the queue, the caller reads the folder.
                    let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
                    let mut reader = Reader::new(&ino, &mut buf);
                    while let Ok(event) = reader.next() {
                        gone |= event.events().intersects(
                            ReadFlags::IGNORED
                                | ReadFlags::DELETE_SELF
                                | ReadFlags::MOVE_SELF
                                | ReadFlags::UNMOUNT,
                        );
                    }
                    true
                }
                // Interrupted or broken: read the folder on the timer, as without notifications.
                Err(_) => {
                    std::thread::sleep(timeout);
                    true
                }
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn open_app_open_and_reveal_refuse_malicious_inputs_before_launching() {
        let shell = LinuxShellPlatform::new();
        assert!(!shell.open_app("--gtk-module=/tmp/evil.so"));
        assert!(!shell.open_app("../evil"));
        assert!(!shell.open_app("foo=bar"));
        // `open` and `reveal` return nothing: what they ask must refuse these.
        for target in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "smb://attacker/share/payload",
            "ms-msdt:/id PCWDiagnostic",
            "search-ms:query=evil",
            "--help",
        ] {
            assert_eq!(SecurityGuards::try_normalize_open_target(Some(target)), None, "{target}");
            shell.open(Path::new(target));
        }
        assert_eq!(SecurityGuards::try_normalize_reveal_path(Some("\"injected\"")), None);
        shell.reveal(Path::new("\"injected\""));
    }

    #[test]
    fn downloads_folder_comes_from_user_dirs() {
        assert_eq!(
            LinuxShellPlatform::download_dir(
                &[
                    "# comment",
                    "XDG_DESKTOP_DIR=\"$HOME/Desktop\"",
                    "XDG_DOWNLOAD_DIR=\"$HOME/Downloads\""
                ],
                "/home/me"
            ),
            Some("/home/me/Downloads".to_string())
        );
        assert_eq!(
            LinuxShellPlatform::download_dir(
                &["XDG_DOWNLOAD_DIR=\"/data/Herunterladen/\""],
                "/home/me"
            ),
            Some("/data/Herunterladen".to_string())
        );
        assert_eq!(
            LinuxShellPlatform::download_dir(&["XDG_DOWNLOAD_DIR=\"relative\""], "/home/me"),
            None
        );
        assert_eq!(LinuxShellPlatform::download_dir(&[], "/home/me"), None);
    }

    #[test]
    fn screenshots_folder_checks_pictures_and_screenshots_subdir() {
        let _lock = holm_core::diag::Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        let cfg = dir.path().join("cfg");
        let pics = home.join("Pics");
        fs::create_dir_all(&pics).unwrap();
        fs::create_dir_all(&cfg).unwrap();
        fs::write(
            cfg.join("user-dirs.dirs"),
            "XDG_PICTURES_DIR=\"$HOME/Pics\"\n",
        )
        .unwrap();

        let prev_home = std::env::var_os("HOME");
        let prev_cfg = std::env::var_os("XDG_CONFIG_HOME");
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("XDG_CONFIG_HOME", &cfg);
        }

        let shell = LinuxShellPlatform::new();
        assert_eq!(shell.screenshots_folder(), Some(pics.clone()));
        let shots = pics.join("Screenshots");
        fs::create_dir_all(&shots).unwrap();
        assert_eq!(shell.screenshots_folder(), Some(shots));

        unsafe {
            match prev_home {
                Some(v) => std::env::set_var("HOME", v),
                None => std::env::remove_var("HOME"),
            }
            match prev_cfg {
                Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
    }
}

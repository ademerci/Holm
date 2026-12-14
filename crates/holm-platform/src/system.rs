use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::Subscription;

/// Whether Holm starts when the user signs in (Windows: Run key; Linux: XDG autostart).
pub trait AutostartPlatform: Send + Sync {
    fn can_change(&self) -> bool;
    fn is_enabled(&self) -> bool;
    fn set(&self, enabled: bool);
}

/// Fallback when no autostart backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAutostartPlatform;

impl AutostartPlatform for NoAutostartPlatform {
    fn can_change(&self) -> bool {
        false
    }
    fn is_enabled(&self) -> bool {
        false
    }
    fn set(&self, _enabled: bool) {}
}

/// How to start this very app again.
pub struct AppCommand;

impl AppCommand {
    /// Returns `[current_exe_path]` (or `[""]` if unavailable, matching C# `AppCommand.Current()`).
    pub fn current() -> Vec<String> {
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.into_os_string().into_string().ok())
            .unwrap_or_default();
        vec![exe]
    }
}

/// Files and the system's file manager: Downloads folder, opening files/apps, revealing in folder.
pub trait ShellPlatform: Send + Sync {
    fn downloads_folder(&self) -> PathBuf;
    fn open(&self, path: &Path);
    fn open_app(&self, app_id: &str) -> bool;
    fn reveal(&self, path: &Path);
    fn system_drive(&self) -> String;
    fn open_storage(&self);
    fn screenshots_folder(&self) -> Option<PathBuf>;
    fn is_screenshot(&self, path: &Path) -> bool;
    /// Change notifications for `folder`: the returned wait blocks until an entry was created,
    /// deleted or renamed, at most the given time, and says whether that happened. `None` where
    /// the system gives none; the caller then reads the folder on a timer.
    fn folder_wait(&self, _folder: &Path) -> Option<Box<dyn FnMut(Duration) -> bool + Send>> {
        None
    }
}

/// Fallback when no shell backend is present (`~/Downloads`, `"/"` system drive).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoShellPlatform;

impl ShellPlatform for NoShellPlatform {
    fn downloads_folder(&self) -> PathBuf {
        user_home_dir().join("Downloads")
    }
    fn open(&self, _path: &Path) {}
    fn open_app(&self, _app_id: &str) -> bool {
        false
    }
    fn reveal(&self, _path: &Path) {}
    fn system_drive(&self) -> String {
        "/".to_string()
    }
    fn open_storage(&self) {}
    fn screenshots_folder(&self) -> Option<PathBuf> {
        None
    }
    fn is_screenshot(&self, _path: &Path) -> bool {
        false
    }
}

pub(crate) fn user_home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(profile);
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home);
        }
        PathBuf::from(".")
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home);
        }
        PathBuf::from(".")
    }
}

/// Active network connection metadata (Wi-Fi SSID, signal bars 0..=5, or Ethernet link speed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkLinkInfo {
    pub is_wifi: bool,
    pub ssid: Option<String>,
    pub signal_bars: Option<i32>,
    pub link_bits_per_second: u64,
    pub adapter_id: Option<String>,
}

/// System internet reachability and current link status (event-driven, never polls).
pub trait ConnectivityPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn online(&self) -> Option<bool>;
    fn start(&self);
    fn stop(&self);
    fn current_link(&self) -> Option<NetworkLinkInfo>;
}

/// Fallback when no connectivity backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoConnectivityPlatform;

impl ConnectivityPlatform for NoConnectivityPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn online(&self) -> Option<bool> {
        None
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn current_link(&self) -> Option<NetworkLinkInfo> {
        None
    }
}

/// A USB stick or SD card as shown by the notch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovableDrive {
    pub id: String,
    pub name: String,
    pub root: String,
    pub total: i64,
    pub free: i64,
}

/// Removable drives arrival/removal and safe ejection.
pub trait RemovableDrivesPlatform: Send + Sync {
    fn subscribe_arrived(&self, cb: Arc<dyn Fn(&RemovableDrive) + Send + Sync>) -> Subscription;
    fn subscribe_removed(&self, cb: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn present(&self) -> Vec<RemovableDrive>;
    /// Ejects `id`; returns `None` when safe to remove, else `Some(reason)`.
    fn eject(&self, id: &str) -> Option<String>;
}

/// Fallback when no removable drives backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoRemovableDrivesPlatform;

impl RemovableDrivesPlatform for NoRemovableDrivesPlatform {
    fn subscribe_arrived(&self, _cb: Arc<dyn Fn(&RemovableDrive) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn subscribe_removed(&self, _cb: Arc<dyn Fn(&str) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn present(&self) -> Vec<RemovableDrive> {
        Vec::new()
    }
    fn eject(&self, _id: &str) -> Option<String> {
        Some("Not supported here".to_string())
    }
}

/// Non-blocking alarm and incoming-file chime playback.
pub trait SoundPlatform: Send + Sync {
    fn play_alarm(&self);
    fn play_wav(&self, wav: &[u8]);
}

/// Fallback when no sound playback backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSoundPlatform;

impl SoundPlatform for NoSoundPlatform {
    fn play_alarm(&self) {}
    fn play_wav(&self, _wav: &[u8]) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_command_current_returns_non_empty_exe_path() {
        let cmd = AppCommand::current();
        assert_eq!(cmd.len(), 1);
        assert!(!cmd[0].is_empty());
        assert!(Path::new(&cmd[0]).is_file());
    }

    #[test]
    fn no_shell_and_no_drives_fallbacks() {
        let shell = NoShellPlatform;
        assert_eq!(shell.system_drive(), "/");
        assert!(shell.downloads_folder().ends_with("Downloads"));
        assert!(!shell.open_app("org.example.App"));
        assert!(shell.screenshots_folder().is_none());
        assert!(!shell.is_screenshot(Path::new("/tmp/a.png")));

        let drives = NoRemovableDrivesPlatform;
        assert!(drives.present().is_empty());
        assert_eq!(drives.eject("E"), Some("Not supported here".to_string()));
    }
}

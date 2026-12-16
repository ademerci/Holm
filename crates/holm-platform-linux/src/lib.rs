//! Pure-Rust + `libloading` Linux platform backend implementing `holm_platform::PlatformServices`.
#![cfg(target_os = "linux")]

use std::future::Future;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use holm_core::diag::Diag;
use holm_platform::{
    NoLocationPlatform, NoMediaKeysPlatform, PlatformServices, UnixIdentityPlatform,
};
use tokio::runtime::{Handle, Runtime};

pub mod app_volume;
pub mod audio;
pub mod autostart;
pub mod bluetooth;
pub mod bus;
pub mod call_audio;
pub mod call_camera;
pub mod caps_lock;
pub mod click_away;
pub mod clipboard;
pub mod connectivity;
pub mod dictation;
pub mod drives;
pub mod file_checks;
pub mod file_chooser;
pub mod foreground;
pub mod hot_key;
pub mod media;
pub mod notifications;
pub mod power;
pub mod pulse;
pub mod screen;
pub mod screen_grabber;
pub mod sensors;
pub mod shell;
pub mod sound;
pub mod window;
pub mod x11;

pub use app_volume::LinuxAppVolumePlatform;
pub use audio::LinuxAudioPlatform;
pub use autostart::LinuxAutostartPlatform;
pub use bluetooth::LinuxBluetoothPlatform;
pub use call_camera::LinuxCallMediaPlatform;
pub use caps_lock::LinuxCapsLockPlatform;
pub use click_away::LinuxClickAwayPlatform;
pub use clipboard::LinuxClipboardPlatform;
pub use connectivity::LinuxConnectivityPlatform;
pub use dictation::LinuxDictationPlatform;
pub use drives::LinuxRemovableDrivesPlatform;
pub use foreground::LinuxForegroundPlatform;
pub use hot_key::LinuxHotKeyPlatform;
pub use media::LinuxMediaPlatform;
pub use notifications::LinuxNotificationsPlatform;
pub use power::LinuxPowerPlatform;
pub use screen::LinuxScreenPlatform;
pub use screen_grabber::LinuxScreenGrabber;
pub use sensors::LinuxSensorPlatform;
pub use shell::LinuxShellPlatform;
pub use sound::LinuxSoundPlatform;
pub use window::{LinuxNotchWindowPlatform, WaylandSurfaceEntry};

fn shared_runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("holm-linux-async")
            .enable_all()
            .build()
            .ok()
    })
    .as_ref()
}

pub(crate) fn spawn_task<F>(fut: F) -> Option<tokio::task::JoinHandle<F::Output>>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    if let Ok(handle) = Handle::try_current() {
        Some(handle.spawn(fut))
    } else {
        shared_runtime().map(|rt| rt.spawn(fut))
    }
}

pub(crate) fn block_on<F>(fut: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    if let Ok(handle) = Handle::try_current() {
        match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => {
                tokio::task::block_in_place(|| handle.block_on(fut))
            }
            _ => std::thread::scope(|s| {
                s.spawn(move || {
                    shared_runtime()
                        .expect("shared tokio runtime")
                        .block_on(fut)
                })
                .join()
                .expect("block_on helper thread panicked")
            }),
        }
    } else {
        shared_runtime()
            .expect("shared tokio runtime")
            .block_on(fut)
    }
}

/// Concrete container of all Linux backend implementations plus cross-platform fallbacks
/// (`NoMediaKeysPlatform`, `NoLocationPlatform`, and `UnixIdentityPlatform`).
pub struct LinuxPlatformServices {
    pub notch_window: Arc<LinuxNotchWindowPlatform>,
    pub media: Arc<LinuxMediaPlatform>,
    pub audio: Arc<LinuxAudioPlatform>,
    pub power: Arc<LinuxPowerPlatform>,
    pub bluetooth: Arc<LinuxBluetoothPlatform>,
    pub autostart: Arc<LinuxAutostartPlatform>,
    pub clipboard: Arc<LinuxClipboardPlatform>,
    pub screen: Arc<LinuxScreenPlatform>,
    pub app_volumes: Arc<LinuxAppVolumePlatform>,
    pub shell: Arc<LinuxShellPlatform>,
    pub connectivity: Arc<LinuxConnectivityPlatform>,
    pub caps_lock: Arc<LinuxCapsLockPlatform>,
    pub hot_key: Arc<LinuxHotKeyPlatform>,
    pub drives: Arc<LinuxRemovableDrivesPlatform>,
    pub click_away: Arc<LinuxClickAwayPlatform>,
    pub foreground: Arc<LinuxForegroundPlatform>,
    pub sensors: Arc<LinuxSensorPlatform>,
    pub notifications: Arc<LinuxNotificationsPlatform>,
    pub identity: Arc<UnixIdentityPlatform>,
    pub dictation: Arc<LinuxDictationPlatform>,
    pub media_keys: Arc<NoMediaKeysPlatform>,
    pub location: Arc<NoLocationPlatform>,
    pub sound: Arc<LinuxSoundPlatform>,
    pub call_media: Arc<LinuxCallMediaPlatform>,
}

impl Default for LinuxPlatformServices {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxPlatformServices {
    /// Builds `LinuxPlatformServices` with `UnixIdentityPlatform::new(Diag::folder())` (honoring `HOLM_DATA`).
    pub fn new() -> Self {
        Self::build()
    }

    /// Builds `LinuxPlatformServices` with `UnixIdentityPlatform::new(Diag::folder())` (honoring `HOLM_DATA`).
    pub fn build() -> Self {
        Self::build_in(&Diag::folder())
    }

    pub fn build_in(diag_folder: &Path) -> Self {
        Self {
            notch_window: Arc::new(LinuxNotchWindowPlatform::new()),
            media: Arc::new(LinuxMediaPlatform::new()),
            audio: Arc::new(LinuxAudioPlatform::new()),
            power: Arc::new(LinuxPowerPlatform::new()),
            bluetooth: Arc::new(LinuxBluetoothPlatform::new()),
            autostart: Arc::new(LinuxAutostartPlatform::new()),
            clipboard: Arc::new(LinuxClipboardPlatform::new()),
            screen: Arc::new(LinuxScreenPlatform::new()),
            app_volumes: Arc::new(LinuxAppVolumePlatform::new()),
            shell: Arc::new(LinuxShellPlatform::new()),
            connectivity: Arc::new(LinuxConnectivityPlatform::new()),
            caps_lock: Arc::new(LinuxCapsLockPlatform::new()),
            hot_key: Arc::new(LinuxHotKeyPlatform::new()),
            drives: Arc::new(LinuxRemovableDrivesPlatform::new()),
            click_away: Arc::new(LinuxClickAwayPlatform::new()),
            foreground: Arc::new(LinuxForegroundPlatform::new()),
            sensors: Arc::new(LinuxSensorPlatform::new()),
            notifications: Arc::new(LinuxNotificationsPlatform::new()),
            identity: Arc::new(UnixIdentityPlatform::new(diag_folder)),
            dictation: Arc::new(LinuxDictationPlatform::new()),
            media_keys: Arc::new(NoMediaKeysPlatform),
            location: Arc::new(NoLocationPlatform),
            sound: Arc::new(LinuxSoundPlatform::new()),
            call_media: Arc::new(LinuxCallMediaPlatform::new()),
        }
    }

    pub fn platform_services() -> PlatformServices {
        Self::build().into_platform_services()
    }

    pub fn platform_services_in(diag_folder: &Path) -> PlatformServices {
        Self::build_in(diag_folder).into_platform_services()
    }

    pub fn into_platform_services(&self) -> PlatformServices {
        PlatformServices {
            notch_window: self.notch_window.clone(),
            media: self.media.clone(),
            audio: self.audio.clone(),
            power: self.power.clone(),
            bluetooth: self.bluetooth.clone(),
            autostart: self.autostart.clone(),
            clipboard: self.clipboard.clone(),
            screen: self.screen.clone(),
            app_volumes: self.app_volumes.clone(),
            shell: self.shell.clone(),
            connectivity: self.connectivity.clone(),
            caps_lock: self.caps_lock.clone(),
            hot_key: self.hot_key.clone(),
            drives: self.drives.clone(),
            click_away: self.click_away.clone(),
            foreground: self.foreground.clone(),
            sensors: self.sensors.clone(),
            notifications: self.notifications.clone(),
            identity: self.identity.clone(),
            dictation: self.dictation.clone(),
            media_keys: self.media_keys.clone(),
            location: self.location.clone(),
            sound: self.sound.clone(),
            call_media: self.call_media.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::{HitRect, NativeWindow, NotificationAccess};
    use std::ffi::c_void;
    use std::ptr::NonNull;
    use std::sync::atomic::AtomicBool;
    use tempfile::TempDir;

    #[test]
    fn headless_linux_platform_services_wiring_and_graceful_degradation() {
        let _lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());

        let prev_disp = std::env::var_os("DISPLAY");
        let prev_wl = std::env::var_os("WAYLAND_DISPLAY");
        let prev_sess = std::env::var_os("XDG_SESSION_TYPE");
        let prev_dbus_sess = std::env::var_os("DBUS_SESSION_BUS_ADDRESS");
        let prev_dbus_sys = std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS");
        let prev_pulse = std::env::var_os("PULSE_SERVER");
        let prev_data = std::env::var_os("HOLM_DATA");

        let data_dir = TempDir::new().unwrap();
        unsafe {
            std::env::remove_var("DISPLAY");
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("XDG_SESSION_TYPE");
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "");
            std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", "");
            std::env::set_var("PULSE_SERVER", "");
            std::env::set_var("HOLM_DATA", data_dir.path());
        }

        let linux = LinuxPlatformServices::new();
        assert_eq!(
            linux.identity.key_file(),
            data_dir.path().join("secret.key")
        );
        let services = LinuxPlatformServices::platform_services_in(data_dir.path());
        assert!(!services.media_keys.is_supported());
        let services = linux.into_platform_services();

        assert!(!services.media_keys.is_supported());
        assert!(!services.location.is_supported());
        assert!(services.call_media.is_supported());
        assert!(services.autostart.can_change());
        assert!(services.app_volumes.supported());
        assert_eq!(services.shell.system_drive(), "/");
        assert!(services.bluetooth.settings_link().is_none());
        assert!(!services.screen.hide_from_capture(NativeWindow::Headless, true));

        // Synthetic Wayland & Headless window calls do not panic or deref dummy pointers
        let mut a = 1u8;
        let mut b = 2u8;
        let wl = NativeWindow::wayland_from_ptrs(
            NonNull::from(&mut a).cast::<c_void>(),
            NonNull::from(&mut b).cast::<c_void>(),
            None,
        );
        services.notch_window.make_overlay(NativeWindow::Headless);
        services.notch_window.make_overlay(wl);
        services
            .notch_window
            .set_hit_regions(wl, &[HitRect::new(0, 0, 50, 20)]);
        services.notch_window.set_keyboard(wl, true);
        services.notch_window.set_keyboard(wl, false);

        // Start/stop across all services without panic or hang
        services.audio.start();
        services.audio.stop();
        services.app_volumes.start();
        assert!(services.app_volumes.read().is_empty());
        services.app_volumes.stop();
        services.power.start();
        services.power.stop();
        services.clipboard.start();
        services.clipboard.stop();
        services.caps_lock.start();
        services.caps_lock.stop();
        assert!(!services.hot_key.start());
        services.hot_key.stop();
        services.click_away.watch(true);
        services.click_away.watch(false);
        services.connectivity.start();
        services.connectivity.stop();
        services.sensors.start();
        services.sensors.stop();
        services.drives.start();
        services.drives.stop();
        assert_eq!(
            services.foreground.read(0, 0, 1920, 1080),
            holm_platform::ForegroundWindow::default()
        );
        assert!(services.bluetooth.scan_batteries().is_empty());
        assert!(services.bluetooth.paired().is_empty());
        assert!(!services.bluetooth.set_connected("/org/bluez/dev", true));

        block_on(async {
            services.media.start_async().await;
            assert!(services.media.read_async().await.is_none());
            assert!(services.media.read_cover_async().await.is_none());
            services.notifications.start_async(false).await;
            assert_eq!(
                services.notifications.access(),
                NotificationAccess::Unavailable
            );
            assert!(services.notifications.access_hint().is_some());
            assert!(!services.notifications.retains_toasts_across_restarts());
            services.notifications.stop();
            assert!(!services.dictation.install_async(Arc::new(AtomicBool::new(false))).await);
            assert!(!services.call_media.open_microphone_async(48000, Arc::new(|_| {})).await.is_ok());
            assert!(!services.call_media.open_speaker_async(48000).await.is_ok());
        });

        unsafe {
            match prev_disp {
                Some(v) => std::env::set_var("DISPLAY", v),
                None => std::env::remove_var("DISPLAY"),
            }
            match prev_wl {
                Some(v) => std::env::set_var("WAYLAND_DISPLAY", v),
                None => std::env::remove_var("WAYLAND_DISPLAY"),
            }
            match prev_sess {
                Some(v) => std::env::set_var("XDG_SESSION_TYPE", v),
                None => std::env::remove_var("XDG_SESSION_TYPE"),
            }
            match prev_dbus_sess {
                Some(v) => std::env::set_var("DBUS_SESSION_BUS_ADDRESS", v),
                None => std::env::remove_var("DBUS_SESSION_BUS_ADDRESS"),
            }
            match prev_dbus_sys {
                Some(v) => std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", v),
                None => std::env::remove_var("DBUS_SYSTEM_BUS_ADDRESS"),
            }
            match prev_pulse {
                Some(v) => std::env::set_var("PULSE_SERVER", v),
                None => std::env::remove_var("PULSE_SERVER"),
            }
            match prev_data {
                Some(v) => std::env::set_var("HOLM_DATA", v),
                None => std::env::remove_var("HOLM_DATA"),
            }
        }
    }
}

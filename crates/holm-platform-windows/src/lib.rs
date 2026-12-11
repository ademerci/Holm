//! Windows platform backend for Holm (`Holm.Platform.Windows` port).
//!
//! Pure-logic modules under [`logic`] compile unconditionally on all targets so unit tests run
//! natively on Linux as well as Windows. All Win32 / COM / WinRT / DPAPI implementations are
//! gated behind `#[cfg(target_os = "windows")]`.

pub mod logic;

#[cfg(target_os = "windows")]
pub mod app_volume;
#[cfg(target_os = "windows")]
pub mod audio;
#[cfg(target_os = "windows")]
pub mod autostart;
#[cfg(target_os = "windows")]
pub mod bluetooth;
#[cfg(target_os = "windows")]
pub mod call_media;
#[cfg(target_os = "windows")]
pub mod caps_lock;
#[cfg(target_os = "windows")]
pub mod click_away;
#[cfg(target_os = "windows")]
pub mod clipboard;
#[cfg(target_os = "windows")]
pub mod connectivity;
#[cfg(target_os = "windows")]
pub mod dictation;
#[cfg(target_os = "windows")]
pub mod drives;
#[cfg(target_os = "windows")]
pub mod foreground;
#[cfg(target_os = "windows")]
pub mod hot_key;
#[cfg(target_os = "windows")]
pub mod identity;
#[cfg(target_os = "windows")]
pub mod location;
#[cfg(target_os = "windows")]
pub mod media;
#[cfg(target_os = "windows")]
pub mod media_keys;
#[cfg(target_os = "windows")]
pub mod notifications;
#[cfg(target_os = "windows")]
pub mod power;
#[cfg(target_os = "windows")]
pub mod screen;
#[cfg(target_os = "windows")]
pub mod screen_grabber;
#[cfg(target_os = "windows")]
pub mod sensors;
#[cfg(target_os = "windows")]
pub mod shell;
#[cfg(target_os = "windows")]
pub mod sound;
#[cfg(target_os = "windows")]
pub mod store_instance;
#[cfg(target_os = "windows")]
pub mod win32;
#[cfg(target_os = "windows")]
pub mod window;

#[cfg(target_os = "windows")]
pub use app_volume::WindowsAppVolumePlatform;
#[cfg(target_os = "windows")]
pub use audio::WindowsAudioPlatform;
#[cfg(target_os = "windows")]
pub use autostart::{WindowsAutostartPlatform, autostart_take_over};
#[cfg(target_os = "windows")]
pub use bluetooth::WindowsBluetoothPlatform;
#[cfg(target_os = "windows")]
pub use call_media::WindowsCallMediaPlatform;
#[cfg(target_os = "windows")]
pub use caps_lock::WindowsCapsLockPlatform;
#[cfg(target_os = "windows")]
pub use click_away::WindowsClickAwayPlatform;
#[cfg(target_os = "windows")]
pub use clipboard::WindowsClipboardPlatform;
#[cfg(target_os = "windows")]
pub use connectivity::WindowsConnectivityPlatform;
#[cfg(target_os = "windows")]
pub use dictation::WindowsDictationPlatform;
#[cfg(target_os = "windows")]
pub use drives::WindowsRemovableDrivesPlatform;
#[cfg(target_os = "windows")]
pub use foreground::WindowsForegroundPlatform;
#[cfg(target_os = "windows")]
pub use hot_key::WindowsHotKeyPlatform;
#[cfg(target_os = "windows")]
pub use identity::WindowsIdentityPlatform;
#[cfg(target_os = "windows")]
pub use location::WindowsLocationPlatform;
#[cfg(target_os = "windows")]
pub use media::WindowsMediaPlatform;
#[cfg(target_os = "windows")]
pub use media_keys::WindowsMediaKeysPlatform;
#[cfg(target_os = "windows")]
pub use notifications::WindowsNotificationsPlatform;
#[cfg(target_os = "windows")]
pub use power::WindowsPowerPlatform;
#[cfg(target_os = "windows")]
pub use screen::WindowsScreenPlatform;
#[cfg(target_os = "windows")]
pub use screen_grabber::WindowsScreenGrabber;
#[cfg(target_os = "windows")]
pub use sensors::WindowsSensorPlatform;
#[cfg(target_os = "windows")]
pub use shell::WindowsShellPlatform;
#[cfg(target_os = "windows")]
pub use sound::WindowsSoundPlatform;
#[cfg(target_os = "windows")]
pub use store_instance::WindowsStoreInstance;
#[cfg(target_os = "windows")]
pub use window::{WindowsAnimationTimingLease, WindowsNotchWindowPlatform};

pub fn is_supported() -> bool {
    cfg!(target_os = "windows")
}

#[cfg(target_os = "windows")]
mod runtime {
    use std::future::Future;
    use std::sync::OnceLock;

    use tokio::runtime::{Handle, Runtime};

    fn shared_runtime() -> Option<&'static Runtime> {
        static RT: OnceLock<Option<Runtime>> = OnceLock::new();
        RT.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("holm-win-async")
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

    #[allow(dead_code)]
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
}

#[cfg(target_os = "windows")]
pub(crate) use runtime::spawn_task;

#[cfg(target_os = "windows")]
mod services {
    use std::path::Path;
    use std::sync::Arc;

    use holm_platform::PlatformServices;

    use crate::{
        WindowsAppVolumePlatform, WindowsAudioPlatform, WindowsAutostartPlatform,
        WindowsBluetoothPlatform, WindowsCallMediaPlatform, WindowsCapsLockPlatform,
        WindowsClickAwayPlatform, WindowsClipboardPlatform, WindowsConnectivityPlatform,
        WindowsDictationPlatform, WindowsForegroundPlatform, WindowsHotKeyPlatform,
        WindowsIdentityPlatform, WindowsLocationPlatform, WindowsMediaKeysPlatform,
        WindowsMediaPlatform, WindowsNotchWindowPlatform, WindowsNotificationsPlatform,
        WindowsPowerPlatform, WindowsRemovableDrivesPlatform, WindowsScreenPlatform,
        WindowsSensorPlatform, WindowsShellPlatform, WindowsSoundPlatform,
    };

    /// Concrete container of all 24 Windows platform services.
    pub struct WindowsPlatformServices {
        pub notch_window: Arc<WindowsNotchWindowPlatform>,
        pub media: Arc<WindowsMediaPlatform>,
        pub audio: Arc<WindowsAudioPlatform>,
        pub power: Arc<WindowsPowerPlatform>,
        pub bluetooth: Arc<WindowsBluetoothPlatform>,
        pub autostart: Arc<WindowsAutostartPlatform>,
        pub clipboard: Arc<WindowsClipboardPlatform>,
        pub screen: Arc<WindowsScreenPlatform>,
        pub app_volumes: Arc<WindowsAppVolumePlatform>,
        pub shell: Arc<WindowsShellPlatform>,
        pub connectivity: Arc<WindowsConnectivityPlatform>,
        pub caps_lock: Arc<WindowsCapsLockPlatform>,
        pub hot_key: Arc<WindowsHotKeyPlatform>,
        pub drives: Arc<WindowsRemovableDrivesPlatform>,
        pub click_away: Arc<WindowsClickAwayPlatform>,
        pub foreground: Arc<WindowsForegroundPlatform>,
        pub sensors: Arc<WindowsSensorPlatform>,
        pub notifications: Arc<WindowsNotificationsPlatform>,
        pub identity: Arc<WindowsIdentityPlatform>,
        pub dictation: Arc<WindowsDictationPlatform>,
        pub media_keys: Arc<WindowsMediaKeysPlatform>,
        pub location: Arc<WindowsLocationPlatform>,
        pub sound: Arc<WindowsSoundPlatform>,
        pub call_media: Arc<WindowsCallMediaPlatform>,
    }

    impl Default for WindowsPlatformServices {
        fn default() -> Self {
            Self::new()
        }
    }

    impl WindowsPlatformServices {
        pub fn new() -> Self {
            Self {
                notch_window: Arc::new(WindowsNotchWindowPlatform::new()),
                media: Arc::new(WindowsMediaPlatform::new()),
                audio: Arc::new(WindowsAudioPlatform::new()),
                power: Arc::new(WindowsPowerPlatform::new()),
                bluetooth: Arc::new(WindowsBluetoothPlatform::new()),
                autostart: Arc::new(WindowsAutostartPlatform::new()),
                clipboard: Arc::new(WindowsClipboardPlatform::new()),
                screen: Arc::new(WindowsScreenPlatform::new()),
                app_volumes: Arc::new(WindowsAppVolumePlatform::new()),
                shell: Arc::new(WindowsShellPlatform::new()),
                connectivity: Arc::new(WindowsConnectivityPlatform::new()),
                caps_lock: Arc::new(WindowsCapsLockPlatform::new()),
                hot_key: Arc::new(WindowsHotKeyPlatform::new()),
                drives: Arc::new(WindowsRemovableDrivesPlatform::new()),
                click_away: Arc::new(WindowsClickAwayPlatform::new()),
                foreground: Arc::new(WindowsForegroundPlatform::new()),
                sensors: Arc::new(WindowsSensorPlatform::new()),
                notifications: Arc::new(WindowsNotificationsPlatform::new()),
                identity: Arc::new(WindowsIdentityPlatform::new()),
                dictation: Arc::new(WindowsDictationPlatform::new()),
                media_keys: Arc::new(WindowsMediaKeysPlatform::new()),
                location: Arc::new(WindowsLocationPlatform::new()),
                sound: Arc::new(WindowsSoundPlatform::new()),
                call_media: Arc::new(WindowsCallMediaPlatform::new()),
            }
        }

        pub fn new_in(_folder: impl AsRef<Path>) -> Self {
            Self::new()
        }

        pub fn build() -> PlatformServices {
            Self::new().into_platform_services()
        }

        pub fn build_in(folder: impl AsRef<Path>) -> PlatformServices {
            Self::new_in(folder).into_platform_services()
        }

        pub fn into_platform_services(self) -> PlatformServices {
            self.platform_services()
        }

        pub fn platform_services(&self) -> PlatformServices {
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

    pub fn build_platform_services() -> PlatformServices {
        WindowsPlatformServices::build()
    }
}

#[cfg(target_os = "windows")]
pub use services::{WindowsPlatformServices, build_platform_services};

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use holm_platform::{AutostartPlatform, NotificationAccess};

    #[test]
    fn windows_platform_services_builds_and_exposes_expected_capabilities() {
        assert!(is_supported());

        let concrete = WindowsPlatformServices::new();
        assert!(
            concrete.autostart.can_change() || holm_core::settings::AppSettings::is_read_only()
        );

        let services = WindowsPlatformServices::build();
        assert!(services.app_volumes.supported());
        assert!(services.dictation.reports_listening());
        assert!(services.media_keys.is_supported());
        assert!(services.location.is_supported());
        assert!(services.notifications.retains_toasts_across_restarts());
        assert_eq!(services.notifications.access(), NotificationAccess::Off);
        assert_eq!(
            services.bluetooth.settings_link(),
            Some("ms-settings:bluetooth")
        );
        assert!(services.shell.system_drive().ends_with(":\\"));
        assert!(services.call_media.is_supported());

        let from_helper = build_platform_services();
        assert!(from_helper.location.is_supported());

        let from_dir = WindowsPlatformServices::build_in(std::env::temp_dir());
        assert!(from_dir.media_keys.is_supported());
    }
}

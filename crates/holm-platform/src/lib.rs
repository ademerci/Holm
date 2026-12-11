//! Cross-platform OS abstraction traits, DTOs, capability flags, `No*` fallbacks,
//! pure platform helpers, and `UnixIdentityPlatform` (`secret.key` AES-256-GCM sealing).

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub mod audio;
pub mod call_media;
pub mod device;
pub mod extras;
pub mod identity;
pub mod input;
pub mod media;
pub mod screen;
pub mod sensors;
pub mod system;
pub mod window;

pub use audio::{
    AppIcon, AppVolumeEntry, AppVolumePlatform, AudioOutput, AudioPlatform, NoAppVolumePlatform,
    NoAudioPlatform,
};
pub use call_media::{
    CallDevice, CallDeviceProblem, CallMediaPlatform, CallSamples, CameraCapture, CameraFrame,
    MicrophoneCapture, NoCallMediaPlatform, SpeakerOutput,
};
pub use device::{
    BluetoothDeviceState, BluetoothPlatform, DeviceGlyphs, NoBluetoothPlatform, NoPowerPlatform,
    PairedDevice, PowerPlatform, PowerState,
};
pub use extras::{
    ApproximateLocation, DictationPlatform, DictationTicker, DictationTickerFactory,
    LocationPlatform, NoDictationPlatform, NoLocationPlatform,
};
pub use identity::{IdentityError, IdentityPlatform, UnixIdentityPlatform};
pub use input::{
    CapsLockPlatform, ClickAwayPlatform, ClipPrivacy, ClipboardFormats, ClipboardPlatform,
    HotKeyCombo, HotKeyModifiers, HotKeyPlatform, MediaKey, MediaKeysMath, MediaKeysPlatform,
    NoCapsLockPlatform, NoClickAwayPlatform, NoClipboardPlatform, NoHotKeyPlatform,
    NoMediaKeysPlatform,
};
pub use media::{MediaPlatform, MediaState, MediaTimeline, NoMediaPlatform};
pub use screen::{
    ForegroundPlatform, ForegroundWindow, NoForegroundPlatform, NoScreenPlatform, ScreenGrabber,
    ScreenImage, ScreenPlatform,
};
pub use sensors::{
    NoNotificationsPlatform, NoSensorPlatform, NotificationAccess, NotificationSnapshot,
    NotificationsPlatform, SensorActivity, SensorPlatform, SystemNotification,
};
pub use system::{
    AppCommand, AutostartPlatform, ConnectivityPlatform, NetworkLinkInfo, NoAutostartPlatform,
    NoConnectivityPlatform, NoRemovableDrivesPlatform, NoShellPlatform, NoSoundPlatform,
    RemovableDrive, RemovableDrivesPlatform, ShellPlatform, SoundPlatform,
};
pub use window::{
    AnimationTimingLease, HitRect, NativeWindow, NoNotchWindowPlatform, NotchWindowPlatform,
    PlatformWindow, UiDispatcher,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// RAII token returned when subscribing to a platform event. Dropping unsubscribes automatically.
#[must_use = "dropping a Subscription immediately unsubscribes; bind it or call detach()"]
pub struct Subscription {
    unsub: Option<Box<dyn FnOnce() + Send + Sync>>,
}

impl Default for Subscription {
    fn default() -> Self {
        Self::empty()
    }
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("active", &self.unsub.is_some())
            .finish()
    }
}

impl Subscription {
    pub fn empty() -> Self {
        Self { unsub: None }
    }

    pub fn from_fn(f: impl FnOnce() + Send + Sync + 'static) -> Self {
        Self {
            unsub: Some(Box::new(f)),
        }
    }

    /// Keeps the subscription alive for the lifetime of the service.
    pub fn detach(mut self) {
        self.unsub = None;
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(f) = self.unsub.take() {
            f();
        }
    }
}

type Listener<T> = Arc<dyn Fn(&T) + Send + Sync>;
type ListenerList<T> = (u64, Vec<(u64, Listener<T>)>);

/// Thread-safe multicast event hub mirroring C# `event Action<T>?`.
/// Drops the internal mutex before invoking callbacks so listeners can subscribe, unsubscribe, or
/// re-emit safely without deadlocking.
pub struct EventHub<T: 'static> {
    inner: Arc<Mutex<ListenerList<T>>>,
}

impl<T: 'static> Clone for EventHub<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T: 'static> Default for EventHub<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> EventHub<T> {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new((0, Vec::new()))),
        }
    }

    pub fn subscribe(&self, cb: Arc<dyn Fn(&T) + Send + Sync>) -> Subscription {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.0 += 1;
        let id = guard.0;
        guard.1.push((id, cb));
        let weak = Arc::downgrade(&self.inner);
        Subscription::from_fn(move || {
            if let Some(arc) = weak.upgrade() {
                let mut g = arc.lock().unwrap_or_else(|e| e.into_inner());
                g.1.retain(|(entry_id, _)| *entry_id != id);
            }
        })
    }

    pub fn emit(&self, value: &T) {
        let listeners: Vec<Listener<T>> = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.1.iter().map(|(_, cb)| Arc::clone(cb)).collect()
        };
        for cb in listeners {
            cb(value);
        }
    }
}

/// Root container of all 23 OS domain services injected into `holm-ui` and `holm-app`.
#[derive(Clone)]
pub struct PlatformServices {
    pub notch_window: Arc<dyn NotchWindowPlatform>,
    pub media: Arc<dyn MediaPlatform>,
    pub audio: Arc<dyn AudioPlatform>,
    pub power: Arc<dyn PowerPlatform>,
    pub bluetooth: Arc<dyn BluetoothPlatform>,
    pub autostart: Arc<dyn AutostartPlatform>,
    pub clipboard: Arc<dyn ClipboardPlatform>,
    pub screen: Arc<dyn ScreenPlatform>,
    pub app_volumes: Arc<dyn AppVolumePlatform>,
    pub shell: Arc<dyn ShellPlatform>,
    pub connectivity: Arc<dyn ConnectivityPlatform>,
    pub caps_lock: Arc<dyn CapsLockPlatform>,
    pub hot_key: Arc<dyn HotKeyPlatform>,
    pub drives: Arc<dyn RemovableDrivesPlatform>,
    pub click_away: Arc<dyn ClickAwayPlatform>,
    pub foreground: Arc<dyn ForegroundPlatform>,
    pub sensors: Arc<dyn SensorPlatform>,
    pub notifications: Arc<dyn NotificationsPlatform>,
    pub identity: Arc<dyn IdentityPlatform>,
    pub dictation: Arc<dyn DictationPlatform>,
    pub media_keys: Arc<dyn MediaKeysPlatform>,
    pub location: Arc<dyn LocationPlatform>,
    pub sound: Arc<dyn SoundPlatform>,
    pub call_media: Arc<dyn CallMediaPlatform>,
}

impl Default for PlatformServices {
    fn default() -> Self {
        Self::none()
    }
}

impl PlatformServices {
    /// Equivalent of `NoPlatformServices`: all 22 `No*` fallbacks plus
    /// `UnixIdentityPlatform::default_for_user()`.
    pub fn none() -> Self {
        Self::with_identity(Arc::new(UnixIdentityPlatform::default_for_user()))
    }

    /// Equivalent of `NoPlatformServices` with an explicit identity folder (useful in tests).
    pub fn none_in(folder: impl AsRef<Path>) -> Self {
        Self::with_identity(Arc::new(UnixIdentityPlatform::new(folder)))
    }

    fn with_identity(identity: Arc<dyn IdentityPlatform>) -> Self {
        Self {
            notch_window: Arc::new(NoNotchWindowPlatform),
            media: Arc::new(NoMediaPlatform),
            audio: Arc::new(NoAudioPlatform),
            power: Arc::new(NoPowerPlatform),
            bluetooth: Arc::new(NoBluetoothPlatform),
            autostart: Arc::new(NoAutostartPlatform),
            clipboard: Arc::new(NoClipboardPlatform),
            screen: Arc::new(NoScreenPlatform),
            app_volumes: Arc::new(NoAppVolumePlatform),
            shell: Arc::new(NoShellPlatform),
            connectivity: Arc::new(NoConnectivityPlatform),
            caps_lock: Arc::new(NoCapsLockPlatform),
            hot_key: Arc::new(NoHotKeyPlatform),
            drives: Arc::new(NoRemovableDrivesPlatform),
            click_away: Arc::new(NoClickAwayPlatform),
            foreground: Arc::new(NoForegroundPlatform),
            sensors: Arc::new(NoSensorPlatform),
            notifications: Arc::new(NoNotificationsPlatform),
            identity,
            dictation: Arc::new(NoDictationPlatform),
            media_keys: Arc::new(NoMediaKeysPlatform),
            location: Arc::new(NoLocationPlatform),
            sound: Arc::new(NoSoundPlatform),
            call_media: Arc::new(NoCallMediaPlatform),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn event_hub_reentrancy_detach_and_drop() {
        let hub: EventHub<i32> = EventHub::new();
        let count_a = Arc::new(AtomicUsize::new(0));
        let count_b = Arc::new(AtomicUsize::new(0));

        let ca = Arc::clone(&count_a);
        let sub_a = hub.subscribe(Arc::new(move |v| {
            ca.fetch_add(*v as usize, Ordering::SeqCst);
        }));

        let cb = Arc::clone(&count_b);
        let sub_b = hub.subscribe(Arc::new(move |v| {
            cb.fetch_add(*v as usize, Ordering::SeqCst);
        }));
        sub_b.detach();

        hub.emit(&2);
        assert_eq!(count_a.load(Ordering::SeqCst), 2);
        assert_eq!(count_b.load(Ordering::SeqCst), 2);

        drop(sub_a);
        hub.emit(&3);
        assert_eq!(count_a.load(Ordering::SeqCst), 2);
        assert_eq!(count_b.load(Ordering::SeqCst), 5);

        // Re-entrancy: listener unsubscribes itself and emits recursively without deadlocking.
        let slot: Arc<Mutex<Option<Subscription>>> = Arc::new(Mutex::new(None));
        let slot_cb = Arc::clone(&slot);
        let hub_cb = hub.clone();
        let reentrant_hits = Arc::new(AtomicUsize::new(0));
        let rh = Arc::clone(&reentrant_hits);
        let sub_r = hub.subscribe(Arc::new(move |v| {
            rh.fetch_add(1, Ordering::SeqCst);
            drop(slot_cb.lock().unwrap().take());
            if *v == 1 {
                hub_cb.emit(&99);
            }
        }));
        *slot.lock().unwrap() = Some(sub_r);

        hub.emit(&1);
        assert_eq!(reentrant_hits.load(Ordering::SeqCst), 1);
        assert_eq!(count_b.load(Ordering::SeqCst), 5 + 1 + 99);
    }

    #[test]
    fn platform_services_none_capabilities_and_codepoints() {
        let dir = std::env::temp_dir().join(format!("holm_none_in_{}", std::process::id()));
        let services = PlatformServices::none_in(&dir);

        assert!(!services.autostart.can_change());
        assert!(!services.autostart.is_enabled());
        assert!(!services.app_volumes.supported());
        assert!(services.app_volumes.read().is_empty());
        assert!(!services.screen.can_read_text());
        assert!(!services.screen.hide_from_capture(NativeWindow::Headless, true));
        assert!(!services.dictation.reports_listening());
        assert!(services.dictation.find_handy().is_none());
        assert!(!services.dictation.overlay_off());
        assert!(!services.media_keys.is_supported());
        assert!(!services.location.is_supported());
        assert_eq!(services.notifications.access(), NotificationAccess::Unavailable);
        assert!(!services.notifications.retains_toasts_across_restarts());
        assert!(services.notifications.access_hint().is_none());
        assert!(services.notifications.logo_of("app").is_none());
        assert_eq!(services.connectivity.online(), None);
        assert!(services.connectivity.current_link().is_none());
        assert!(services.audio.try_get_volume().is_none());
        assert!(!services.audio.meter_working());
        assert_eq!(services.audio.meter_bar(0, 8), 0.0);
        assert_eq!(services.audio.outputs(), (Vec::new(), None));
        assert!(!services.audio.set_default_output("x"));
        assert_eq!(services.power.read(), PowerState::default());
        assert!(services.bluetooth.scan_batteries().is_empty());
        assert!(services.bluetooth.paired().is_empty());
        assert!(!services.bluetooth.set_connected("id", true));
        assert!(services.bluetooth.settings_link().is_none());
        assert!(!services.hot_key.start());
        assert!(!services.hot_key.start_with(Some(&HotKeyCombo::default_combo())));
        assert!(!services.call_media.is_supported());
        assert_eq!(services.foreground.read(0, 0, 100, 100), ForegroundWindow::default());
        assert!(services.sensors.in_use().is_empty());
        assert_eq!(services.sensors.try_get_microphone_mute(), None);
        assert_eq!(services.drives.eject("E"), Some("Not supported here".to_string()));
        assert_eq!(services.shell.system_drive(), "/");
        assert!(services.media.read_timeline().is_none());
        assert!(services.clipboard.owner_process().is_none());

        // Verify DeviceGlyphs & AudioOutput codepoints match Holm.Platform & icons.txt
        assert_eq!(DeviceGlyphs::HEADPHONES, "\u{E7F6}");
        assert_eq!(DeviceGlyphs::MOUSE, "\u{E962}");
        assert_eq!(DeviceGlyphs::KEYBOARD, "\u{E765}");
        assert_eq!(DeviceGlyphs::CONTROLLER, "\u{E7FC}");
        assert_eq!(DeviceGlyphs::PEN, "\u{EDC6}");
        assert_eq!(DeviceGlyphs::PHONE, "\u{E8EA}");
        assert_eq!(DeviceGlyphs::COMPUTER, "\u{E7F8}");
        assert_eq!(DeviceGlyphs::OTHER, "\u{E702}");

        assert_eq!(AudioOutput::SPEAKERS, "\u{E7F5}");
        assert_eq!(AudioOutput::HEADPHONES, "\u{E7F6}");
        assert_eq!(AudioOutput::HEADSET, "\u{E95B}");
        assert_eq!(AudioOutput::DISPLAY, "\u{E7F4}");

        // Verify Subscription debug & default
        let empty = Subscription::default();
        assert!(format!("{empty:?}").contains("false"));

        // Verify DictationTickerFactory blanket impl with closures
        let ticked = Arc::new(AtomicBool::new(false));
        let ticked_cb = Arc::clone(&ticked);
        let factory = move |on_tick: Arc<dyn Fn() + Send + Sync>| {
            on_tick();
            let ticked_inner = Arc::clone(&ticked_cb);
            move |running: bool| {
                ticked_inner.store(running, Ordering::SeqCst);
            }
        };
        let hit = Arc::new(AtomicBool::new(false));
        let hit_cb = Arc::clone(&hit);
        let ticker = factory.create(Arc::new(move || hit_cb.store(true, Ordering::SeqCst)));
        assert!(hit.load(Ordering::SeqCst));
        ticker.set_running(true);
        assert!(ticked.load(Ordering::SeqCst));

        // Verify all No* async BoxFutures resolve immediately to expected fallback values
        fn poll_ready<T>(mut fut: BoxFuture<'_, T>) -> T {
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            match fut.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(v) => v,
                std::task::Poll::Pending => panic!("No* BoxFuture should be immediately ready"),
            }
        }
        poll_ready(services.media.start_async());
        assert!(poll_ready(services.media.read_async()).is_none());
        assert!(poll_ready(services.media.read_cover_async()).is_none());
        assert_eq!(poll_ready(services.bluetooth.radio_async()), None);
        assert!(!poll_ready(services.bluetooth.set_radio_async(true)));
        assert!(poll_ready(services.screen.capture_async(0, 0, 10, 10)).is_none());
        assert!(poll_ready(services.screen.read_text_async(Path::new("x.png"))).is_none());
        poll_ready(services.notifications.start_async(false));
        assert_eq!(
            poll_ready(services.notifications.read_async()),
            NotificationSnapshot::default()
        );
        assert!(!poll_ready(
            services
                .dictation
                .install_async(Arc::new(AtomicBool::new(false)))
        ));
        assert!(poll_ready(services.location.try_get_approximate_async()).is_none());
        assert!(!poll_ready(services.call_media.open_camera_async(640, 480)).is_ok());
        assert_eq!(
            poll_ready(services.call_media.open_speaker_async(48000)).problem,
            CallDeviceProblem::Missing
        );
        assert_eq!(
            poll_ready(
                services
                    .call_media
                    .open_microphone_async(48000, Arc::new(|_| {}))
            )
            .problem,
            CallDeviceProblem::Missing
        );

        // Ensure Default and Clone work
        let cloned = services.clone();
        assert!(!cloned.location.is_supported());
        let _default_services = PlatformServices::default();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

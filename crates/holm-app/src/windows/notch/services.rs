//! The system services that feed the notch, started and stopped as their switches say:
//! notifications (`NotchWindow.Messages.cs`), volume and outputs (`NotchWindow.cs`, `Output.cs`),
//! battery and Bluetooth (`Devices.cs`), the network (`Connectivity.cs`), camera and microphone
//! (`Privacy.cs`, `Call.cs`), USB drives (`Usb.cs`), Caps Lock (`CapsLock.cs`), media keys
//! (`Popups.cs`) and the window in front (`Fullscreen.cs`).
//!
//! Every platform callback runs on its own thread: it only writes into [`Pending`] and wakes the UI
//! loop, and the next frame ([`NotchWindow::step_services`]) does the work. Anything that may block
//! runs on the Tokio runtime and posts its answer back the same way.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::notify::Messengers;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::system::{Browsers, Calls, Sensor, SensorUse, UsbDrives};
use holm_platform::{
    AudioOutput, BluetoothDeviceState, MediaKey, MediaKeysMath, NotificationAccess, NotificationSnapshot,
    PlatformServices, PowerState, RemovableDrive, SensorActivity, Subscription, UiDispatcher,
};
use holm_ui::{MotionScheduler, SurfaceRole, UiEngine};
use jiff::Timestamp;

use super::notify_center::{InboxItem, POPUP_TIMEOUT_SECONDS};
use super::shape::NotchShape;
use super::{NotchCommand, NotchWindow, is_node_effectively_visible};
use crate::host::HostSession;
use crate::l10n::L10n;
use crate::social::call_window::format_elapsed;
use crate::state::{AppState, NotchState, SharingHooks};

const USB_GLYPH: char = '\u{E88E}';
/// The USB pop-out's tag: the drive's id follows.
const USB_TAG: &str = "usb:";
/// `Fullscreen.cs`: the window in front is asked every 1.5 s (and at once when it changes).
const FOREGROUND_EVERY_S: f64 = 1.5;

/// What the platform threads left for the next frame.
#[derive(Default)]
struct Pending {
    volume: Option<(f32, bool)>,
    default_device: bool,
    power: bool,
    sensors: bool,
    notifications_changed: bool,
    snapshot: Option<NotificationSnapshot>,
    drives_present: Option<Vec<RemovableDrive>>,
    drives_arrived: Vec<RemovableDrive>,
    drives_removed: Vec<String>,
    ejected: Vec<(RemovableDrive, Option<String>)>,
    caps: Vec<bool>,
    media_keys: Vec<MediaKey>,
    foreground: bool,
    bluetooth: Option<Vec<BluetoothDeviceState>>,
    /// `(name, connect, done)` of a Bluetooth device asked to connect or disconnect.
    bluetooth_asked: Vec<(String, bool, bool)>,
    outputs: Option<(Vec<AudioOutput>, Option<String>)>,
    /// Buttons of the cards shown from here: `(tag, index)`.
    task_buttons: Vec<(String, usize)>,
}

type PendingSlot = Arc<Mutex<Pending>>;

fn post(q: &PendingSlot, wake: &Arc<dyn UiDispatcher>, f: impl FnOnce(&mut Pending)) {
    f(&mut q.lock().unwrap_or_else(|e| e.into_inner()));
    wake.post(Box::new(|| {}));
}

/// The switches as they were last applied: a change starts or stops a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Switches {
    notifications: bool,
    connectivity: bool,
    caps_lock: bool,
    usb_drives: bool,
    media_keys: bool,
    downloads: bool,
}

impl Switches {
    fn of(settings: &AppSettings) -> Self {
        Self {
            notifications: settings.messages || settings.all_notifications,
            connectivity: settings.connectivity,
            caps_lock: settings.caps_lock,
            usb_drives: settings.usb_drives,
            media_keys: settings.notch_only_popups,
            downloads: settings.downloads,
        }
    }
}

pub struct ServicesState {
    q: PendingSlot,
    _subs: Vec<Subscription>,
    applied: Option<Switches>,
    notifications_running: bool,
    reading_notifications: bool,
    read_notifications_again: bool,
    power_known: bool,
    bt_known: bool,
    bt_scanning: bool,
    /// Every app using the camera or microphone now, whatever the dot's switch says.
    all_sensors: Vec<SensorUse>,
    /// What the dot already announced (`Privacy.cs` `_knownSensors`).
    known_sensors: HashSet<(Sensor, String)>,
    usb_shown: Option<String>,
    ejecting: Option<String>,
    /// Read on the media-key hook's thread: what the notch takes (`TakesMediaKey`).
    keys_hidden: Arc<AtomicBool>,
    keys_has_media: Arc<AtomicBool>,
    next_foreground_s: f64,
    /// Peeks asked for where no motion scheduler is at hand ("Music paused for the call").
    peeks: Vec<(String, String, f64)>,
}

impl ServicesState {
    pub fn new(platform: &PlatformServices, dispatcher: &Arc<dyn UiDispatcher>) -> Self {
        let q: PendingSlot = Arc::new(Mutex::new(Pending::default()));
        let mut subs = Vec::new();
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(
                platform
                    .audio
                    .subscribe_volume_changed(Arc::new(move |level, muted| {
                        post(&q, &w, |p| p.volume = Some((level, muted)));
                    })),
            );
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(
                platform
                    .audio
                    .subscribe_default_device_changed(Arc::new(move || {
                        post(&q, &w, |p| p.default_device = true);
                    })),
            );
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.power.subscribe_changed(Arc::new(move || {
                post(&q, &w, |p| p.power = true);
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.sensors.subscribe_changed(Arc::new(move || {
                post(&q, &w, |p| p.sensors = true);
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.notifications.subscribe_changed(Arc::new(move || {
                post(&q, &w, |p| p.notifications_changed = true);
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.drives.subscribe_arrived(Arc::new(move |drive| {
                let drive = drive.clone();
                post(&q, &w, |p| p.drives_arrived.push(drive));
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.drives.subscribe_removed(Arc::new(move |id| {
                let id = id.to_string();
                post(&q, &w, |p| p.drives_removed.push(id));
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.caps_lock.subscribe_changed(Arc::new(move |on| {
                post(&q, &w, |p| p.caps.push(on));
            })));
        }
        Self {
            q,
            _subs: subs,
            applied: None,
            notifications_running: false,
            reading_notifications: false,
            read_notifications_again: false,
            power_known: false,
            bt_known: false,
            bt_scanning: false,
            all_sensors: Vec::new(),
            known_sensors: HashSet::new(),
            usb_shown: None,
            ejecting: None,
            keys_hidden: Arc::new(AtomicBool::new(false)),
            keys_has_media: Arc::new(AtomicBool::new(false)),
            next_foreground_s: 0.0,
            peeks: Vec::new(),
        }
    }

    /// The call the music pauses for: shown or not (`UpdateCallPause` reads every app).
    pub fn pause_call(&self) -> Option<SensorUse> {
        Calls::current(&self.all_sensors).cloned()
    }

    pub fn ask_peek(&mut self, title: &str, detail: &str, seconds: f64) {
        self.peeks
            .push((title.to_string(), detail.to_string(), seconds));
    }
}

/// `Devices.cs` `ReadPower`: what to say when the battery changes.
pub fn power_peek(before: PowerState, now: PowerState) -> Option<(&'static str, String)> {
    if !now.has_battery {
        return None;
    }
    if now.on_ac && !before.on_ac {
        Some(("Charging", format!("{}%", now.percent)))
    } else if !now.on_ac && now.percent < before.percent && matches!(now.percent, 20 | 10 | 5) {
        Some(("Low battery", format!("{}%", now.percent)))
    } else {
        None
    }
}

/// `Devices.cs` `ScanBluetooth`: a device that just connected, or else one that just ran low.
pub fn bluetooth_peek(
    before: &[BluetoothDeviceState],
    found: &[BluetoothDeviceState],
) -> Option<(String, String)> {
    let previous = |d: &BluetoothDeviceState| {
        before
            .iter()
            .rfind(|p| p.address.eq_ignore_ascii_case(&d.address))
    };
    let arrived = found
        .iter()
        .find(|d| d.is_connected && !previous(d).is_some_and(|p| p.is_connected));
    let low = found
        .iter()
        .find(|d| d.is_connected && d.battery <= 15 && previous(d).is_some_and(|p| p.battery > 15));
    arrived
        .or(low)
        .map(|d| (d.name.clone(), format!("{}%", d.battery)))
}

/// `Privacy.cs` `OnSensorsChanged`: the apps that started now and should be announced.
pub fn sensors_to_announce(
    uses: &[SensorUse],
    known: &HashSet<(Sensor, String)>,
    call: Option<&SensorUse>,
    dictation: bool,
) -> Vec<SensorUse> {
    uses.iter()
        .filter(|u| !known.contains(&(u.sensor, u.key.clone())))
        .filter(|u| !(u.sensor == Sensor::Microphone && call.is_some_and(|c| c.key == u.key)))
        .filter(|u| !(dictation && super::dictation::handy_records(u)))
        .cloned()
        .collect()
}

/// The messenger whose process is in front (`Messengers.ForProcess ?? ForApp`).
fn front_messenger(process: &str) -> Option<&'static str> {
    Messengers::for_process(Some(process))
        .or_else(|| Messengers::for_app(Some(process), None))
        .map(|m| m.key)
}

/// One logo per app (case ignored) while the closed notch shows messages, plus the update's.
pub fn badge_logo_count<'a>(
    apps: impl Iterator<Item = &'a str>,
    instrument: bool,
    closed_notch_messages: bool,
    has_update: bool,
) -> usize {
    if instrument {
        return 0;
    }
    let apps = if closed_notch_messages {
        apps.map(str::to_lowercase).collect::<HashSet<_>>().len()
    } else {
        0
    };
    apps + usize::from(has_update)
}

/// Seconds until just after the next full minute of the local clock (`ScheduleMinute`).
pub fn until_next_minute() -> f64 {
    let now = Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::system())
        .datetime();
    seconds_to_minute(now.second(), now.subsec_nanosecond())
}

fn seconds_to_minute(second: i8, nanos: i32) -> f64 {
    60.0 - f64::from(second) - f64::from(nanos) / 1e9 + 0.05
}

fn sensor_use(a: &SensorActivity) -> SensorUse {
    SensorUse::new(
        if a.camera {
            Sensor::Camera
        } else {
            Sensor::Microphone
        },
        a.name.clone(),
        a.key.clone(),
        a.since,
    )
}

impl NotchWindow {
    /// Runs `job` off the UI thread (on the runtime's blocking pool); inline without a runtime.
    fn off_ui(&self, job: impl FnOnce() + Send + 'static) {
        match self.runtime_handle.as_ref() {
            Some(rt) => drop(rt.spawn_blocking(job)),
            None => job(),
        }
    }

    /// The logos beside the music in the closed notch (`RefreshMessages`): one per app that wrote,
    /// and the update's. The instrument look shows only the count.
    pub(super) fn media_badge_logo_count(&self, state: &AppState) -> usize {
        let groups = if state.settings.messages {
            self.notify.message_groups()
        } else {
            Vec::new()
        };
        badge_logo_count(
            groups.iter().map(|g| g.app.as_str()),
            state.look.instrument,
            state.settings.closed_notch_messages,
            self.notify.available_update.is_some(),
        )
    }

    /// Starts what runs whatever the switches say (`OnOpened`): volume, battery, camera and
    /// microphone, the window in front. The switched ones follow in [`Self::step_services`].
    pub(super) fn start_platform_services(&mut self, platform: &PlatformServices) {
        self.context_menu.location_supported = platform.location.is_supported();
        platform.audio.start();
        platform.power.start();
        self.home.power = platform.power.read();
        self.services.power_known = true;
        self.scan_bluetooth(platform);
        platform.sensors.start();
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        platform.foreground.watch_changes(Arc::new(move || {
            post(&q, &w, |p| p.foreground = true);
        }));
        post(&self.services.q, &self.dispatcher, |p| p.sensors = true);
    }

    /// Starts and stops the switched services, then does what the platform threads asked for.
    /// True when the notch must be laid out again.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_services(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) -> bool {
        if !self.services_started {
            return false;
        }
        let mut dirty = self.sync_switches(&state.settings, platform, now_s);
        self.services
            .keys_hidden
            .store(state.inputs.hidden_for_fullscreen, Ordering::Relaxed);
        self.services
            .keys_has_media
            .store(self.media_eq.info.is_some(), Ordering::Relaxed);

        let p = std::mem::take(&mut *self.services.q.lock().unwrap_or_else(|e| e.into_inner()));
        let motion = &mut engine.motion;

        for (title, detail, seconds) in std::mem::take(&mut self.services.peeks) {
            self.notify
                .show_peek(&title, &detail, seconds, now_s, motion);
            dirty = true;
        }

        // Volume (`OnVolumeChanged`): the open notch's slider shows it; otherwise it pops out.
        if let Some((level, muted)) = p.volume {
            self.notify.volume_level = level;
            self.notify.volume_muted = muted;
            let slider_shows = state.notch_state == NotchState::Expanded
                && engine
                    .surfaces
                    .get(&SurfaceRole::OverlayNotch)
                    .is_some_and(|s| {
                        is_node_effectively_visible(&s.scene, self.home.vol_slider_node)
                    });
            if !slider_shows {
                self.notify
                    .show_volume(level, muted, now_s, &mut engine.motion);
            }
            dirty = true;
        }
        if p.default_device {
            platform.audio.start();
            if let Some((level, muted)) = platform.audio.try_get_volume() {
                self.notify.volume_level = level;
                self.notify.volume_muted = muted;
            }
            if state.notch_state == NotchState::Expanded {
                self.read_outputs(platform);
            }
            dirty = true;
        }
        if let Some((outputs, current)) = p.outputs
            && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
        {
            self.home.refresh_output_buttons(
                &mut surf.scene,
                &state.look,
                &outputs,
                current.as_deref(),
            );
            dirty = true;
        }

        if p.power {
            dirty |= self.read_power(platform, now_s, &mut engine.motion);
        }
        if let Some(found) = p.bluetooth {
            dirty |= self.on_bluetooth_scanned(found, now_s, &mut engine.motion);
        }
        for (name, connect, done) in p.bluetooth_asked {
            if done {
                self.scan_bluetooth(platform);
            } else {
                let verb = if connect {
                    "Can't connect "
                } else {
                    "Can't disconnect "
                };
                self.notify
                    .show_peek(&format!("{verb}{name}"), "", 3.0, now_s, &mut engine.motion);
                dirty = true;
            }
        }

        if p.sensors {
            dirty |= self.read_sensors(&state.settings, platform, now_s, Some(&mut engine.motion));
        }

        if p.notifications_changed {
            self.read_notifications(platform);
        }
        if let Some(snapshot) = p.snapshot {
            self.reading_done();
            if self.services.notifications_running {
                self.notify.front_app = self.app_in_front(state, platform, session);
                self.notify.apply_notifications_snapshot(
                    &snapshot,
                    &state.settings,
                    platform,
                    now_s,
                    &mut engine.motion,
                );
                self.mark_front_read(state);
                dirty = true;
            }
            if std::mem::take(&mut self.services.read_notifications_again) {
                self.read_notifications(platform);
            }
        }

        if let Some(present) = p.drives_present
            && state.settings.usb_drives
        {
            for drive in present {
                self.notify.usb_drives.retain(|d| d.id != drive.id);
                self.notify.usb_drives.push(drive);
            }
            dirty = true;
        }
        for drive in p.drives_arrived {
            dirty |= self.usb_arrived(drive, &state.settings, sharing, now_s, &mut engine.motion);
        }
        for id in p.drives_removed {
            self.notify.usb_drives.retain(|d| d.id != id);
            if self.services.usb_shown.as_deref() == Some(id.as_str())
                && self.services.ejecting.as_deref() != Some(id.as_str())
            {
                self.notify.hide_task_with_motion(now_s, &mut engine.motion);
            }
            dirty = true;
        }
        for (drive, problem) in p.ejected {
            self.services.ejecting = None;
            self.show_usb_card(&drive, problem, now_s, &mut engine.motion);
            dirty = true;
        }
        for (tag, idx) in p.task_buttons {
            dirty |= self.on_service_card_button(&tag, idx, platform, now_s, &mut engine.motion);
        }

        for on in p.caps {
            self.notify.caps_on = on;
            if state.settings.caps_lock {
                let (title, detail, seconds) = if on {
                    ("Caps Lock on", "ABC", 2.0)
                } else {
                    ("Caps Lock off", "abc", 1.5)
                };
                self.notify
                    .show_peek(title, detail, seconds, now_s, &mut engine.motion);
            }
            dirty = true;
        }
        for key in p.media_keys {
            dirty |= self.press_media_key(key, platform, now_s, &mut engine.motion);
        }

        if p.foreground || now_s >= self.services.next_foreground_s {
            dirty |=
                self.watch_fullscreen(engine, state, platform, sharing, session, dev_top, now_s);
        }
        dirty
    }

    /// Starts and stops the services whose switch changed (`StartMessages`, `StartConnectivity`,
    /// `StartCapsLock`, `StartUsb`, `StartMediaKeys`).
    fn sync_switches(
        &mut self,
        settings: &AppSettings,
        platform: &PlatformServices,
        _now_s: f64,
    ) -> bool {
        let want = Switches::of(settings);
        let before = self.services.applied.replace(want);
        if before == Some(want) {
            return false;
        }
        let changed = |f: fn(&Switches) -> bool| before.is_none_or(|b| f(&b) != f(&want));

        if changed(|s| s.notifications) {
            if want.notifications {
                self.start_notifications(platform, true);
            } else if before.is_some() {
                self.services.notifications_running = false;
                platform.notifications.stop();
                self.notify.inbox.reset();
            }
        }
        if changed(|s| s.connectivity) {
            platform.connectivity.stop();
            if want.connectivity {
                platform.connectivity.start();
                // What it is now, without a pop-out: only a change is news.
                self.notify.online = platform.connectivity.online().unwrap_or(true);
            }
        }
        if changed(|s| s.caps_lock) {
            platform.caps_lock.stop();
            if want.caps_lock {
                platform.caps_lock.start();
            }
        }
        if changed(|s| s.usb_drives) {
            platform.drives.stop();
            self.notify.usb_drives.clear();
            if want.usb_drives {
                platform.drives.start();
                // Already plugged in at start-up: in the open notch, without popping out.
                let drives = Arc::clone(&platform.drives);
                let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
                self.off_ui(move || {
                    let present = drives.present();
                    post(&q, &w, |p| p.drives_present = Some(present));
                });
            }
        }
        if changed(|s| s.downloads) {
            self.notify.stop_download_watcher();
            let folder = platform.shell.downloads_folder();
            if want.downloads && folder.is_dir() {
                let folder_wait = platform.shell.folder_wait(&folder);
                self.notify.start_download_watcher(folder, folder_wait);
            }
        }
        if changed(|s| s.media_keys) {
            platform.media_keys.stop();
            if want.media_keys && platform.media_keys.is_supported() {
                let (hidden, has_media) = (
                    Arc::clone(&self.services.keys_hidden),
                    Arc::clone(&self.services.keys_has_media),
                );
                let takes = Arc::new(move |key: MediaKey| {
                    !hidden.load(Ordering::Relaxed)
                        && (matches!(
                            key,
                            MediaKey::VolumeMute | MediaKey::VolumeDown | MediaKey::VolumeUp
                        ) || has_media.load(Ordering::Relaxed))
                });
                let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
                let press = Arc::new(move |key: MediaKey| post(&q, &w, |p| p.media_keys.push(key)));
                let _ = platform.media_keys.start(takes, press);
            }
        }
        true
    }

    fn start_notifications(&mut self, platform: &PlatformServices, ask: bool) {
        if !self.services.notifications_running {
            self.notify.inbox.start_watching(Timestamp::now());
        }
        self.services.notifications_running = true;
        let Some(rt) = self.runtime_handle.as_ref() else {
            return;
        };
        let notifications = Arc::clone(&platform.notifications);
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        rt.spawn(async move {
            notifications.start_async(ask).await;
            post(&q, &w, |p| p.notifications_changed = true);
        });
    }

    /// `ReadNotificationsAsync`: one read at a time, and one more if something changed meanwhile.
    pub(super) fn read_notifications(&mut self, platform: &PlatformServices) {
        if !self.services.notifications_running {
            return;
        }
        if self.services.reading_notifications {
            self.services.read_notifications_again = true;
            return;
        }
        let Some(rt) = self.runtime_handle.as_ref() else {
            return;
        };
        self.services.reading_notifications = true;
        let notifications = Arc::clone(&platform.notifications);
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        rt.spawn(async move {
            let snapshot = notifications.read_async().await;
            post(&q, &w, |p| p.snapshot = Some(snapshot));
        });
    }

    /// The messenger you're looking at, if any: its messages aren't unread (`AppInFront`).
    fn app_in_front(
        &self,
        state: &AppState,
        platform: &PlatformServices,
        session: &Option<&mut dyn HostSession>,
    ) -> Option<&'static str> {
        let screen = session
            .as_deref()
            .and_then(|s| NotchShape::chosen_screen(s, &state.settings))?;
        let b = screen.bounds_px;
        let name = platform.foreground.read(b.x, b.y, b.width, b.height).process_name;
        front_messenger(&name)
    }

    /// A messenger in front reads its messages (`MarkFrontRead`).
    pub(super) fn mark_front_read(&mut self, state: &mut AppState) -> bool {
        match self.notify.front_app {
            Some(front) if state.settings.messages && self.notify.inbox.has_messages_of(front) => {
                self.mark_messages_read(Some(front), state)
            }
            _ => false,
        }
    }

    /// You've seen them: that app's messages, or all with `None`, are read; their receipts are
    /// saved so a restart doesn't bring them back (`Inbox.MarkRead`).
    pub(super) fn mark_messages_read(&mut self, app: Option<&str>, state: &mut AppState) -> bool {
        let (changed, saved) = self.notify.inbox.mark_read(
            app,
            &state.settings.muted_apps,
            Some(&mut state.settings.read_toasts),
        );
        if saved {
            state.settings.save();
            self.pending_commands.push(NotchCommand::SaveSettings);
        }
        changed
    }

    /// A message row was clicked (`OpenMessage`): from a browser back to the site, otherwise the
    /// app by the id its notifications came with, or its link.
    pub(super) fn open_message(
        &mut self,
        item: &InboxItem,
        state: &mut AppState,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let Some(app) = Messengers::get(&item.app) else {
            return;
        };
        self.mark_messages_read(Some(app.key), state);
        self.motion.record_closed_at(self.last_pointer);
        self.expanded_request = false;
        let opened = if let Some(site) = item.site.as_deref() {
            platform.shell.open(Path::new(&format!("https://{site}")));
            true
        } else if let Some(id) = self.notify.inbox.app_id_of(app.key)
            && SecurityGuards::is_safe_app_id(Some(id))
            && platform.shell.open_app(id)
        {
            true
        } else if let Some(uri) = app.open_uri {
            platform.shell.open(Path::new(uri));
            true
        } else {
            false
        };
        if !opened {
            let text = format!("{}{}", L10n::t("Can't open "), app.name);
            self.notify.show_peek(&text, "", POPUP_TIMEOUT_SECONDS, now_s, motion);
        }
    }

    fn reading_done(&mut self) {
        self.services.reading_notifications = false;
    }

    /// Each minute: the battery again, as a safety net for a missed event.
    pub(super) fn on_minute(&mut self, platform: &PlatformServices, now_s: f64, motion: &mut MotionScheduler) {
        if self.services_started {
            let _ = self.read_power(platform, now_s, motion);
        }
    }

    /// The open notch shows fresh devices (`ApplyState` on opening): battery, outputs, Bluetooth.
    pub(super) fn on_notch_opened(
        &mut self,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        if !self.services_started {
            return;
        }
        // Access may have been granted in the system's settings since we last asked.
        if settings.messages
            && self.services.notifications_running
            && !matches!(
                platform.notifications.access(),
                NotificationAccess::Allowed | NotificationAccess::Unavailable
            )
        {
            self.start_notifications(platform, false);
        }
        let _ = self.read_power(platform, now_s, motion);
        self.read_outputs(platform);
        self.scan_bluetooth(platform);
    }

    pub(super) fn read_outputs(&self, platform: &PlatformServices) {
        let audio = Arc::clone(&platform.audio);
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        self.off_ui(move || {
            let outputs = audio.outputs();
            post(&q, &w, |p| p.outputs = Some(outputs));
        });
    }

    /// `ReadPower`: "Charging" when plugged in, "Low battery" at 20, 10 and 5 %.
    fn read_power(
        &mut self,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let now = platform.power.read();
        let before = std::mem::replace(&mut self.home.power, now);
        let known = std::mem::replace(&mut self.services.power_known, true);
        if known && let Some((title, detail)) = power_peek(before, now) {
            self.notify.show_peek(title, &detail, 3.0, now_s, motion);
        }
        !known || before != now
    }

    fn scan_bluetooth(&mut self, platform: &PlatformServices) {
        if self.services.bt_scanning {
            return;
        }
        self.services.bt_scanning = true;
        let bluetooth = Arc::clone(&platform.bluetooth);
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        self.off_ui(move || {
            let found = bluetooth.scan_batteries();
            post(&q, &w, |p| p.bluetooth = Some(found));
        });
    }

    fn on_bluetooth_scanned(
        &mut self,
        found: Vec<BluetoothDeviceState>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        self.services.bt_scanning = false;
        let known = std::mem::replace(&mut self.services.bt_known, true);
        if known && found == self.home.bt_devices {
            return false;
        }
        if known && let Some((name, detail)) = bluetooth_peek(&self.home.bt_devices, &found) {
            self.notify.show_peek(&name, &detail, 3.0, now_s, motion);
        }
        self.home.bt_devices = found;
        true
    }

    /// A chip's Bluetooth device asked to connect or disconnect, off the UI thread (`BluetoothItem`).
    pub(super) fn toggle_bluetooth(&mut self, platform: &PlatformServices, address: &str) {
        let device = self
            .home
            .bt_devices
            .iter()
            .find(|d| d.address.eq_ignore_ascii_case(address))
            .map(|d| (d.name.clone(), d.is_connected));
        let bluetooth = Arc::clone(&platform.bluetooth);
        let address = address.to_string();
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        self.off_ui(move || {
            let (name, connected) = device.unwrap_or_else(|| {
                bluetooth
                    .paired()
                    .into_iter()
                    .find(|p| p.id.eq_ignore_ascii_case(&address))
                    .map_or((address.clone(), false), |p| (p.name, p.connected))
            });
            let done = bluetooth.set_connected(&address, !connected);
            post(&q, &w, |p| p.bluetooth_asked.push((name, !connected, done)));
        });
    }

    /// `ReadSensors` + `OnSensorsChanged` + `ShowCall`: the dots, the call, Handy, the mute.
    /// Without `motion` it reads quietly, announcing nothing.
    pub(super) fn read_sensors(
        &mut self,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
        mut motion: Option<&mut MotionScheduler>,
    ) -> bool {
        let activities = platform.sensors.in_use();
        let all: Vec<SensorUse> = activities.iter().map(sensor_use).collect();
        self.services.all_sensors = all.clone();

        // The dot shows only with its switch on; calls and Handy look at every app.
        let shown: Vec<SensorActivity> = if settings.privacy {
            activities
        } else {
            Vec::new()
        };
        let uses: Vec<SensorUse> = if settings.privacy {
            all.clone()
        } else {
            Vec::new()
        };
        let call = if settings.calls {
            Calls::current(&all).cloned()
        } else {
            None
        };
        let started = sensors_to_announce(
            &uses,
            &self.services.known_sensors,
            call.as_ref(),
            settings.dictation,
        );
        self.services.known_sensors = uses.iter().map(|u| (u.sensor, u.key.clone())).collect();
        self.notify.cam_active = shown.iter().any(|a| a.camera);
        self.notify.mic_active = shown.iter().any(|a| !a.camera);
        self.notify.sensor_activities = shown;
        if let Some(muted) = platform.sensors.try_get_microphone_mute() {
            self.notify.mic_muted = muted;
        }
        if settings.dictation && !platform.dictation.reports_listening() {
            self.notify.dictation_listening = all.iter().any(super::dictation::handy_records);
        }

        let before = self.notify.active_call.take();
        let call_changed =
            before.as_ref().map(|c| (&c.key, c.since)) != call.as_ref().map(|c| (&c.key, c.since));
        if call.is_none()
            && let Some(ended) = before.as_ref().filter(|_| call_changed && settings.calls)
            && let Some(motion) = motion.as_deref_mut()
        {
            let span = Timestamp::now().duration_since(ended.since);
            let elapsed = Duration::try_from(span).unwrap_or_default();
            self.notify
                .show_peek("Call ended", &format_elapsed(elapsed), 3.0, now_s, motion);
        }
        self.notify.active_call = call;
        if let Some(first) = started.first()
            && let Some(motion) = motion
        {
            let word = if first.sensor == Sensor::Camera {
                "camera"
            } else {
                "microphone"
            };
            self.notify.show_peek(
                &format!("{} is using the {word}", first.name),
                "",
                3.0,
                now_s,
                motion,
            );
        }
        self.update_call_pause(settings);
        true
    }

    /// Re-reads the sensors after the privacy or calls switch changed, without announcing them.
    pub(super) fn reset_known_sensors(&mut self, settings: &AppSettings) {
        self.services.known_sensors = if settings.privacy {
            self.services
                .all_sensors
                .iter()
                .map(|u| (u.sensor, u.key.clone()))
                .collect()
        } else {
            HashSet::new()
        };
        post(&self.services.q, &self.dispatcher, |p| p.sensors = true);
    }

    fn usb_arrived(
        &mut self,
        drive: RemovableDrive,
        settings: &AppSettings,
        sharing: &dyn SharingHooks,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        if !settings.usb_drives {
            return false;
        }
        self.notify.usb_drives.retain(|d| d.id != drive.id);
        self.notify.usb_drives.push(drive.clone());
        if !self.notify.is_task_active() && !sharing.has_active_share() && !self.dragging_files {
            self.show_task_with_buttons(
                &format!("{USB_TAG}{}", drive.id),
                &drive.name,
                &UsbDrives::describe(drive.total, drive.free),
                Some("Open"),
                Some("Eject"),
                Some(8.0),
                now_s,
                motion,
            );
            self.services.usb_shown = Some(drive.id);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn show_task_with_buttons(
        &mut self,
        tag: &str,
        title: &str,
        detail: &str,
        primary: Option<&str>,
        secondary: Option<&str>,
        seconds: Option<f64>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        self.notify.show_task_card(
            tag,
            title,
            detail,
            primary,
            secondary,
            None,
            None,
            None,
            None,
            Some(USB_GLYPH),
            seconds,
            now_s,
            motion,
            Arc::new(move |tag, idx| post(&q, &w, |p| p.task_buttons.push((tag, idx)))),
        );
    }

    fn on_service_card_button(
        &mut self,
        tag: &str,
        idx: usize,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let Some(id) = tag.strip_prefix(USB_TAG) else {
            return false;
        };
        let Some(drive) = self.notify.usb_drives.iter().find(|d| d.id == id).cloned() else {
            self.notify.hide_task_with_motion(now_s, motion);
            return true;
        };
        if idx == 0 {
            self.notify.hide_task_with_motion(now_s, motion);
            platform.shell.open(std::path::Path::new(&drive.root));
        } else {
            self.eject_drive(&drive.id, platform, now_s, motion);
        }
        true
    }

    /// `EjectAsync`: "Ejecting…", then "Safe to remove" or "Can't eject" with the reason.
    pub(super) fn eject_drive(
        &mut self,
        id: &str,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let Some(drive) = self.notify.usb_drives.iter().find(|d| d.id == id).cloned() else {
            return;
        };
        self.services.ejecting = Some(drive.id.clone());
        self.services.usb_shown = Some(drive.id.clone());
        self.show_task_with_buttons(
            &format!("{USB_TAG}{}", drive.id),
            &format!("Ejecting {}…", drive.name),
            "",
            None,
            None,
            None,
            now_s,
            motion,
        );
        let drives = Arc::clone(&platform.drives);
        let (q, w) = (Arc::clone(&self.services.q), Arc::clone(&self.dispatcher));
        self.off_ui(move || {
            let problem = drives.eject(&drive.id);
            post(&q, &w, |p| p.ejected.push((drive, problem)));
        });
    }

    fn show_usb_card(
        &mut self,
        drive: &RemovableDrive,
        problem: Option<String>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let (title, detail, seconds) = match problem {
            None => ("Safe to remove".to_string(), drive.name.clone(), 5.0),
            Some(why) => (format!("Can't eject {}", drive.name), why, 8.0),
        };
        self.notify.usb_eject_error = None;
        self.show_task_with_buttons(
            &format!("{USB_TAG}{}", drive.id),
            &title,
            &detail,
            None,
            None,
            Some(seconds),
            now_s,
            motion,
        );
        self.services.usb_shown = Some(drive.id.clone());
    }

    /// `PressMediaKey`: Holm's own volume steps and the player's keys.
    fn press_media_key(
        &mut self,
        key: MediaKey,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let audio = &platform.audio;
        match key {
            MediaKey::VolumeMute => audio.toggle_mute(),
            MediaKey::VolumeUp | MediaKey::VolumeDown => {
                let Some((level, muted)) = audio.try_get_volume() else {
                    return false;
                };
                if muted {
                    audio.set_mute(false);
                }
                audio.set_volume(MediaKeysMath::step(level, key == MediaKey::VolumeUp));
            }
            MediaKey::PlayPause => {
                self.media_eq.media.play_pause();
                return false;
            }
            MediaKey::NextTrack => {
                self.media_eq.media.next();
                return false;
            }
            MediaKey::PreviousTrack => {
                self.media_eq.media.previous();
                return false;
            }
            MediaKey::StopMedia => {
                self.media_eq.media.pause();
                return false;
            }
        }
        // The backend filters out changes made by Holm itself: show this one here.
        if self.notify.foreground_fullscreen {
            return false;
        }
        let Some((level, muted)) = audio.try_get_volume() else {
            return false;
        };
        self.notify.show_volume(level, muted, now_s, motion);
        true
    }

    /// `WatchFullscreen`: out of the way of a fullscreen app, the small pill over a maximized
    /// browser, and back on top of a window that covered it.
    #[allow(clippy::too_many_arguments)]
    fn watch_fullscreen(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) -> bool {
        self.services.next_foreground_s = now_s + FOREGROUND_EVERY_S;
        let Some(screen) = session
            .as_deref()
            .and_then(|s| NotchShape::chosen_screen(s, &state.settings))
        else {
            return false;
        };
        let b = screen.bounds_px;
        let front = platform.foreground.read(b.x, b.y, b.width, b.height);
        self.notify.front_app = front_messenger(&front.process_name);
        let was_fullscreen = self.notify.foreground_fullscreen;
        let was_browser = self.notify.foreground_browser;
        // As C#: only a maximized browser makes the notch small.
        self.notify.foreground_browser = front.maximized && Browsers::is(&front.process_name);
        let hidden_by_choice = self.hot_key.hidden_by_choice(&state.settings);
        if front.fullscreen != was_fullscreen {
            self.notify.foreground_fullscreen = front.fullscreen;
            if front.fullscreen {
                self.drag_candidate = false;
                self.drag_active = false;
                self.hovered = false;
                self.expanded_request = false;
                self.hot_key.shown_by_shortcut = false;
                self.notify.peek = None;
                self.notify.popup_message = None;
                self.apply_state(
                    engine, state, platform, sharing, session, dev_top, false, now_s,
                );
                if let Some(w) = session
                    .as_deref_mut()
                    .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
                {
                    w.set_visible(false);
                }
                return false;
            }
            if !hidden_by_choice && let Some(sess) = session.as_deref_mut() {
                if let Some(w) = sess.window_mut(SurfaceRole::OverlayNotch) {
                    w.set_visible(true);
                }
                self.shape.position_window(sess, &state.settings, dev_top);
                if let Some(w) = sess.window(SurfaceRole::OverlayNotch) {
                    platform.notch_window.make_overlay(w.native_window());
                }
            }
        }
        // Back above a window that covers it, but not while its menu is open (it would flicker).
        if !front.fullscreen
            && !hidden_by_choice
            && !self.context_menu.is_open
            && let Some(w) = session
                .as_deref()
                .and_then(|s| s.window(SurfaceRole::OverlayNotch))
        {
            platform.notch_window.keep_on_top(w.native_window());
        }
        let read = self.mark_front_read(state);
        read || self.notify.foreground_browser != was_browser
            || (was_fullscreen && !front.fullscreen && !hidden_by_choice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bt(address: &str, battery: i32, is_connected: bool) -> BluetoothDeviceState {
        BluetoothDeviceState {
            address: address.into(),
            name: format!("Dev {address}"),
            glyph: String::new(),
            battery,
            is_connected,
        }
    }

    #[test]
    fn power_says_charging_and_low_battery_only_at_its_steps() {
        let battery = |percent, on_ac| PowerState {
            has_battery: true,
            percent,
            on_ac,
            charging: on_ac,
        };
        assert_eq!(
            power_peek(battery(50, false), battery(50, true)),
            Some(("Charging", "50%".to_string()))
        );
        assert_eq!(
            power_peek(battery(21, false), battery(20, false)),
            Some(("Low battery", "20%".to_string()))
        );
        assert_eq!(power_peek(battery(22, false), battery(21, false)), None);
        assert_eq!(power_peek(battery(20, false), battery(20, false)), None);
        assert_eq!(
            power_peek(
                PowerState::default(),
                PowerState {
                    on_ac: true,
                    ..PowerState::default()
                }
            ),
            None
        );
    }

    #[test]
    fn bluetooth_names_a_new_device_before_a_low_one() {
        let before = [bt("a", 80, false), bt("b", 16, true)];
        let found = [bt("a", 80, true), bt("b", 15, true)];
        assert_eq!(
            bluetooth_peek(&before, &found),
            Some(("Dev a".into(), "80%".into()))
        );
        let found = [bt("a", 80, false), bt("b", 15, true)];
        assert_eq!(
            bluetooth_peek(&before, &found),
            Some(("Dev b".into(), "15%".into()))
        );
        assert_eq!(bluetooth_peek(&found, &found), None);
    }

    #[test]
    fn the_minute_tick_lands_just_after_the_minute() {
        assert!((seconds_to_minute(0, 0) - 60.05).abs() < 1e-9);
        assert!((seconds_to_minute(59, 500_000_000) - 0.55).abs() < 1e-9);
        let next = until_next_minute();
        assert!(next > 0.0 && next <= 60.05);
    }

    #[test]
    fn badge_logos_count_apps_not_messages() {
        let apps = ["WhatsApp", "whatsapp", "Discord"];
        assert_eq!(badge_logo_count(apps.into_iter(), false, true, false), 2);
        assert_eq!(badge_logo_count(apps.into_iter(), false, true, true), 3);
        assert_eq!(badge_logo_count(apps.into_iter(), false, false, true), 1);
        assert_eq!(badge_logo_count(apps.into_iter(), true, true, true), 0);
    }

    #[test]
    fn sensors_announce_new_apps_but_not_the_call_or_handy() {
        let at = Timestamp::UNIX_EPOCH;
        let zoom = SensorUse::new(Sensor::Microphone, "Zoom", "zoom.exe", at);
        let cam = SensorUse::new(Sensor::Camera, "Zoom", "zoom.exe", at);
        let handy = SensorUse::new(Sensor::Microphone, "Handy", "handy", at);
        let uses = [zoom.clone(), cam.clone(), handy.clone()];
        let known = HashSet::new();
        let started = sensors_to_announce(&uses, &known, Some(&zoom), true);
        assert_eq!(started, vec![cam.clone()]);
        let started = sensors_to_announce(&uses, &known, None, false);
        assert_eq!(started.len(), 3);
        let known: HashSet<_> = uses.iter().map(|u| (u.sensor, u.key.clone())).collect();
        assert!(sensors_to_announce(&uses, &known, None, false).is_empty());
    }
}

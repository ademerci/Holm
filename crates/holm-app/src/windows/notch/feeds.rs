//! What the notch looks up now and then rather than being told: the weather
//! (`NotchWindow.Weather.cs`), a VPN (`Vpn.cs`), the system drive's free space (`DiskSpace.cs`),
//! Focumon (`Focumon.cs`), and handing memory back while it rests (`Settings.cs` `_trimTimer`).
//!
//! As in [`super::services`], nothing here blocks the UI thread: lookups run on the runtime and
//! post their answer for the next frame ([`NotchWindow::step_feeds`]).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::settings::AppSettings;
use holm_core::system::{
    DiskSpace, FocumonLink, FocumonPhase, FocumonStatus, VpnNames, Weather, WeatherNow,
    WeatherPlace,
};
use holm_platform::{ApproximateLocation, PlatformServices, Subscription, UiDispatcher};
use holm_ui::{Look, MotionScheduler, SurfaceRole, UiEngine};
use jiff::{SignedDuration, Timestamp};

use super::{NotchCommand, NotchWindow};
use crate::host::HostSession;
use crate::state::{AppState, NotchState, SharingHooks, timers};

const DRIVE_GLYPH: char = '\u{EDA2}';
const DISK_TAG: &str = "disk-space";
/// `DiskSpace.cs`: a little after start (and after a download or waking), then hourly.
const DISK_SOON_S: f64 = 10.0;
const DISK_EVERY_S: f64 = 3600.0;
/// `Vpn.cs`: connecting changes the addresses several times in a row; look once it settled.
const VPN_SETTLE_S: f64 = 1.5;
/// shortcut: no address-change event in holm-platform (C# `NetworkAddressChanged`), so the VPN is
/// also looked for every 20 s; add one to `ConnectivityPlatform` if this shows in the footprint.
const VPN_EVERY_S: f64 = 20.0;
/// Weather hours old is no weather to show.
const WEATHER_STALE: SignedDuration = SignedDuration::from_hours(3);
/// A failed lookup tries again in five minutes, not at once.
const WEATHER_RETRY: SignedDuration = SignedDuration::from_mins(5);
/// Memory goes back to Windows only after a minute's rest: trimmed after a few seconds (C#
/// waits 5 to 6), the next hover faulted every page straight back in.
pub const MEMORY_REST_S: f64 = 60.0;

/// The coordinates asked about and the answer (`Err` when the lookup failed).
type WeatherAnswer = ((f64, f64), Result<Option<WeatherNow>, ()>);

#[derive(Default)]
struct FeedPending {
    weather: Option<WeatherAnswer>,
    location: Option<Option<ApproximateLocation>>,
    /// The name typed and the place found (`Err` when the service couldn't be reached).
    place: Option<(String, Result<Option<WeatherPlace>, ()>)>,
    vpn: Option<Option<String>>,
    disk: Option<(i64, i64)>,
    focumon: Option<Option<FocumonStatus>>,
    /// The monster's picture, downloaded: its address and the image.
    sprite: Option<(String, crate::image_security::DecodedImage)>,
    network_changed: bool,
    woke: bool,
    task_buttons: Vec<(String, usize)>,
}

type FeedSlot = Arc<Mutex<FeedPending>>;

fn post(q: &FeedSlot, wake: &Arc<dyn UiDispatcher>, f: impl FnOnce(&mut FeedPending)) {
    f(&mut q.lock().unwrap_or_else(|e| e.into_inner()));
    wake.post(Box::new(|| {}));
}

pub struct FeedsState {
    q: FeedSlot,
    _subs: Vec<Subscription>,
    started: bool,
    weather_fetching: bool,
    /// The place the shown weather is for: another place asks again at once.
    weather_for: Option<(f64, f64)>,
    location_attempted: bool,
    locating: bool,
    searching_place: bool,
    vpn_scanning: bool,
    vpn_known: bool,
    vpn_check_at_s: Option<f64>,
    disk_check_at_s: Option<f64>,
    downloads_seen: usize,
    focumon: Option<FocumonLink>,
    focumon_on: bool,
    next_focumon_s: f64,
    /// The monster picture asked for last (`_spriteUrl`).
    sprite_url: Option<String>,
    was_open: bool,
    was_playing: bool,
}

impl FeedsState {
    pub fn new(platform: &PlatformServices, dispatcher: &Arc<dyn UiDispatcher>) -> Self {
        let q: FeedSlot = Arc::new(Mutex::new(FeedPending::default()));
        let mut subs = Vec::new();
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.connectivity.subscribe_changed(Arc::new(move |_online| {
                post(&q, &w, |p| p.network_changed = true);
            })));
        }
        {
            let (q, w) = (Arc::clone(&q), Arc::clone(dispatcher));
            subs.push(platform.power.subscribe_sleeping(Arc::new(move |going| {
                if !going {
                    post(&q, &w, |p| p.woke = true);
                }
            })));
        }
        Self {
            q,
            _subs: subs,
            started: false,
            weather_fetching: false,
            weather_for: None,
            location_attempted: false,
            locating: false,
            searching_place: false,
            vpn_scanning: false,
            vpn_known: false,
            vpn_check_at_s: None,
            disk_check_at_s: None,
            downloads_seen: 0,
            focumon: None,
            focumon_on: false,
            next_focumon_s: 0.0,
            sprite_url: None,
            was_open: false,
            was_playing: false,
        }
    }
}

impl Drop for FeedsState {
    fn drop(&mut self) {
        if let Some(link) = self.focumon.take() {
            link.stop();
        }
    }
}

/// `Weather.Due` plus the place: another place is asked about at once.
pub fn weather_due(
    last: Option<Timestamp>,
    shown_for: Option<(f64, f64)>,
    place: (f64, f64),
    now: Timestamp,
) -> bool {
    shown_for != Some(place) || Weather::due(last, now)
}

/// When a failed lookup counts as asked: five minutes before the next try.
pub fn weather_failed_at(now: Timestamp) -> Timestamp {
    now - Weather::EVERY + WEATHER_RETRY
}

/// `HasFocumon`: a live focus or break, not a stale one.
/// The monster's picture, from Focumon's own server only, at most 512 KB (`LoadSpriteAsync`);
/// a failure leaves the first letter.
async fn load_sprite(url: &str) -> Option<crate::image_security::DecodedImage> {
    const MAX_SPRITE_BYTES: usize = 512 * 1024;
    let safe = holm_core::system::focumon::Focumon::safe_image(Some(url))?;
    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(Arc::new(holm_core::security::SafeDnsResolver::new(false)))
        .build()
        .ok()?;
    let mut response = client.get(&safe).send().await.ok()?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > MAX_SPRITE_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_SPRITE_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let img = crate::image_security::ImageSecurity::decode_scaled(&bytes, 1024, 1024 * 1024, Some(96));
    if img.is_none() {
        holm_core::diag::Diag::log("Focumon picture: unreadable");
    }
    img
}

pub fn focumon_live(status: Option<&FocumonStatus>, now: Timestamp) -> bool {
    status.is_some_and(|s| {
        !s.is_stale(now) && matches!(s.phase, FocumonPhase::Focus | FocumonPhase::Break)
    })
}

/// `ScanVpn`: the VPN's name, or on Linux any tunnel.
fn scan_vpn() -> Option<String> {
    let (_, adapters) =
        crate::windows::settings::social_shell::probe_network_details_and_adapters(None);
    VpnNames::find(&adapters).or_else(|| {
        if cfg!(windows) {
            None
        } else {
            VpnNames::unix_tunnel(&adapters)
        }
    })
}

impl NotchWindow {
    /// Weather, VPN, disk space, Focumon and memory, each as its switch says. True when the
    /// notch must be laid out again.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_feeds(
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
        let mut dirty = false;
        if !std::mem::replace(&mut self.feeds.started, true) {
            // Not right at start-up, while everything else reports in.
            self.feeds.disk_check_at_s = Some(now_s + DISK_SOON_S);
            self.feeds.vpn_check_at_s = Some(now_s);
            self.feeds.downloads_seen = self.notify.finished_downloads.len();
            engine
                .motion
                .set_timer(timers::TIMER_TRIM_MEM, MEMORY_REST_S, false, now_s);
        }
        let p = std::mem::take(&mut *self.feeds.q.lock().unwrap_or_else(|e| e.into_inner()));
        let now = Timestamp::now();

        if p.network_changed {
            self.feeds.vpn_check_at_s = Some(now_s + VPN_SETTLE_S);
        }
        if p.woke {
            // Anything that changed while asleep: the drive, the network, the weather if due.
            // Reminders due meanwhile are the tools' to check (`CheckReminders`).
            self.feeds.disk_check_at_s = Some(now_s + DISK_SOON_S);
            self.feeds.vpn_check_at_s = Some(now_s + VPN_SETTLE_S);
        }
        let finished = self.notify.finished_downloads.len();
        if finished != std::mem::replace(&mut self.feeds.downloads_seen, finished) {
            self.feeds.disk_check_at_s = Some(now_s + DISK_SOON_S);
        }

        dirty |= self.step_weather(state, platform, p.weather, p.location, now);
        if let Some((name, found)) = p.place
            && let Some(place) = self.on_place_found(engine, &name, found)
        {
            self.apply_weather_place(state, place);
            self.end_choosing_place(engine, state, platform, sharing, session, dev_top, true, now_s);
            dirty = true;
        }
        dirty |= self.step_vpn(&state.settings, p.vpn, now_s, &mut engine.motion);
        dirty |= self.step_disk(state, platform, p.disk, now_s, &mut engine.motion);
        for (tag, idx) in p.task_buttons {
            if tag == DISK_TAG {
                self.notify.hide_task_with_motion(now_s, &mut engine.motion);
                if idx == 0 {
                    platform.shell.open_storage();
                }
                dirty = true;
            }
        }
        dirty |= self.step_focumon(engine, &state.settings, &state.look, p.focumon, now, now_s);
        if let Some((url, img)) = p.sprite.filter(|(url, _)| self.feeds.sprite_url.as_deref() == Some(url.as_str())) {
            let id = holm_ui::TextureId(0x464F_4355_0000_0001);
            engine.textures.insert_rgba_premul(id, img.width, img.height, img.rgba_premul);
            self.home.focumon_sprite = Some((url, id));
            self.feeds.next_focumon_s = 0.0;
            dirty = true;
        }
        self.step_memory(engine, state, now_s);
        dirty
    }

    fn step_weather(
        &mut self,
        state: &mut AppState,
        platform: &PlatformServices,
        answer: Option<WeatherAnswer>,
        location: Option<Option<ApproximateLocation>>,
        now: Timestamp,
    ) -> bool {
        let settings = &mut state.settings;
        let place = settings.weather_latitude.zip(settings.weather_longitude);
        let mut dirty = false;

        if let Some(found) = location {
            self.feeds.locating = false;
            if let Some(found) = found.filter(|_| {
                settings.weather
                    && settings.weather_auto_location
                    && !self.home.choosing_place
                    && place.is_none()
            }) {
                settings.weather_place = Some(found.label);
                settings.weather_latitude = Some(found.latitude);
                settings.weather_longitude = Some(found.longitude);
                self.pending_commands.push(NotchCommand::SaveSettings);
            }
            dirty = true;
        }
        if let Some((asked, result)) = answer {
            self.feeds.weather_fetching = false;
            // Another place meanwhile: this answer is for nothing shown.
            if Some(asked) == place {
                match result {
                    Ok(found) => {
                        self.home.weather_at = Some(now);
                        self.feeds.weather_for = Some(asked);
                        if found.is_some() {
                            self.home.weather = found;
                        }
                    }
                    Err(()) => self.home.weather_at = Some(weather_failed_at(now)),
                }
                if self
                    .home
                    .weather_at
                    .is_some_and(|at| at.duration_until(now) > WEATHER_STALE)
                {
                    self.home.weather = None;
                }
                dirty = true;
            }
        }

        if !settings.weather {
            return dirty;
        }
        let Some(place) = place else {
            if settings.weather_auto_location
                && platform.location.is_supported()
                && !self.feeds.location_attempted
                && !self.feeds.locating
                && !self.home.choosing_place
                && let Some(rt) = self.runtime_handle.as_ref()
            {
                self.feeds.location_attempted = true;
                self.feeds.locating = true;
                dirty = true;
                let location = Arc::clone(&platform.location);
                let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
                rt.spawn(async move {
                    let found =
                        tokio::time::timeout(Duration::from_secs(12), location.try_get_approximate_async())
                            .await
                            .ok()
                            .flatten();
                    post(&q, &w, |p| p.location = Some(found));
                });
            }
            return dirty;
        };
        if self.feeds.weather_for.is_some_and(|f| f != place) {
            // A new place: its weather, not the old one's.
            self.home.weather = None;
            self.home.weather_at = None;
            self.feeds.weather_for = None;
            dirty = true;
        }
        if !self.feeds.weather_fetching
            && weather_due(self.home.weather_at, self.feeds.weather_for, place, now)
            && let Some(rt) = self.runtime_handle.as_ref()
        {
            self.feeds.weather_fetching = true;
            dirty = true;
            let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
            rt.spawn(async move {
                let result = tokio::time::timeout(
                    Duration::from_secs(20),
                    Weather::now_async(place.0, place.1),
                )
                .await
                .map_err(|_| ())
                .and_then(|r| r.map_err(|_| ()));
                post(&q, &w, |p| p.weather = Some((place, result)));
            });
        }
        dirty
    }

    /// What the lookup is doing, for the line shown while there is no weather.
    pub(super) fn weather_status(&self) -> super::home::WeatherStatus {
        super::home::WeatherStatus {
            locating: self.feeds.locating,
            location_attempted: self.feeds.location_attempted,
            fetching: self.feeds.weather_fetching,
        }
    }

    /// "Use approximate location": ask where this computer is once more.
    pub(super) fn feeds_locate_again(&mut self) {
        self.feeds.location_attempted = false;
        self.feeds.weather_for = None;
    }

    /// A place chosen: its weather from now on, asked for at once (`ApplyPlace`).
    pub(super) fn apply_weather_place(&mut self, state: &mut AppState, place: WeatherPlace) {
        state.settings.weather_place = Some(place.label);
        state.settings.weather_latitude = Some(place.latitude);
        state.settings.weather_longitude = Some(place.longitude);
        self.pending_commands.push(NotchCommand::SaveSettings);
    }

    /// Enter in the place field: the highlighted or first suggestion, or else a search
    /// (`SearchPlaceAsync`). `None` leaves the field open: a name alone, without where it is,
    /// can't be asked about.
    pub(super) fn submit_weather_place(&mut self, engine: &mut UiEngine, text: &str) -> Option<WeatherPlace> {
        let suggest = &self.home.weather_suggest;
        if let Some(place) = suggest
            .highlighted_place()
            .or_else(|| suggest.suggestions.first().cloned())
        {
            return Some(place);
        }
        let name = text.trim().to_string();
        if name.is_empty() || self.feeds.searching_place {
            return None;
        }
        let rt = self.runtime_handle.as_ref()?;
        self.feeds.searching_place = true;
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            surf.scene
                .set_text(self.home.weather_hint, format!("Looking for {name}…"));
        }
        let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
        rt.spawn(async move {
            let found = tokio::time::timeout(Duration::from_secs(20), Weather::find_async(&name))
                .await
                .map_err(|_| ())
                .and_then(|r| r.map_err(|_| ()));
            post(&q, &w, |p| p.place = Some((name, found)));
        });
        None
    }

    fn on_place_found(
        &mut self,
        engine: &mut UiEngine,
        name: &str,
        found: Result<Option<WeatherPlace>, ()>,
    ) -> Option<WeatherPlace> {
        self.feeds.searching_place = false;
        // Esc or closing meanwhile: save nothing.
        if !self.home.choosing_place {
            return None;
        }
        let hint = match found {
            Ok(Some(place)) => return Some(place),
            Ok(None) => format!(
                "No place called “{name}” – check the spelling or try a larger town nearby"
            ),
            Err(()) => "Can't reach the weather service – try again".to_string(),
        };
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            surf.scene.set_text(self.home.weather_hint, hint);
        }
        None
    }

    /// `CheckVpn`: the lock in the notch, and a word when it comes or goes.
    fn step_vpn(
        &mut self,
        settings: &AppSettings,
        found: Option<Option<String>>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let mut dirty = false;
        if let Some(now) = found {
            self.feeds.vpn_scanning = false;
            let now = now.filter(|_| settings.vpn);
            let announce = std::mem::replace(&mut self.feeds.vpn_known, true);
            if now != self.home.vpn_name {
                if announce {
                    match now.as_deref() {
                        Some(name) => self.notify.show_peek(
                            "VPN connected",
                            if name == "VPN" { "" } else { name },
                            3.0,
                            now_s,
                            motion,
                        ),
                        None => self.notify.show_peek(
                            "VPN disconnected",
                            "",
                            3.0,
                            now_s,
                            motion,
                        ),
                    }
                }
                self.notify.active_vpns = now.iter().cloned().collect();
                self.home.vpn_name = now;
                dirty = true;
            }
        }
        if !settings.vpn {
            if self.home.vpn_name.take().is_some() {
                self.notify.active_vpns.clear();
                dirty = true;
            }
            self.feeds.vpn_known = false;
            return dirty;
        }
        if self.feeds.vpn_check_at_s.is_some_and(|at| now_s >= at) && !self.feeds.vpn_scanning {
            self.feeds.vpn_check_at_s = Some(now_s + VPN_EVERY_S);
            self.feeds.vpn_scanning = true;
            let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
            let job = move || {
                let found = scan_vpn();
                post(&q, &w, |p| p.vpn = Some(found));
            };
            match self.runtime_handle.as_ref() {
                Some(rt) => drop(rt.spawn_blocking(job)),
                None => job(),
            }
        }
        dirty
    }

    /// `CheckDiskSpace`: a card when the system drive runs low, once per low spell.
    fn step_disk(
        &mut self,
        state: &mut AppState,
        platform: &PlatformServices,
        found: Option<(i64, i64)>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let settings = &mut state.settings;
        if !settings.disk_warning {
            self.notify.low_disk_gb = None;
            return false;
        }
        let mut dirty = false;
        if let Some((free, total)) = found {
            self.notify.update_disk_space(free, total, settings);
            dirty = true;
            if DiskSpace::is_low(free, total) && !settings.disk_warned && self.notify.is_task_active() {
                // Something else is on show: ask again shortly rather than push it away.
                self.feeds.disk_check_at_s = Some(now_s + DISK_SOON_S);
            } else {
                let mut warned = settings.disk_warned;
                let warn = DiskSpace::should_warn(free, total, &mut warned);
                if warned != settings.disk_warned {
                    settings.disk_warned = warned;
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                if warn {
                    let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
                    self.notify.show_task_card(
                        DISK_TAG,
                        "Your drive is almost full",
                        &DiskSpace::describe(free, total),
                        Some("Clean up"),
                        Some("OK"),
                        None,
                        None,
                        None,
                        None,
                        Some(DRIVE_GLYPH),
                        Some(20.0),
                        now_s,
                        motion,
                        Arc::new(move |tag, idx| post(&q, &w, |p| p.task_buttons.push((tag, idx)))),
                    );
                }
            }
        }
        let due = self.feeds.disk_check_at_s.is_none_or(|at| now_s >= at);
        if due {
            self.feeds.disk_check_at_s = Some(now_s + DISK_EVERY_S);
            let root = platform.shell.system_drive();
            let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
            let job = move || {
                if let Some(space) = super::disk::space(std::path::Path::new(&root)) {
                    post(&q, &w, |p| p.disk = Some(space));
                }
            };
            match self.runtime_handle.as_ref() {
                Some(rt) => drop(rt.spawn_blocking(job)),
                None => job(),
            }
        }
        dirty
    }

    /// `StartFocumon` / `OnFocumon` / `RefreshFocumon`.
    fn step_focumon(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        look: &Look,
        status: Option<Option<FocumonStatus>>,
        now: Timestamp,
        now_s: f64,
    ) -> bool {
        let mut dirty = false;
        if settings.focumon != self.feeds.focumon_on {
            self.feeds.focumon_on = settings.focumon;
            if let Some(link) = self.feeds.focumon.take() {
                link.stop();
            }
            dirty |= self.home.focumon.take().is_some();
            if settings.focumon
                && let Some(link) = self.runtime_handle.as_ref().and_then(|rt| {
                    let _enter = rt.enter();
                    FocumonLink::try_start(FocumonLink::DEFAULT_PORT)
                })
            {
                let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
                link.on_updated(move |s| post(&q, &w, |p| p.focumon = Some(Some(s))));
                let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
                link.on_gone(move || post(&q, &w, |p| p.focumon = Some(None)));
                self.feeds.focumon = Some(link);
            }
        }
        if let Some(status) = status.filter(|_| settings.focumon) {
            let url = status.as_ref().and_then(|s| s.image_url.clone());
            if url != self.feeds.sprite_url {
                self.feeds.sprite_url = url.clone();
                self.home.focumon_sprite = None;
                if let (Some(url), Some(rt)) = (url, self.runtime_handle.as_ref()) {
                    let (q, w) = (Arc::clone(&self.feeds.q), Arc::clone(&self.dispatcher));
                    rt.spawn(async move {
                        if let Some(img) = load_sprite(&url).await {
                            post(&q, &w, |p| p.sprite = Some((url, img)));
                        }
                    });
                }
            }
            self.home.focumon = status;
            dirty = true;
        }
        // An idle Focumon still shows its chip in the open notch; only a silent one goes.
        if self.home.focumon.as_ref().is_some_and(|f| f.is_stale(now)) {
            self.home.focumon = None;
            dirty = true;
        }
        // The time, every half second while live.
        if (dirty || (self.home.focumon.is_some() && now_s >= self.feeds.next_focumon_s))
            && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
        {
            self.feeds.next_focumon_s = now_s + 0.5;
            self.home.update_focumon_ui(
                &mut surf.scene,
                look,
                self.media_eq.compact_focumon,
                self.media_eq.compact_focumon_time,
                self.media_eq.compact_focumon_fallback_text,
                self.media_eq.compact_focumon_img,
                self.media_eq.compact_focumon_candle,
                now,
            );
        }
        dirty
    }

    /// Hands memory back a while after the notch rests: closed, or the music stopped.
    fn step_memory(&mut self, engine: &mut UiEngine, state: &AppState, now_s: f64) {
        let open = self.expanded_request || state.notch_state == NotchState::Expanded;
        let playing = self.media_eq.info.as_ref().is_some_and(|i| i.is_playing);
        let was_open = std::mem::replace(&mut self.feeds.was_open, open);
        let was_playing = std::mem::replace(&mut self.feeds.was_playing, playing);
        if open && !was_open {
            engine.motion.set_timer_enabled(timers::TIMER_TRIM_MEM, false, now_s);
        } else if (was_open && !open) || (was_playing && !playing && !self.hovered) {
            engine
                .motion
                .set_timer(timers::TIMER_TRIM_MEM, MEMORY_REST_S, true, now_s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_is_asked_again_for_a_new_place_or_after_half_an_hour() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let here = (47.37, 8.54);
        let just_now = Some(now - SignedDuration::from_mins(1));
        assert!(!weather_due(just_now, Some(here), here, now));
        assert!(weather_due(just_now, Some((46.9, 7.4)), here, now));
        assert!(weather_due(just_now, None, here, now));
        assert!(weather_due(Some(now - SignedDuration::from_mins(31)), Some(here), here, now));
        // A failure waits five minutes.
        let failed = Some(weather_failed_at(now));
        assert!(!weather_due(failed, Some(here), here, now + SignedDuration::from_mins(4)));
        assert!(weather_due(failed, Some(here), here, now + SignedDuration::from_mins(5)));
    }

    #[test]
    fn focumon_shows_only_a_live_focus_or_break() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let status = |phase, received| FocumonStatus {
            monster: "Mochi".into(),
            image_url: None,
            phase,
            counts_down: true,
            anchor: now,
            received,
        };
        assert!(focumon_live(Some(&status(FocumonPhase::Focus, now)), now));
        assert!(focumon_live(Some(&status(FocumonPhase::Break, now)), now));
        assert!(!focumon_live(Some(&status(FocumonPhase::Idle, now)), now));
        let old = now - SignedDuration::from_mins(10);
        assert!(!focumon_live(Some(&status(FocumonPhase::Focus, old)), now));
        assert!(!focumon_live(None, now));
    }
}

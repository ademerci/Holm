//! `NotchWindow` master controller (`Holm.App/NotchWindow.cs`) integrating shape,
//! springs/motion, all 15 state views, Home, Media+EQ, Tools, AI wings, Verity,
//! Notification center, and Context menu.

pub mod ai_launcher;
pub mod ai_usage;
pub mod ai_wings;
pub mod calculator;
pub mod call;
mod clipboard_wipe;
pub mod context_menu;
pub mod dictation;
pub mod home;
pub mod hot_key;
pub mod language;
pub mod lyrics;
pub mod media_eq;
pub mod motion;
pub mod pointer;
pub mod feeds;
pub mod disk;
pub mod menu_choices;
pub mod messenger_logos;
pub mod notify_center;
pub mod reminders;
mod screenshots;
pub mod search;
pub mod services;
pub mod shape;
pub mod timer;
pub mod tools;
pub mod totp;
pub mod updates;
pub mod verity;
pub mod views;
pub mod weather;
pub mod winter;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use holm_core::diag::Diag;
use holm_core::layout::{BigClock, NotchPlacement};
use holm_core::settings::AppSettings;
use holm_core::sharing::FriendActivity;
use holm_core::system::ai_usage::AiTool;
use holm_core::tools::SleepTimer;
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::countdown::Countdown;
use holm_core::totp::{TotpEntry, TotpStore};
use holm_platform::{ClipPrivacy, NotificationAccess, PlatformServices, Subscription, UiDispatcher};
use holm_ui::{
    Color32, KeyCode, MotionStepResult, NotchShapeTarget, PointerButton, SurfaceRole, UiEngine,
};
use jiff::{SignedDuration, Timestamp};

use crate::host::{DragOutcome, HostBackendKind, HostEvent, HostSession, ScreenMonitorInfo};
use crate::state::{
    ActiveTool, AppState, NotchState, ResolvedNotchShape, SharingHooks, SocialCommand,
    StateInputs, resolve_notch_state, timers,
};
use self::ai_wings::AiWingsController;
use self::calculator::CalculatorExtraAction;
use self::context_menu::{MenuCommand, NotchContextMenu};
use self::home::{HomeController, HomeEvent};
use self::hot_key::{HotKeyController, HotKeyToggleAction};
use self::media_eq::MediaEqController;
use self::motion::NotchMotion;
use self::notify_center::{NotifyAction, NotifyCenterController};
use self::search::{SearchAction, SearchSubmitOutcome};
use self::shape::NotchShape;
use self::tools::{ToolAction, ToolsController};
use self::totp::{TOTP_GLYPH, TotpAction};
use self::verity::VerityController;
use self::views::{ViewAction, ViewsController};
use self::winter::WinterController;

/// High-level commands emitted by `NotchWindow` for `WindowRegistry` to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotchCommand {
    OpenHubPage(String),
    OpenColorPicker,
    SaveSettings,
    OpenUpdater,
    ShowAchievementsHeldBack,
    Quit,
}

/// Top 8px drag strip height and 4px activation threshold (`NotchWindow.cs`).
pub const DRAG_STRIP_HEIGHT: f64 = 8.0;
pub const DRAG_THRESHOLD_PX: f64 = 4.0;

/// Full Rust `NotchWindow` controller.
pub struct NotchWindow {
    pub shape: NotchShape,
    pub motion: NotchMotion,
    pub home: HomeController,
    pub media_eq: MediaEqController,
    pub tools: ToolsController,
    pub ai_wings: AiWingsController,
    pub verity: VerityController,
    pub notify: NotifyCenterController,
    pub context_menu: NotchContextMenu,
    pub views: ViewsController,
    pub winter: WinterController,
    pub hot_key: HotKeyController,
    pub achievements: Arc<Mutex<AchievementBook>>,
    pub held_achievements: Vec<SocialCommand>,

    pub monitors: Vec<ScreenMonitorInfo>,
    pub hovered: bool,
    /// The pointer left the island while still in the window; its later window leave is not news.
    left_island_by_move: bool,
    pub dragging_files: bool,
    pub popups_muted: bool,
    shots: screenshots::Screenshots,
    pub expanded_request: bool,
    pub last_resolved: ResolvedNotchShape,

    // Top-8px notch repositioning drag state
    pub drag_candidate: bool,
    pub drag_active: bool,
    drag_start_x: f64,
    drag_start_y: f64,
    drag_start_pos: f64,
    drag_before_pos: Option<f64>,

    // Live platform/hover state
    last_pointer: [f32; 2],
    last_settings_scale: (f64, f64),
    pending_commands: Vec<NotchCommand>,
    dispatcher: Arc<dyn UiDispatcher>,
    pending_ocr_result: OcrResultSlot,
    runtime_handle: Option<tokio::runtime::Handle>,
    pointer_pressed: bool,
    pending_sleep_events: Arc<Mutex<Vec<bool>>>,
    _sleep_sub: Subscription,
    /// Set by the platform when a click lands outside Holm while the notch is open.
    clicked_elsewhere: Arc<std::sync::atomic::AtomicBool>,
    _click_away_sub: Subscription,
    pending_conn_events: Arc<Mutex<Vec<bool>>>,
    _conn_sub: Subscription,
    pending_hotkey_events: Arc<Mutex<usize>>,
    _hotkey_sub: Subscription,
    pending_totp_offer: Option<Vec<TotpEntry>>,
    dictation: dictation::DictationState,
    pub updates: updates::NotchUpdates,
    services: services::ServicesState,
    feeds: feeds::FeedsState,
    services_started: bool,
    pub selftest_mode: bool,
    pub screen_width_override: Option<f64>,
    last_activity_key: Option<(String, String, Option<String>)>,
    last_activity_since_s: i64,
    call_pause_sync_seq: Option<u64>,
}

type OcrResultSlot = Arc<Mutex<Option<(PathBuf, Option<String>)>>>;

impl NotchWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        dispatcher: Arc<dyn UiDispatcher>,
        sharing: &mut dyn SharingHooks,
        mut session: Option<&mut dyn HostSession>,
        backend_kind: HostBackendKind,
        render_scale: f64,
        selftest_mode: bool,
        now_s: f64,
    ) -> Self {
        let monitors = session
            .as_deref()
            .map(|s| s.monitors())
            .unwrap_or_default();

        let (shape, home, media_eq, tools, ai_wings, verity, mut notify, mut views) = {
            let surf = engine
                .surfaces
                .get_mut(&SurfaceRole::OverlayNotch)
                .expect("OverlayNotch surface must exist before NotchWindow::new");
            let scene = &mut surf.scene;
            let shape = NotchShape::build(scene, &state.look, backend_kind, render_scale);
            let mut home =
                HomeController::build(scene, shape.nodes.island_content, &state.look, &state.settings);
            let media_eq = MediaEqController::build(
                scene,
                platform,
                Arc::clone(&dispatcher),
                shape.nodes.island_content,
                home.main_section,
                home.tool_row_right,
                &state.look,
                now_s,
            );
            let mut tools = ToolsController::build(
                scene,
                home.tool_bar_host,
                home.tool_row_instrument_slot,
                home.tool_page_host,
                &state.look,
                &state.settings,
            );
            tools.init_totp(
                scene,
                &state.look,
                Diag::folder(),
                Arc::clone(&platform.identity),
            );
            let ai_wings = AiWingsController::build(
                scene,
                shape.nodes.island_content,
                tools.ai_page,
                home.sound_panel,
                &state.look,
            );
            let verity = VerityController::build(
                scene,
                &state.look,
                &state.settings,
                home.idle_right,
                media_eq.compact_right_stack,
                home.tool_row_top,
                media_eq.media_head,
                now_s,
            );
            let mut notify = NotifyCenterController::new();
            notify.inbox.start_watching(Timestamp::now());
            notify.build_views(
                scene,
                shape.nodes.island_content,
                home.live_section,
                &state.look,
            );
            let mut views = ViewsController::new();
            views.build(
                scene,
                &mut engine.textures,
                shape.nodes.island_content,
                &state.look,
                &mut home,
                sharing,
            );
            (shape, home, media_eq, tools, ai_wings, verity, notify, views)
        };
        let _ = &mut views;

        let motion = NotchMotion::new();
        motion.init_scheduler(&mut engine.motion, now_s);
        engine.motion.set_timer(timers::TIMER_LIVE_500MS, 0.5, false, now_s);
        engine.motion.set_timer(timers::TIMER_MINUTE, services::until_next_minute(), true, now_s);
        // The first look waits until start-up is over (`StartAiUsage`).
        engine.motion.set_timer(timers::TIMER_AI_REFRESH, 8.0, true, now_s);
        engine.motion.set_timer(timers::TIMER_VERITY_CALM, 1.0, false, now_s);
        engine.motion.set_timer(timers::TIMER_GIF_40MS, 0.040, false, now_s);
        engine.motion.set_timer(timers::TIMER_AI_SPIN_33MS, 1.0 / 30.0, false, now_s);

        let initial = resolve_notch_state(&state.inputs);

        let dictation = dictation::DictationState::new(platform, &dispatcher);
        let services = services::ServicesState::new(platform, &dispatcher);
        let feeds = feeds::FeedsState::new(platform, &dispatcher);
        let pending_sleep_events = Arc::new(Mutex::new(Vec::new()));
        let sleep_sub = {
            let q = Arc::clone(&pending_sleep_events);
            let disp = Arc::clone(&dispatcher);
            platform.power.subscribe_sleeping(Arc::new(move |going| {
                q.lock().unwrap_or_else(|e| e.into_inner()).push(going);
                disp.post(Box::new(|| {}));
            }))
        };
        let clicked_elsewhere = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let click_away_sub = {
            let flag = Arc::clone(&clicked_elsewhere);
            let disp = Arc::clone(&dispatcher);
            platform.click_away.subscribe_clicked_elsewhere(Arc::new(move || {
                flag.store(true, std::sync::atomic::Ordering::Release);
                disp.post(Box::new(|| {}));
            }))
        };
        let pending_conn_events = Arc::new(Mutex::new(Vec::new()));
        let conn_sub = {
            let q = Arc::clone(&pending_conn_events);
            let disp = Arc::clone(&dispatcher);
            platform.connectivity.subscribe_changed(Arc::new(move |online| {
                q.lock().unwrap_or_else(|e| e.into_inner()).push(online);
                disp.post(Box::new(|| {}));
            }))
        };

        let pending_hotkey_events = Arc::new(Mutex::new(0usize));
        let hotkey_sub = {
            let q = Arc::clone(&pending_hotkey_events);
            let disp = Arc::clone(&dispatcher);
            platform.hot_key.subscribe_pressed(Arc::new(move || {
                *q.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                disp.post(Box::new(|| {}));
            }))
        };
        let mut hot_key = HotKeyController::default();
        if !selftest_mode
            && let Some((title, sub)) = hot_key.start(&state.settings, &*platform.hot_key)
        {
            notify.show_peek(&title, &sub, 8.0, now_s, &mut engine.motion);
        }

        let mut win = Self {
            shape,
            motion,
            home,
            media_eq,
            tools,
            ai_wings,
            verity,
            notify,
            context_menu: NotchContextMenu::new(),
            views,
            winter: WinterController::default(),
            hot_key,
            achievements: Arc::new(Mutex::new(AchievementBook::new(None))),
            held_achievements: Vec::new(),
            monitors,
            hovered: false,
            left_island_by_move: false,
            dragging_files: false,
            popups_muted: state.settings.mute_pop_outs,
            shots: Default::default(),
            expanded_request: false,
            last_resolved: initial,
            drag_candidate: false,
            drag_active: false,
            drag_start_x: 0.0,
            drag_start_y: 0.0,
            drag_start_pos: state.settings.notch_position.unwrap_or(0.5),
            drag_before_pos: state.settings.notch_position,
            last_pointer: [0.0, 0.0],
            last_settings_scale: (state.settings.collapsed_scale, state.settings.expanded_scale),
            pending_commands: Vec::new(),
            dispatcher,
            pending_ocr_result: Arc::new(Mutex::new(None)),
            runtime_handle: None,
            pointer_pressed: false,
            pending_sleep_events,
            _sleep_sub: sleep_sub,
            clicked_elsewhere,
            _click_away_sub: click_away_sub,
            pending_conn_events,
            _conn_sub: conn_sub,
            pending_hotkey_events,
            _hotkey_sub: hotkey_sub,
            pending_totp_offer: None,
            dictation,
            updates: updates::NotchUpdates::default(),
            services,
            feeds,
            services_started: false,
            selftest_mode,
            screen_width_override: None,
            last_activity_key: None,
            last_activity_since_s: 0,
            call_pause_sync_seq: None,
        };

        win.start_update_checks(&mut engine.motion, &state.settings, now_s);
        win.refresh_ai_launcher(engine, state);
        if !selftest_mode {
            // One missed while the PC was off shows now; the shelf forgets moved files.
            win.check_reminders(engine, state, platform, false, now_s);
            let gone = holm_core::tools::shelf::Shelf::prune(&mut state.settings.shelf);
            if gone > 0 {
                state.settings.save();
                Diag::log(&format!("Shelf: {gone} item(s) moved or deleted meanwhile"));
            }
        }
        win.sync_screenshots(state, platform);
        win.refresh_platform_once(&state.settings, platform);
        win.apply_state(engine, state, platform, sharing, &mut session, 0, false, now_s);
        if !win.selftest_mode
            && win.hot_key.apply_hide_notch(&state.settings, false, now_s)
            && let Some(w) = session.and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
        {
            w.set_visible(false);
        }
        win
    }

    pub fn set_achievements(&mut self, book: Arc<Mutex<AchievementBook>>) {
        self.achievements = book;
    }

    pub fn take_held_achievements(&mut self) -> Vec<SocialCommand> {
        std::mem::take(&mut self.held_achievements)
    }

    pub fn compute_activity(&mut self, is_streaming: bool) -> Option<FriendActivity> {
        let now_utc = Timestamp::now();
        let next = if is_streaming {
            Some(("stream".to_string(), "Sharing screen".to_string(), None))
        } else if let Some(call) = self.notify.active_call() {
            Some(("call".to_string(), call.name, None))
        } else if let Some(info) = self
            .media_eq
            .info
            .as_ref()
            .filter(|m| m.is_playing && !m.title.is_empty())
        {
            let detail = (!info.artist.is_empty()).then(|| info.artist.clone());
            Some(("music".to_string(), info.title.clone(), detail))
        } else if let Some(ref cd) = self.notify.countdown
            && !cd.paused()
            && !cd.is_done(now_utc)
        {
            Some((
                "timer".to_string(),
                "Timer".to_string(),
                Some(Countdown::format(cd.remaining(now_utc))),
            ))
        } else {
            None
        };

        let same_kind_title = match (&self.last_activity_key, &next) {
            (Some((lk, lt, _)), Some((nk, nt, _))) => lk == nk && lt == nt,
            _ => false,
        };
        if !same_kind_title {
            self.last_activity_since_s = now_utc.as_second().max(0);
        }
        self.last_activity_key = next.clone();

        next.and_then(|(kind, title, detail)| {
            FriendActivity::from(
                Some(&kind),
                Some(&title),
                detail.as_deref(),
                self.last_activity_since_s,
            )
        })
    }

    pub fn take_commands(&mut self) -> Vec<NotchCommand> {
        std::mem::take(&mut self.pending_commands)
    }

    /// Drags shelf files out of the notch (`DragOffShelfAsync`); returns those that leave the
    /// shelf.
    fn drag_off_shelf(
        &mut self,
        paths: &[String],
        session: &mut Option<&mut dyn HostSession>,
    ) -> Vec<String> {
        use holm_core::tools::shelf::Shelf;
        let present: Vec<PathBuf> =
            paths.iter().filter(|p| Shelf::exists(p)).map(PathBuf::from).collect();
        let window = session
            .as_deref_mut()
            .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch));
        let outcome = match window {
            Some(win) if !present.is_empty() => win.start_file_drag(&present),
            _ => DragOutcome::None,
        };
        Diag::log(&format!("Dragged {} item(s) off the shelf: {outcome:?}", present.len()));
        left_shelf(paths, outcome, Shelf::exists)
    }

    pub fn set_runtime_handle(&mut self, handle: Option<tokio::runtime::Handle>) {
        self.runtime_handle = handle;
    }

    /// Starts optional filesystem/runtime monitors (downloads folder watcher, Tokio media).
    pub fn start_services(&mut self, platform: &PlatformServices, rt: Option<&tokio::runtime::Handle>) {
        if let Some(handle) = rt {
            self.runtime_handle = Some(handle.clone());
        }
        if self.selftest_mode || self.services_started {
            return;
        }
        self.services_started = true;
        self.request_dictation(false, true);
        if let Some(handle) = rt {
            self.media_eq.start(handle);
        }
        // The switched ones (downloads, messages, …) start with the next frame's settings.
        self.start_platform_services(platform);
    }

    pub fn stop_services(&mut self) {
        self.notify.stop_download_watcher();
        self.services_started = false;
    }

    pub fn refresh_platform_once(&mut self, settings: &AppSettings, platform: &PlatformServices) {
        if let Some((vol, muted)) = platform.audio.try_get_volume() {
            self.notify.volume_level = vol;
            self.notify.volume_muted = muted;
            self.home.volume_level = vol;
            self.home.volume_muted = muted;
        }
        self.notify.refresh_system_status(settings);
        // Once, quietly: from then on the services say when these change (`step_services`).
        self.read_sensors(settings, platform, 0.0, None);
        let b = self
            .monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.monitors.first())
            .map_or((0, 0, 1920, 1080), |m| {
                (m.bounds_px.x, m.bounds_px.y, m.bounds_px.width, m.bounds_px.height)
            });
        let front = platform.foreground.read(b.0, b.1, b.2, b.3);
        self.notify.foreground_fullscreen = front.fullscreen;
        self.notify.foreground_browser =
            front.maximized && holm_core::system::Browsers::is(&front.process_name);
    }

    /// Evaluates `CallPause` and triggers `media.pause()` / `media.play()` (`NotchWindow.Call.cs:155-172`).
    pub fn update_call_pause(&mut self, settings: &AppSettings) {
        if !settings.media_controls || !settings.pause_for_calls {
            self.notify.call_pause.reset();
            self.call_pause_sync_seq = None;
            return;
        }
        if self.call_pause_sync_seq.is_some_and(|s| s != self.media_eq.info_seq)
            || self.runtime_handle.is_some()
        {
            self.call_pause_sync_seq = None;
        }
        let call = self.services.pause_call();
        let player = self
            .media_eq
            .info
            .as_ref()
            .map(|i| {
                if !i.app_id.is_empty() {
                    i.app_id.as_str()
                } else {
                    i.app.as_str()
                }
            })
            .unwrap_or("");
        let raw_playing = self.media_eq.info.as_ref().is_some_and(|i| i.is_playing);
        let playing = raw_playing
            && !(self.runtime_handle.is_none()
                && self.call_pause_sync_seq == Some(self.media_eq.info_seq));
        let (pause, resume) =
            self.notify
                .call_pause
                .update(call.as_ref().map(|c| c.key.as_str()), playing, player);
        if pause {
            self.media_eq.media.pause();
            self.services.ask_peek("Music paused for the call", "", 3.0);
            if self.runtime_handle.is_none() {
                self.call_pause_sync_seq = Some(self.media_eq.info_seq);
            }
        } else if resume {
            self.call_pause_sync_seq = None;
            self.media_eq.media.play();
        }
    }

    /// Computes active `StateInputs` from live controller, settings, and hook state.
    pub fn gather_inputs(
        &self,
        state: &AppState,
        sharing: &dyn SharingHooks,
        expand_pending: bool,
        now_s: f64,
    ) -> StateInputs {
        let mut inp = StateInputs {
            screen_width: state.inputs.screen_width.max(320.0),
            expanded_desired_h: state.inputs.expanded_desired_h,
            share_desired_h: state.inputs.share_desired_h,
            ..Default::default()
        };
        let is_open = self.expanded_request || state.notch_state == NotchState::Expanded;
        // Over a card (task, share, phone) the pointer doesn't open the notch: its buttons are
        // there to be clicked (`Motion.cs:124`).
        // The pointer opens the notch only once the 140 ms delay has run (C# `_hovered` is set by
        // `SetExpanded`), not at the first state update while it waits.
        inp.hovered = (self.hovered
            && !expand_pending
            && !self.motion.stay_closed
            && !self.card_up(sharing))
            || self.expanded_request
            || self.context_menu.is_open
            || ToolsController::keep_open_for_typing(state)
            || self.home.choosing_place
            || self.tools.picking_color
            || self.home.pinned_clock_open(is_open);
        let hide_notch = !self.selftest_mode && self.hot_key.hidden_by_choice(&state.settings);
        // Only the browser pill depends on "Minimize over browser tabs" (`Fullscreen.cs:48-50`).
        let hidden_fullscreen = !self.selftest_mode && self.notify.foreground_fullscreen;
        inp.sharing = self.dragging_files || sharing.has_active_share();
        inp.phone_showing = sharing.has_pending_phone();
        inp.task_visible = !hide_notch && !hidden_fullscreen && self.notify.is_task_active();
        inp.task_extra_visible = self
            .notify
            .task
            .as_ref()
            .is_some_and(|t| t.extra_label.is_some());
        inp.volume_peek = !hide_notch && !hidden_fullscreen && self.notify.is_volume_active(now_s);
        inp.peek_message = !self.popups_muted && !hide_notch && !hidden_fullscreen && self.notify.is_message_active(now_s);
        // Mute pop-outs keeps messages in the badge; Holm's own peeks still show (C# `Silenced`).
        inp.peek_active = !hide_notch && !hidden_fullscreen && self.notify.is_peek_active(now_s);
        inp.dictating = self.notify.dictation_listening;
        inp.call_active = self.notify.active_call().is_some();
        inp.download_active = !self.notify.active_downloads.is_empty();
        inp.download_peek = self.notify.is_download_active(now_s);
        inp.media_playing = self.media_eq.info.as_ref().is_some_and(|m| m.is_playing);
        inp.media_badge_logos = self.media_badge_logo_count(state);
        inp.timer_active = self.notify.countdown.is_some();
        inp.has_focumon = feeds::focumon_live(self.home.focumon.as_ref(), jiff::Timestamp::now());
        inp.message_count = self.notify.unread_count(&state.settings) + sharing.unread_chat_count();
        inp.has_update_notification = self.notify.available_update.is_some();
        inp.sensors_in_use = self.notify.sensor_activities.len();
        // As C# (`_settings.HideOverBrowsers && front.Maximized && IsBrowser`); the self-test
        // must not depend on which window happens to be in front.
        inp.browser_in_front = !self.selftest_mode
            && state.settings.hide_over_browsers
            && self.notify.foreground_browser;
        inp.hidden_for_fullscreen = hidden_fullscreen;
        inp.instrument_look = state.look.instrument;
        inp.mini_idle = state.settings.mini_idle;
        inp.ai_usage = state.settings.ai_usage;
        inp.ai_rings = state.settings.ai_rings;
        // Two rings at most (Claude, Codex, then Cursor): one ring sits on the right, a second
        // one on the left, as `resolve_notch_state` reads these two flags.
        let ringed = self.ai_wings.ringed().len();
        inp.ai_has_claude = ringed > 1;
        inp.ai_has_codex = ringed > 0;
        inp.verity_closed = state.settings.show_verity && state.settings.verity_in_closed_notch;
        inp.collapsed_scale = state.settings.collapsed_scale;
        inp.expanded_scale = state.settings.expanded_scale;
        inp.expanded_width = AppSettings::clamp_expanded_width(state.settings.expanded_width);
        inp.closed_notch_messages = state.settings.closed_notch_messages;
        inp.hide_notch = hide_notch;

        if let Some(w_override) = self.screen_width_override {
            inp.screen_width = w_override.max(320.0);
        } else if let Some(screen_w) = self
            .monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.monitors.first())
            .map(|m| m.work_area_px.width as f64 / m.scale.max(0.5))
        {
            inp.screen_width = screen_w;
        }
        inp
    }

    fn desired_expanded_height(&self, state: &AppState) -> f64 {
        if self.home.clock_view_open {
            let base = if self.home.clock_customizing { 392.0 } else { 320.0 };
            // Winter's village and New Year countdown under the date (`_largeWinterVillage`).
            let village = if self.winter.village_visible { 26.0 } else { 0.0 };
            let countdown = if self.winter.countdown_visible { 19.0 } else { 0.0 };
            return base + village + countdown;
        }
        if state.active_tool != ActiveTool::None {
            return match state.active_tool {
                ActiveTool::Ai | ActiveTool::Totp => 360.0,
                ActiveTool::Search => 240.0,
                ActiveTool::Calculator if state.settings.calculator_keypad => 420.0,
                ActiveTool::Clipboard | ActiveTool::Reminders | ActiveTool::Mixer | ActiveTool::Beam => {
                    350.0
                }
                _ => 330.0,
            };
        }
        let mut h: f64 = 230.0;
        if state.settings.media_controls
            && self.media_eq.info.as_ref().is_some_and(|i| !i.title.is_empty())
            && !self.home.choosing_place
        {
            h += 88.0;
            if state.settings.lyrics && self.media_eq.lyrics.card_visible {
                h += 120.0;
            }
        }
        if !self
            .home
            .home_layout
            .is_hidden(holm_core::layout::HomeLayout::TODAY)
            && (state.settings.reminders || state.settings.notes)
        {
            h += 76.0;
        }
        if !state.settings.shelf.is_empty() {
            h += 74.0; // the header, then the chips
        }
        if self.notify.unread_count(&state.settings) > 0 || !self.notify.usb_drives.is_empty() {
            h += 42.0;
        }
        h.clamp(220.0, 520.0)
    }

    /// Re-evaluates notch state, syncs all sub-controllers & views, updates shape & window bounds.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_state(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(w_override) = self.screen_width_override {
            self.shape.screen_width = w_override.max(320.0);
        } else if let Some(sess) = session.as_deref() {
            self.monitors = sess.monitors();
            if let Some(mon) = NotchShape::chosen_screen(sess, &state.settings) {
                self.shape.screen_width = mon.work_area_px.width as f64 / mon.scale.max(0.5);
            }
        }

        self.notify.notch_hovered = self.hovered || self.expanded_request;

        // Gather preliminary inputs to see if Expanded/Share layout measurement is needed
        let expand_pending = engine
            .motion
            .timers
            .get(&timers::TIMER_EXPAND_140MS)
            .is_some_and(|t| t.enabled);
        let mut inputs = self.gather_inputs(state, sharing, expand_pending, now_s);
        let prelim = resolve_notch_state(&inputs);
        let prev_state = state.notch_state;

        // Sync sub-controllers onto the scene BEFORE measuring expanded/share subtrees
        let now_utc = Timestamp::now();
        let now_local = now_utc.to_zoned(jiff::tz::TimeZone::system()).datetime();
        let accent = self.media_eq.current_accent(&state.look);
        let has_media = self.media_eq.info.as_ref().is_some_and(|i| !i.title.is_empty());
        let media_header_shown = state.settings.media_controls && has_media;
        let media_shown = media_header_shown && !self.home.choosing_place;
        let is_playing = self.media_eq.info.as_ref().is_some_and(|i| i.is_playing);

        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let scene = &mut surf.scene;

            // Hide backdrop cleanly when fullscreen hide applies
            scene.set_visible(
                self.shape.nodes.backdrop,
                !inputs.hidden_for_fullscreen || prelim.state != NotchState::Idle,
            );

            // Media vs clock panel switching (`NotchWindow.Views.cs:329-346`)
            scene.set_visible(self.media_eq.media_panel, media_shown);
            scene.set_visible(self.home.clock_panel, !media_shown);
            scene.set_visible(self.home.media_clock_header, media_header_shown);

            // Home layout, today, sky, weather, clock, shelf
            self.home.apply_home_layout(
                scene,
                &state.settings,
                state.active_tool,
                &state.look,
                self.media_eq.media_panel,
                self.media_eq.player_texts,
                self.media_eq.big_art_box,
            );
            self.home
                .show_today(scene, &state.settings, &self.tools.reminders, now_utc);
            self.home
                .show_idle_status(scene, &state.look, &state.settings, &self.tools.reminders, now_utc);
            self.home
                .update_clock(scene, now_local, prelim.state, self.motion.shape_animating);
            self.home.show_sky(
                scene,
                &self.shape,
                &state.look,
                &state.settings,
                prelim.state,
                media_shown,
                now_local,
                now_s,
            );
            self.home.weather_status = self.weather_status();
            self.home
                .update_weather_ui(scene, &state.settings, &state.look);
            self.home
                .show_media_weather(scene, &state.settings, &state.look, media_header_shown);
            if !self.pointer_pressed {
                self.home.refresh_devices(scene, &state.look);
                self.home.show_shelf(scene, &state.settings, &state.look);
            }
            self.home.on_volume_changed(
                scene,
                &state.look,
                self.notify.volume_level,
                self.notify.volume_muted,
                accent,
            );

            // Toolbar placement & highlights
            self.tools.place_toolbar(
                scene,
                &state.look,
                media_header_shown && prelim.state == NotchState::Expanded,
            );
            self.tools.update_tool_button_highlights(&state.look);

            // Media+EQ refresh + sleep moon button visibility + winter + lyrics (`NotchWindow.Sleep.cs:104-124`)
            let winter_now = self.winter.now();
            let _winter_clock_resized = self.winter.refresh(
                &mut state.settings,
                self.selftest_mode,
                winter_now,
                prelim.state,
                self.hot_key.window_visible,
                inputs.hidden_for_fullscreen,
                self.home.weather.as_ref().map(|w| w.kind()),
            );
            self.home.apply_winter(scene, &self.winter);
            self.notify.timer_candle = self.winter.timer_candle();
            self.home.focumon_candle = self.winter.timer_candle();
            {
                let ws = self.winter.notch_scene;
                let next = holm_ui::WinterScene {
                    flakes: ws.flakes,
                    animate: ws.animate,
                    snow_trim: ws.snow_trim,
                    lights: ws.lights,
                    sleigh: ws.sleigh,
                    sparkle: ws.sparkle,
                };
                if self.shape.snowfall.scene() != next {
                    self.shape.snowfall.set_scene(next);
                    scene.set_visible(self.shape.nodes.snowfall_node, next.is_visible());
                    scene.mark_dirty(self.shape.nodes.snowfall_node, holm_ui::DirtyFlags::PAINT);
                }
            }
            self.media_eq.apply_winter_colors(
                scene,
                &state.look,
                self.winter.media_uses_ice(),
                self.winter.progress_frosted(),
            );
            self.verity.apply_winter(
                self.winter.verity_hat(),
                self.winter.verity_paw_prints(),
                self.winter.verity_snowball(),
            );
            self.media_eq.refresh_media_ui(scene, &state.look);
            self.home
                .refresh_big_clock_media(scene, &state.settings, self.media_eq.info.as_deref());
            self.media_eq.show_sleep(scene, &state.settings, now_utc);
            self.media_eq.lyrics.refresh_for_track(
                scene,
                &mut engine.motion,
                &state.look,
                &state.settings,
                self.media_eq.info.as_deref(),
                self.winter.media_uses_ice(),
                self.selftest_mode,
                prelim.state == NotchState::Expanded,
                self.runtime_handle.as_ref(),
                &self.dispatcher,
                now_s,
            );
            let lyrics_should_run = self.hot_key.window_visible
                && !inputs.hidden_for_fullscreen
                && prelim.state == NotchState::Expanded
                && media_shown
                && !self.home.clock_view_open
                && state.settings.lyrics
                && self.media_eq.lyrics.card_visible
                && self.media_eq.lyrics.current.is_some()
                && is_playing;
            self.media_eq
                .lyrics
                .update_timer_state(&mut engine.motion, lyrics_should_run, now_s);
            let _ = _winter_clock_resized;

            // Verity room + visibility + lane placement
            self.verity.show(
                scene,
                &state.settings,
                prelim.state,
                prelim.mini,
                is_playing,
                now_utc,
                now_s,
            );
            self.verity.place_verity_lane(scene, media_shown);

            // Notify center
            self.notify.release_retired_gifs(&mut engine.textures);
            self.notify.set_task_progress_color(
                scene,
                self.winter.task_progress_color(Color32(0xFF0A_84FF)),
            );
            self.notify.sync_scene_with_pointer(
                scene,
                &state.settings,
                &state.look,
                now_s,
                self.pointer_pressed,
            );
            self.notify.sync_message_logos(
                scene,
                &mut engine.textures,
                &state.settings,
                &state.look,
                self.media_eq.compact_badge_logos,
                self.media_eq.compact_badge_pill,
                self.media_eq.compact_badge_text,
            );
            self.views
                .sync_from_sharing(scene, &mut engine.textures, &state.look, sharing);

            // Real Taffy subtree measurement for Expanded & Share heights (`NotchWindow.cs:333-340`)
            let expanded_layout_w =
                AppSettings::clamp_expanded_width(state.settings.expanded_width) as f32;
            if prelim.state == NotchState::Expanded {
                scene.set_visible(self.home.expanded_view, true);
                scene.layout(expanded_layout_w, 2000.0, &mut engine.text_engine);
                let measured_h = scene
                    .nodes
                    .get(self.home.expanded_view)
                    .map(|n| n.layout.height as f64 + 14.0)
                    .unwrap_or(0.0);
                inputs.expanded_desired_h = if measured_h > 20.0 {
                    measured_h.max(160.0)
                } else {
                    self.desired_expanded_height(state)
                };
            } else {
                inputs.expanded_desired_h = self
                    .desired_expanded_height(state)
                    .max(inputs.expanded_desired_h);
            }

            if prelim.state == NotchState::Share
                && let Some(extra) = self.views.extra
            {
                scene.set_visible(extra.share_view, true);
                scene.layout(400.0, 2000.0, &mut engine.text_engine);
                let measured_share = scene
                    .nodes
                    .get(extra.share_view)
                    .map(|n| n.layout.height as f64)
                    .unwrap_or(0.0);
                if measured_share > 10.0 {
                    inputs.share_desired_h = measured_share.clamp(110.0, 420.0);
                }
            }

            for target_id in self.views.take_picked_targets() {
                sharing.send_to_share_target(&target_id);
            }
        } else {
            inputs.expanded_desired_h = self
                .desired_expanded_height(state)
                .max(inputs.expanded_desired_h);
        }

        let resolved = resolve_notch_state(&inputs);
        self.notify.notch_hovered =
            self.hovered || self.expanded_request || resolved.state == NotchState::Expanded;
        state.notch_state = resolved.state;
        state.mini = resolved.mini;
        state.inputs = inputs.clone();
        let grow = resolved.state.priority_rank() > prev_state.priority_rank();
        let resize_open_height = prev_state == NotchState::Expanded
            && resolved.state == NotchState::Expanded
            && (resolved.height - self.last_resolved.height).abs() > 1.0;

        if prev_state != NotchState::Expanded && resolved.state == NotchState::Expanded {
            self.on_notch_opened(&state.settings, platform, now_s, &mut engine.motion);
            self.notify.volume_until_s = 0.0;
            engine
                .motion
                .set_timer_enabled(timers::TIMER_VOLUME_1600MS, false, now_s);
        }

        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            self.notify.place_privacy_dots(
                &mut surf.scene,
                resolved.width as f32,
                resolved.state == NotchState::Expanded,
                state.look.instrument,
            );
        }

        // Collapse cleanup (`NotchWindow.cs:394` & `NotchWindow.Motion.cs:203-207`)
        if prev_state == NotchState::Expanded && resolved.state != NotchState::Expanded {
            let notes_pending = engine
                .motion
                .timers
                .get(&timers::TIMER_NOTES_SAVE_800MS)
                .is_some_and(|t| t.enabled);
            self.tools.end_typing(engine, state);
            self.save_notes(engine, state, now_s);
            if notes_pending {
                self.pending_commands.push(NotchCommand::SaveSettings);
            }
            if !self.held_achievements.is_empty() {
                self.pending_commands
                    .push(NotchCommand::ShowAchievementsHeldBack);
            }
            if self.home.clock_view_open && !self.home.clock_pinned {
                let media_ref = self.media_eq.info.as_deref();
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.home.set_clock_view(
                        &mut surf.scene,
                        &state.settings,
                        &state.look,
                        false,
                        media_ref,
                    );
                }
            }
            if state.active_tool != ActiveTool::None {
                self.tools.show_tool(
                    engine,
                    state,
                    &mut self.motion,
                    platform,
                    sharing,
                    &self.ai_wings,
                    session,
                    ActiveTool::None,
                    now_utc,
                    now_s,
                );
            }
            if !self.selftest_mode
                && self.hot_key.hide_again_after_collapse(
                    &state.settings,
                    state.settings.animations,
                    now_s,
                )
            {
                self.notify.clear_popouts(now_s, &mut engine.motion);
                if self.hot_key.is_fading() {
                    engine
                        .motion
                        .set_timer(timers::TIMER_HOTKEY_FADE_15MS, 0.015, true, now_s);
                } else if let Some(w) = session
                    .as_deref_mut()
                    .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
                {
                    w.set_visible(self.hot_key.window_visible);
                }
            }
        } else if !self.held_achievements.is_empty()
            && resolved.state != NotchState::Expanded
            && !self.hovered
            && !self.expanded_request
            && !self.notify.is_task_active()
        {
            self.pending_commands
                .push(NotchCommand::ShowAchievementsHeldBack);
        }

        // AI wings placement + fade
        let _ = self.ai_wings.place(
            engine,
            &mut self.motion,
            &state.settings,
            resolved.state,
            resolved.mini,
            inputs.hidden_for_fullscreen,
            animate && state.settings.animations,
            now_s,
        );

        // Switch 15-state view root cleanly
        self.views.apply_active_view(
            resolved.state,
            resolved.mini,
            engine,
            &mut self.motion,
            &self.home,
            &self.media_eq,
            &self.notify,
            animate && state.settings.animations,
            now_s,
        );

        // Expanded inline volume feedback when Status volume slider is hidden
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let vol_slider_vis =
                is_node_effectively_visible(&surf.scene, self.home.vol_slider_node);
            let show_exp_vol = resolved.state == NotchState::Expanded
                && self.notify.is_volume_active(now_s)
                && !vol_slider_vis;
            surf.scene
                .set_visible(self.home.expanded_volume_view, show_exp_vol);
        }

        // Unfold stagger on newly entering Expanded
        // Only when it opens animated (C# `if (animate && ...) Unfold()`): a notch set open at once
        // must not leave its rows mid-slide.
        if animate
            && prev_state != NotchState::Expanded
            && resolved.state == NotchState::Expanded
            && state.settings.animations
        {
            let parts = self.home.unfold_parts();
            self.motion.unfold(engine, &parts, now_s);
        }

        // Target spring geometry
        let target = NotchShapeTarget {
            w: resolved.width,
            h: resolved.height,
            r: resolved.radius,
            ear: resolved.ear,
            scale: resolved.scale,
        };
        let popup_rects = self.context_menu.popup_rects();
        let popup_bottom = self.context_menu.popup_bottom();

        let scale_changed = (self.last_settings_scale.0 - state.settings.collapsed_scale).abs() > 1e-4
            || (self.last_settings_scale.1 - state.settings.expanded_scale).abs() > 1e-4;
        self.last_settings_scale = (state.settings.collapsed_scale, state.settings.expanded_scale);

        if scale_changed
            && let Some(sess) = session.as_deref_mut()
        {
            self.shape.position_window(sess, &state.settings, dev_top);
        }

        // Media apps report every few seconds; only animate when the shape really changes (as
        // C#): a second apply_state while opening switched the springs to their shrink values.
        let shape_changed = resolved.width != self.last_resolved.width
            || resolved.height != self.last_resolved.height
            || resolved.radius != self.last_resolved.radius
            || resolved.mini != self.last_resolved.mini
            || resolved.scale != self.last_resolved.scale;
        if animate && state.settings.animations && !shape_changed {
            // nothing moves
        } else if animate && state.settings.animations {
            self.motion.move_shape_to(
                engine,
                &mut self.shape,
                session,
                &state.settings,
                dev_top,
                target,
                grow,
                resolved.mini,
                resize_open_height,
                &popup_rects,
                popup_bottom,
            );
        } else {
            self.motion.snap_shape(
                engine,
                &mut self.shape,
                session,
                &state.settings,
                dev_top,
                target,
                &popup_rects,
                popup_bottom,
            );
        }
        // A peek that replaced a peek, or one more volume step: a small bounce (`PulseNotch`).
        if let Some(pulse) = self.notify.pulse_due.take()
            && animate
            && !self.hovered
            && prev_state == resolved.state
            && ((resolved.state == NotchState::Peek && pulse == notify_center::PULSE_PEEK)
                || (resolved.state == NotchState::Volume && pulse == notify_center::PULSE_VOLUME))
        {
            self.motion.pulse_notch(
                engine,
                &mut self.shape,
                session,
                &state.settings,
                resolved.width,
                resolved.height,
                resolved.scale,
                pulse.0,
                pulse.1,
                pulse.2,
                &popup_rects,
                popup_bottom,
            );
        }

        let backdrop_changed = self.media_eq.update_backdrop(
            &self.shape,
            &state.look,
            resolved.state,
            state.settings.animations,
            now_s,
        );
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            if backdrop_changed {
                surf.scene.mark_dirty(
                    self.shape.nodes.cover_wash_node,
                    holm_ui::DirtyFlags::PAINT,
                );
            }
            self.media_eq.update_equalizer(
                &mut surf.scene,
                &mut engine.motion,
                &*platform.audio,
                &state.settings,
                resolved.state,
                self.notify.countdown.is_some(),
                self.motion.motion_running,
                inputs.hidden_for_fullscreen,
                now_s,
            );
        }

        // The dictation dot breathes while Handy listens, about once a second (`Breathe`).
        let listening = self.notify.dictation_listening && state.settings.animations;
        if listening != self.motion.breathe_active
            && let Some(dot) = self.notify.nodes.map(|n| n.dictation_dot)
        {
            if listening {
                self.motion.start_breathe(engine, dot, true, now_s);
            } else {
                self.motion.stop_breathe(engine);
            }
        }

        // Scale/EQ/Verity dynamic timers
        self.sync_periodic_timers(engine, resolved.state, now_s);
        self.update_call_pause(&state.settings);
        // Nothing is watched while nothing is open.
        platform.click_away.watch(self.closes_on_click_away(state, now_s));

        self.last_resolved = resolved;
    }

    /// The notch is open and a click elsewhere should close it (a pinned clock stays).
    fn open_closes_on_click_away(&self, state: &AppState) -> bool {
        self.expanded_request
            && !self
                .home
                .pinned_clock_open(self.expanded_request || state.notch_state == NotchState::Expanded)
    }

    /// Something is open that a click elsewhere should close: the open notch, or a pop-out that
    /// comes and goes on its own. One that waits for a decision stays until it is answered.
    fn closes_on_click_away(&self, state: &AppState, now_s: f64) -> bool {
        self.open_closes_on_click_away(state) || self.notify.has_passing_popout(now_s)
    }

    fn sync_periodic_timers(&self, engine: &mut UiEngine, state: NotchState, now_s: f64) {
        let eq_on = self.media_eq.eq_running && state == NotchState::Media;
        engine.motion.set_timer_enabled(timers::TIMER_EQ_40MS, eq_on, now_s);
        // Only the open notch's progress and a call's time tick on their own; new data wakes the
        // loop itself, so nothing needs two wake-ups a second while idle.
        let live_on = state == NotchState::Expanded || self.notify.active_call.is_some();
        engine.motion.set_timer_enabled(timers::TIMER_LIVE_500MS, live_on, now_s);

        // Only while a face or the lane shows (`VerityLane.cs:119-124`) or a GIF plays: not
        // 25 wake-ups a second with Verity off.
        let verity_on = self.verity.idle_face.is_active()
            || self.verity.compact_face.is_active()
            || self.verity.lane.is_timer_active();
        let gif_on = (verity_on
            && matches!(state, NotchState::Idle | NotchState::Media | NotchState::Expanded))
            || (state == NotchState::Task && self.notify.has_task_gif());
        engine.motion.set_timer_enabled(timers::TIMER_GIF_40MS, gif_on, now_s);
    }

    /// Steps animations, flushes tween outputs, steps springs, and drains sub-controller actions.
    #[allow(clippy::too_many_arguments)]
    pub fn step_frame(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        motion_step: &MotionStepResult,
        now_s: f64,
    ) {
        // Each download event updates the notch at once, as C# `RefreshDownload` does.
        let downloads_dirty = self
            .notify
            .drain_download_events(platform, now_s, &mut engine.motion);
        if self.media_eq.has_pending_media() || self.ai_wings.has_pending() {
            self.live_tick(engine, state, platform, sharing, session, dev_top, now_s);
        }
        let sleep_evs: Vec<bool> = {
            let mut g = self
                .pending_sleep_events
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        // A click anywhere that isn't Holm closes the open notch and the passing pop-outs, as a
        // menu closes (`NotchWindow.ClickAway.cs`).
        if self
            .clicked_elsewhere
            .swap(false, std::sync::atomic::Ordering::AcqRel)
            && self.closes_on_click_away(state, now_s)
            && !self.context_menu.is_open
        {
            self.motion.disarm_expand_140ms(&mut engine.motion, now_s);
            self.notify.clear_popouts(now_s, &mut engine.motion);
            if self.open_closes_on_click_away(state) {
                self.tools.end_typing(engine, state);
                self.expanded_request = false;
            }
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
        }
        if self.step_dictation(engine, state, platform, now_s) {
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
        }
        let now_utc_step = Timestamp::now();
        for going in sleep_evs {
            self.notify
                .on_power_sleep(going, now_utc_step, now_s, &mut engine.motion);
        }
        let conn_evs: Vec<bool> = {
            let mut g = self
                .pending_conn_events
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut conn_dirty = false;
        for online in conn_evs {
            self.notify.update_connectivity(
                online,
                &state.settings,
                now_utc_step,
                now_s,
                &mut engine.motion,
            );
            conn_dirty = true;
        }
        let outage_dirty = self.notify.drain_outage_events(now_s, &mut engine.motion);

        // Flush tween outputs -> Scene::set_transform BEFORE rendering!
        self.motion
            .flush_to_scene(engine, state.settings.animations, now_s);

        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let scene = &mut surf.scene;
            let cover_wash_was_anim = {
                let mut cw = self
                    .shape
                    .cover_wash
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if cw.is_animating() {
                    cw.step(now_s);
                    true
                } else {
                    false
                }
            };
            if cover_wash_was_anim {
                scene.mark_dirty(
                    self.shape.nodes.cover_wash_node,
                    holm_ui::DirtyFlags::PAINT,
                );
            }
            self.home.step_sky(scene, &self.shape, now_s);
            let snow_h = scene
                .nodes
                .get(self.shape.nodes.snowfall_node)
                .map(|n| n.window_rect.height)
                .unwrap_or(0.0);
            if self.shape.snowfall.step(now_s, snow_h) {
                scene.mark_dirty(self.shape.nodes.snowfall_node, holm_ui::DirtyFlags::PAINT);
            }
            let _ = self.ai_wings.step_rings(scene, now_s);
            let now_utc = Timestamp::now();
            let (_needs_frames, verity_save) = self
                .verity
                .step(scene, &mut engine.motion, &mut state.settings, now_utc, now_s);
            if verity_save {
                self.pending_commands.push(NotchCommand::SaveSettings);
            }
        }

        // Step spring shape when moving
        let was_motion_running = self.motion.motion_running;
        if self.motion.motion_running || engine.motion.any_spring_active() {
            let popup_rects = self.context_menu.popup_rects();
            let popup_bottom = self.context_menu.popup_bottom();
            self.motion.step_shape(
                motion_step,
                engine,
                &mut self.shape,
                session,
                &state.settings,
                dev_top,
                self.last_resolved.width,
                self.last_resolved.height,
                self.last_resolved.scale,
                self.last_resolved.mini,
                &popup_rects,
                popup_bottom,
            );
        }
        if was_motion_running != self.motion.motion_running {
            if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                self.media_eq.update_equalizer(
                    &mut surf.scene,
                    &mut engine.motion,
                    &*platform.audio,
                    &state.settings,
                    state.notch_state,
                    self.notify.countdown.is_some(),
                    self.motion.motion_running,
                    state.inputs.hidden_for_fullscreen,
                    now_s,
                );
            }
            self.sync_periodic_timers(engine, state.notch_state, now_s);
        }

        // Drain hotkey presses
        let hotkey_presses = {
            let mut g = self
                .pending_hotkey_events
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let c = *g;
            *g = 0;
            c
        };
        let mut hotkey_dirty = false;
        for _ in 0..hotkey_presses {
            let currently_open =
                self.expanded_request || state.notch_state == NotchState::Expanded;
            match self.hot_key.toggle_from_keyboard(
                &state.settings,
                currently_open,
                state.inputs.hidden_for_fullscreen,
                state.settings.animations,
                now_s,
            ) {
                HotKeyToggleAction::NoOp => {}
                HotKeyToggleAction::ShowAndExpandFadeIn => {
                    self.motion.stop_hover_timers(&mut engine.motion, now_s);
                    self.notify.clear_popouts(now_s, &mut engine.motion);
                    if let Some(w) = session
                        .as_deref_mut()
                        .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
                    {
                        w.set_visible(true);
                    }
                    if self.hot_key.is_fading() {
                        engine
                            .motion
                            .set_timer(timers::TIMER_HOTKEY_FADE_15MS, 0.015, true, now_s);
                    }
                    self.expanded_request = true;
                    hotkey_dirty = true;
                }
                HotKeyToggleAction::EndTypingAndCollapse => {
                    self.motion.stop_hover_timers(&mut engine.motion, now_s);
                    self.tools.end_typing(engine, state);
                    self.expanded_request = false;
                    self.hovered = false;
                    hotkey_dirty = true;
                }
                HotKeyToggleAction::Expand => {
                    self.motion.stop_hover_timers(&mut engine.motion, now_s);
                    self.expanded_request = true;
                    hotkey_dirty = true;
                }
            }
        }

        // Drain sub-controller callbacks & refresh state if needed
        let dirty = self.drain_child_actions(
            engine,
            state,
            platform,
            sharing,
            session,
            dev_top,
            now_s,
        );
        let services_dirty =
            self.step_services(engine, state, platform, sharing, session, dev_top, now_s)
                | self.step_feeds(engine, state, platform, sharing, session, dev_top, now_s)
                | self.step_updates(state, sharing, now_s, &mut engine.motion);
        if dirty || conn_dirty || outage_dirty || hotkey_dirty || services_dirty || downloads_dirty {
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
        }
        self.pace_verity_timer(engine, now_s);
        let spin = self.ai_wings.rings_spinning();
        engine.motion.set_timer_enabled(timers::TIMER_AI_SPIN_33MS, spin, now_s);
    }

    /// A still face sleeps until its next blink, hop or yawn instead of waking 25 times a
    /// second; anything that moves (the lane, a cue, a pet, a hop, a task GIF) gets 40 ms again.
    fn pace_verity_timer(&self, engine: &mut UiEngine, now_s: f64) {
        const FRAME_S: f64 = 0.040;
        let Some(t) = engine.motion.timers.get(&timers::TIMER_GIF_40MS).copied() else {
            return;
        };
        if !t.enabled {
            return;
        }
        let faces = [&self.verity.idle_face, &self.verity.compact_face, &self.verity.lane.face];
        let moving = self.verity.lane.is_timer_active()
            || self.notify.has_task_gif()
            || self.verity.petted_flag.load(Ordering::Acquire)
            || self.verity.ate_flag.load(Ordering::Acquire)
            || faces.iter().any(|f| f.needs_frames_at(now_s));
        if moving {
            if t.interval_s != FRAME_S {
                engine.motion.set_timer(timers::TIMER_GIF_40MS, FRAME_S, true, now_s);
            }
            return;
        }
        // shortcut: wakes at least every 10 s, so a mood change elsewhere is never later than that.
        let next = faces
            .iter()
            .filter(|f| f.is_active())
            .map(|f| f.next_event_s())
            .fold(now_s + 10.0, f64::min)
            .max(now_s + FRAME_S);
        if t.interval_s == FRAME_S || next < t.next_deadline_s - 0.001 {
            engine.motion.set_timer(timers::TIMER_GIF_40MS, next - now_s, true, now_s);
        }
    }

    /// New media or AI numbers, and the live text of an open notch or a call (`_liveTimer`).
    /// Runs on the 500 ms timer only while something shown ticks; new data from the workers
    /// wakes the loop and runs it at once.
    #[allow(clippy::too_many_arguments)]
    fn live_tick(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        let prev_fg = (self.notify.foreground_browser, self.notify.foreground_fullscreen);
        let prev_call = self
            .notify
            .active_call
            .as_ref()
            .map(|c| (c.key.clone(), c.since));
        let prev_sensors: Vec<(bool, String)> = self
            .notify
            .sensor_activities
            .iter()
            .map(|a| (a.camera, a.key.clone()))
            .collect();
        let prev_dictating = self.notify.dictation_listening;
        self.notify.refresh_system_status(&state.settings);
        let _ = self.notify.drain_download_events(platform, now_s, &mut engine.motion);
        let outage_changed = self.notify.drain_outage_events(now_s, &mut engine.motion);

        let media_changed = if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let sum = self.media_eq.drain_pending_media(
                &mut surf.scene,
                &mut engine.textures,
                &state.look,
                &state.settings,
                self.home.choosing_place,
            );
            if sum.track_changed_playing_titled {
                let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
                let _ = book.add(AchievementBook::SONGS, 1);
            }
            if state.notch_state == NotchState::Expanded {
                self.media_eq.update_live_progress(&mut surf.scene);
            }
            let ai_changed = self.ai_wings.drain_pending(&mut surf.scene, &state.look, &state.settings);
            sum.changed || ai_changed
        } else {
            false
        };

        let next_call = self
            .notify
            .active_call
            .as_ref()
            .map(|c| (c.key.clone(), c.since));
        let next_sensors: Vec<(bool, String)> = self
            .notify
            .sensor_activities
            .iter()
            .map(|a| (a.camera, a.key.clone()))
            .collect();

        if media_changed
            || outage_changed
            || prev_fg != (self.notify.foreground_browser, self.notify.foreground_fullscreen)
            || prev_call != next_call
            || prev_sensors != next_sensors
            || prev_dictating != self.notify.dictation_listening
        {
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
        } else {
            if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                self.notify.tick_call(&mut surf.scene);
            }
            self.update_call_pause(&state.settings);
        }
    }

    /// Dispatches a fired `GatedTimer` ID from `engine.motion.fire_due_timers(now_s)`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_timer_fired(
        &mut self,
        timer_id: u64,
        now_s: f64,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
    ) {
        if self
            .notify
            .on_timer_expired(timer_id, now_s, platform, &mut engine.motion)
        {
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            return;
        }

        match timer_id {
            timers::TIMER_UPDATE_2H => {
                self.on_update_timer(&mut engine.motion, &state.settings, now_s);
            }
            timers::TIMER_VERITY_CALM => {
                // Petted a moment ago: she settles back to her mood (`_verityCalm`, one-shot).
                engine.motion.set_timer_enabled(timers::TIMER_VERITY_CALM, false, now_s);
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            screenshots::TIMER_SHOT_SETTLE => {
                let busy = sharing.has_active_share();
                if self.check_screenshot(state, platform, busy, &mut engine.textures, &mut engine.motion, now_s) {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            screenshots::TIMER_CLIP_SHOT => {
                let busy = sharing.has_active_share();
                if self.save_clipboard_shot(
                    state,
                    platform,
                    session,
                    busy,
                    &mut engine.textures,
                    &mut engine.motion,
                    now_s,
                ) {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            tools::TIMER_MIXER_SETTLE => {
                engine.motion.set_timer_enabled(tools::TIMER_MIXER_SETTLE, false, now_s);
                self.tools
                    .refresh_mixer(engine, &*platform.app_volumes, &state.look);
            }
            reminders::TIMER_REMINDER => {
                if self.check_reminders(engine, state, platform, sharing.has_active_share(), now_s) {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            notify_center::notify_timers::COUNTDOWN_TICK => {
                if self.on_timer_tick(platform, sharing.has_active_share(), &mut engine.motion, now_s) {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            notify_center::notify_timers::BADGE_COUNT_POP => {
                self.notify
                    .pop_badge_count(&state.settings, now_s, &mut engine.motion);
                self.mark_front_read(state);
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            notify_center::notify_timers::CLIP_WIPE => {
                if self.wipe_copied_password(&state.settings, session, &mut engine.motion, now_s) {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            timers::TIMER_EXPAND_140MS => {
                self.motion.disarm_expand_140ms(&mut engine.motion, now_s);
                if self.hovered && !self.motion.stay_closed && !self.card_up(sharing) {
                    self.expanded_request = true;
                    if self.ai_wings.is_wing_hot() {
                        self.ai_wings.clear_wing_hot();
                        if self.tools.active_tool != ActiveTool::Ai {
                            self.tools.show_tool(
                                engine,
                                state,
                                &mut self.motion,
                                platform,
                                sharing,
                                &self.ai_wings,
                                session,
                                ActiveTool::Ai,
                                Timestamp::now(),
                                now_s,
                            );
                        }
                    }
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            timers::TIMER_COLLAPSE_300MS => {
                self.motion.disarm_collapse_300ms(&mut engine.motion, now_s);
                let keep_typing = ToolsController::keep_open_for_typing(state);
                let clock_pinned = self.home.pinned_clock_open(
                    self.expanded_request || state.notch_state == NotchState::Expanded,
                );
                // A menu open or typing: try again shortly (C# restarts the timer), or the notch
                // stays open after the menu closes with the pointer already outside.
                if !clock_pinned
                    && (self.context_menu.is_open || keep_typing || self.home.choosing_place)
                {
                    self.motion.arm_collapse_300ms(&mut engine.motion, now_s);
                }
                if !self.hovered
                    && !self.context_menu.is_open
                    && !keep_typing
                    && !clock_pinned
                    && !self.home.choosing_place
                {
                    self.expanded_request = false;
                    if self.home.clock_view_open && !self.home.clock_pinned {
                        let media_ref = self.media_eq.info.as_deref();
                        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                            self.home.set_clock_view(
                                &mut surf.scene,
                                &state.settings,
                                &state.look,
                                false,
                                media_ref,
                            );
                        }
                    }
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            timers::TIMER_AI_SPIN_33MS => {
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    let _ = self.ai_wings.step_rings(&mut surf.scene, now_s);
                }
            }
            timers::TIMER_EQ_40MS => {
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.media_eq
                        .tick_equalizer(&mut surf.scene, &*platform.audio, now_s);
                    self.media_eq.update_live_progress(&mut surf.scene);
                }
            }
            timers::TIMER_GIF_40MS => {
                let now_utc = Timestamp::now();
                let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    let (_needs_frames, verity_save) = self.verity.step(
                        &mut surf.scene,
                        &mut engine.motion,
                        &mut state.settings,
                        now_utc,
                        now_s,
                    );
                    if verity_save {
                        self.pending_commands.push(NotchCommand::SaveSettings);
                    }
                    if self.notify.tick_task_gif(now_ms, &mut engine.textures)
                        && let Some(nodes) = self.notify.nodes
                    {
                        surf.scene
                            .mark_dirty(nodes.task_gif_node, holm_ui::DirtyFlags::PAINT);
                    }
                }
            }
            timers::TIMER_LIVE_500MS => {
                self.live_tick(engine, state, platform, sharing, session, dev_top, now_s);
            }
            timers::TIMER_MINUTE => {
                let now_utc = Timestamp::now();
                let now_local = now_utc.to_zoned(jiff::tz::TimeZone::system()).datetime();
                let turned = if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    let turned = self.home.update_clock(
                        &mut surf.scene,
                        now_local,
                        state.notch_state,
                        self.motion.shape_animating,
                    );
                    let media_shown = self.media_eq.info.as_ref().is_some_and(|i| !i.title.is_empty());
                    self.home.show_sky(
                        &mut surf.scene,
                        &self.shape,
                        &state.look,
                        &state.settings,
                        state.notch_state,
                        media_shown,
                        now_local,
                        now_s,
                    );
                    turned
                } else {
                    false
                };
                if turned && state.notch_state == NotchState::Expanded {
                    self.motion.roll_clock(
                        engine,
                        self.home.clock_big_node,
                        state.settings.animations,
                        now_s,
                    );
                }
                // On the minute, not up to 59 s late (`ScheduleMinute`), with what C# does then:
                // the idle line, winter, and the battery in case an event was missed.
                engine
                    .motion
                    .set_timer(timers::TIMER_MINUTE, services::until_next_minute(), true, now_s);
                self.on_minute(platform, now_s, &mut engine.motion);
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            timers::TIMER_NOTES_SAVE_800MS => {
                self.save_notes(engine, state, now_s);
                self.pending_commands.push(NotchCommand::SaveSettings);
            }
            timers::TIMER_AI_REFRESH => {
                // Nothing shows over a game: look again when it's over. The self-test shows its own.
                if state.settings.ai_usage
                    && !state.inputs.hidden_for_fullscreen
                    && !self.selftest_mode
                    && let Some(rt) = self.runtime_handle.as_ref()
                {
                    self.ai_wings.refresh_async(rt, &self.dispatcher, &platform.identity);
                }
                let page_open = self.tools.active_tool == ActiveTool::Ai;
                self.ai_wings.schedule_timer(
                    &mut engine.motion,
                    state.settings.ai_usage,
                    page_open,
                    now_s,
                );
            }
            media_eq::TIMER_SLEEP => {
                let now_utc = Timestamp::now();
                let outcome = if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.media_eq.on_sleep_tick(
                        &mut surf.scene,
                        &mut engine.motion,
                        &state.settings,
                        now_utc,
                        now_s,
                    )
                } else {
                    media_eq::SleepTickOutcome::None
                };
                if outcome == media_eq::SleepTickOutcome::PausedMusic {
                    self.notify.show_peek(
                        "Sleep timer",
                        "Music paused",
                        3.0,
                        now_s,
                        &mut engine.motion,
                    );
                }
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            timers::TIMER_LYRICS_60MS => {
                let mut resized = false;
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    resized = self.media_eq.lyrics.tick(
                        &mut surf.scene,
                        self.media_eq.info.as_deref(),
                        &state.settings,
                        true,
                    );
                }
                if resized && state.notch_state == NotchState::Expanded {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            timers::TIMER_TOTP_1S => {
                if self.tools.active_tool != ActiveTool::Totp {
                    engine
                        .motion
                        .set_timer_enabled(timers::TIMER_TOTP_1S, false, now_s);
                } else if state.notch_state == NotchState::Expanded
                    && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                {
                    let unix_s = Timestamp::now().as_second();
                    let now_ms = (now_s.max(0.0) * 1000.0).round() as i64;
                    self.tools.totp.update_tiles(&mut surf.scene, unix_s, now_ms);
                }
            }
            timers::TIMER_WEATHER_SUGGEST_220MS => {
                self.home.weather_suggest.on_debounce_fired(
                    self.home.choosing_place,
                    self.selftest_mode,
                    self.runtime_handle.as_ref(),
                    &self.dispatcher,
                );
            }
            timers::TIMER_HOTKEY_FADE_15MS => {
                let keep = self.hot_key.step_fade(&state.settings, self.hovered, now_s);
                if !keep {
                    engine
                        .motion
                        .set_timer_enabled(timers::TIMER_HOTKEY_FADE_15MS, false, now_s);
                }
                if let Some(w) = session
                    .as_deref_mut()
                    .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
                {
                    w.set_visible(self.hot_key.window_visible);
                }
            }
            _ => {}
        }
    }

    /// Handles a `HostEvent` targeting `SurfaceRole::OverlayNotch`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_event(
        &mut self,
        event: &HostEvent,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        let was_motion_running = self.motion.motion_running;
        self.handle_event_inner(
            event, engine, state, platform, sharing, session, dev_top, now_s,
        );
        if was_motion_running != self.motion.motion_running {
            if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                self.media_eq.update_equalizer(
                    &mut surf.scene,
                    &mut engine.motion,
                    &*platform.audio,
                    &state.settings,
                    state.notch_state,
                    self.notify.countdown.is_some(),
                    self.motion.motion_running,
                    state.inputs.hidden_for_fullscreen,
                    now_s,
                );
            }
            self.sync_periodic_timers(engine, state.notch_state, now_s);
        }
    }

    /// The pointer (window coordinates) is on the island or an open menu of it. Unknown
    /// geometry (before the first layout) counts as on it.
    fn on_island(&self, engine: &UiEngine, x: f64, y: f64) -> bool {
        let (x, y) = (x as f32, y as f32);
        let Some(island) = engine
            .scene(SurfaceRole::OverlayNotch)
            .and_then(|scene| scene.nodes.get(self.shape.nodes.island))
            .map(|n| n.window_rect)
            .filter(|r| !r.is_empty())
        else {
            return true;
        };
        island.contains(x, y) || self.context_menu.popup_rects().iter().any(|r| r.contains(x, y))
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_event_inner(
        &mut self,
        event: &HostEvent,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        // As C# (`_island.IsPointerOver`): hover follows the island, not the window's padded
        // mouse region around it. Entering the padding only moves; crossing the island's edge
        // is the enter or the leave. A pressed button (slider drag) never leaves here.
        match event {
            HostEvent::PointerEnter { role, x, y }
                if *role == SurfaceRole::OverlayNotch && !self.on_island(engine, *x, *y) =>
            {
                self.last_pointer = [*x as f32, *y as f32];
                return;
            }
            HostEvent::PointerMove { role, x, y } if *role == SurfaceRole::OverlayNotch => {
                let on = self.on_island(engine, *x, *y);
                let crossed = if on && !self.hovered {
                    Some(HostEvent::PointerEnter { role: *role, x: *x, y: *y })
                } else if !on && self.hovered && !self.pointer_pressed && !self.drag_candidate {
                    self.left_island_by_move = true;
                    Some(HostEvent::PointerLeave(*role))
                } else {
                    None
                };
                if let Some(crossed) = crossed {
                    self.handle_event_inner(&crossed, engine, state, platform, sharing, session, dev_top, now_s);
                }
            }
            // The window's own leave after the pointer already left the island: told once.
            HostEvent::PointerLeave(role)
                if *role == SurfaceRole::OverlayNotch && std::mem::take(&mut self.left_island_by_move) =>
            {
                if !self.hovered {
                    return;
                }
            }
            HostEvent::PointerEnter { role, .. } if *role == SurfaceRole::OverlayNotch => {
                self.left_island_by_move = false;
            }
            _ => {}
        }
        match event {
            HostEvent::PointerEnter { role, x, y } if *role == SurfaceRole::OverlayNotch => {
                // Hidden notch: only the shortcut opens and closes it, never the mouse (`Motion.cs:136`).
                if !self.selftest_mode && state.settings.hide_notch {
                    return;
                }
                self.hovered = true;
                self.notify.notch_hovered = true;
                self.last_pointer = [*x as f32, *y as f32];
                self.motion.disarm_collapse_300ms(&mut engine.motion, now_s);
                if state.notch_state != NotchState::Expanded
                    && !self.motion.stay_closed
                    && !self.card_up(sharing)
                {
                    self.motion.arm_expand_140ms(&mut engine.motion, now_s);
                    let popup_rects = self.context_menu.popup_rects();
                    let popup_bottom = self.context_menu.popup_bottom();
                    self.motion.set_hover_boost(
                        engine,
                        &mut self.shape,
                        session,
                        &state.settings,
                        self.last_resolved.width,
                        self.last_resolved.height,
                        self.last_resolved.radius,
                        self.last_resolved.scale,
                        self.last_resolved.mini,
                        true,
                        &popup_rects,
                        popup_bottom,
                    );
                }
            }
            HostEvent::PointerLeave(role) if *role == SurfaceRole::OverlayNotch => {
                if self.motion.is_pointer_exit_suppressed(now_s) {
                    return;
                }
                if !self.selftest_mode && state.settings.hide_notch {
                    return;
                }
                self.hovered = false;
                self.notify.notch_hovered = false;
                self.pointer_pressed = false;
                self.verity.on_pointer_exit_expanded();
                self.motion.disarm_expand_140ms(&mut engine.motion, now_s);
                let popup_rects = self.context_menu.popup_rects();
                let popup_bottom = self.context_menu.popup_bottom();
                self.motion.set_hover_boost(
                    engine,
                    &mut self.shape,
                    session,
                    &state.settings,
                    self.last_resolved.width,
                    self.last_resolved.height,
                    self.last_resolved.radius,
                    self.last_resolved.scale,
                    self.last_resolved.mini,
                    false,
                    &popup_rects,
                    popup_bottom,
                );
                let keep_typing = ToolsController::keep_open_for_typing(state);
                let clock_pinned = self.home.pinned_clock_open(
                    self.expanded_request || state.notch_state == NotchState::Expanded,
                );
                if !self.context_menu.is_open
                    && !keep_typing
                    && !clock_pinned
                    && !self.home.choosing_place
                {
                    self.motion.arm_collapse_300ms(&mut engine.motion, now_s);
                }
                if !self.held_achievements.is_empty()
                    && !self.hovered
                    && !self.expanded_request
                    && !self.notify.is_task_active()
                    && state.notch_state != NotchState::Expanded
                {
                    self.pending_commands
                        .push(NotchCommand::ShowAchievementsHeldBack);
                }
            }
            HostEvent::PointerMove { role, x, y } if *role == SurfaceRole::OverlayNotch => {
                let pt = [*x as f32, *y as f32];
                self.last_pointer = pt;
                self.motion.maybe_clear_stay_closed(pt);

                if self.drag_candidate {
                    let cur_left =
                        self.current_window_left_logical(session.as_deref(), &state.settings);
                    let dx = (cur_left + *x) - self.drag_start_x;
                    if !self.drag_active && dx.abs() >= DRAG_THRESHOLD_PX {
                        self.drag_active = true;
                    }
                    if self.drag_active
                        && let Some(sess) = session.as_deref_mut()
                        && let Some(mon) = NotchShape::chosen_screen(sess, &state.settings)
                    {
                        let scale = mon.scale.max(0.5);
                        let mon_left_logical = mon.bounds_px.x as f64 / scale;
                        let mon_w_logical = mon.bounds_px.width as f64 / scale;
                        let width_px = (self.shape.window_width * mon.scale).round() as i32;
                        let start_left = NotchPlacement::left(
                            mon.bounds_px.x,
                            mon.bounds_px.x + mon.bounds_px.width,
                            width_px,
                            Some(self.drag_start_pos),
                        ) as f64
                            / scale;
                        let avail = (mon_w_logical - self.shape.window_width).max(1.0);
                        let next_left = (start_left + dx)
                            .clamp(mon_left_logical, mon_left_logical + avail);
                        state.settings.notch_position =
                            Some(((next_left - mon_left_logical) / avail).clamp(0.0, 1.0));
                        // Leans against each step, not the whole way moved (`Position.cs:74-76`).
                        let last_left = self.motion.drag_last_left.replace(next_left);
                        if state.settings.jelly
                            && let Some(last) = last_left.filter(|l| (l - next_left).abs() > f64::EPSILON)
                        {
                            self.motion.lean_while_dragging(
                                engine,
                                &state.settings,
                                ((last - next_left) * 3.0).clamp(-18.0, 18.0),
                            );
                        }
                        self.shape.position_window(sess, &state.settings, dev_top);
                        return;
                    }
                }

                if state.notch_state == NotchState::Expanded
                    && let Some(scene) = engine.scene(SurfaceRole::OverlayNotch)
                {
                    self.verity.on_pointer_move_expanded(scene, *x);
                }
                engine.dispatch_pointer_move(SurfaceRole::OverlayNotch, *x as f32, *y as f32);
                if let Some(scene) = engine.scene_mut(SurfaceRole::OverlayNotch) {
                    self.notify.sync_row_hover(scene);
                }
                let cursor = engine.resolve_cursor(SurfaceRole::OverlayNotch, *x as f32, *y as f32);
                if let Some(sess) = session.as_deref_mut()
                    && let Some(win) = sess.window_mut(SurfaceRole::OverlayNotch)
                {
                    win.set_cursor(cursor);
                }
            }
            HostEvent::PointerDown {
                role,
                x,
                y,
                button,
                ..
            } if *role == SurfaceRole::OverlayNotch => {
                if *button == PointerButton::Right
                    && state.notch_state == NotchState::Expanded
                    && engine
                        .scene(SurfaceRole::OverlayNotch)
                        .is_some_and(|scene| self.verity.face_hit(scene, *x as f32, *y as f32))
                {
                    let root = self.shape.nodes.root;
                    let win_w = self.shape.window_width;
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.context_menu.open_custom_items(
                            &mut surf.scene,
                            session,
                            root,
                            &state.look,
                            *x,
                            *y,
                            win_w,
                            verity::verity_menu(),
                        );
                    }
                    state.menu_open = self.context_menu.is_open;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                    return;
                }
                if *button == PointerButton::Right {
                    self.context_menu.extras = context_menu::MenuExtras {
                        quiet_people: context_menu::quiet_people(
                            self.notify.inbox.messages(),
                            &state.settings.quiet_vips,
                        ),
                        access_hint: platform.notifications.access_hint().map(|hint| {
                            (hint, platform.notifications.access() == NotificationAccess::Denied)
                        }),
                    };
                    self.context_menu.replacements.push((
                        "timer",
                        timer::timer_menu(self.notify.countdown.as_ref(), Timestamp::now()),
                    ));
                    let root = self.shape.nodes.root;
                    let win_w = self.shape.window_width;
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.context_menu.open(
                            &mut surf.scene,
                            session,
                            root,
                            &state.look,
                            *x,
                            *y,
                            win_w,
                            &state.settings,
                            &self.monitors,
                            self.popups_muted,
                            self.notify
                                .countdown
                                .as_ref()
                                .is_some_and(|c| !c.paused()),
                        );
                    }
                    state.menu_open = self.context_menu.is_open;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                    return;
                }

                if self.context_menu.is_open && !self.context_menu.contains_point(*x as f32, *y as f32) {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.context_menu.close(&mut surf.scene);
                    }
                    state.menu_open = false;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                    return;
                }

                if state.settings.draggable
                    && !self.context_menu.is_open
                    && *button == PointerButton::Left
                    && *y >= 0.0
                    && *y <= DRAG_STRIP_HEIGHT
                {
                    self.drag_candidate = true;
                    self.drag_active = false;
                    self.motion.drag_last_left = None;
                    let cur_left =
                        self.current_window_left_logical(session.as_deref(), &state.settings);
                    self.drag_start_x = cur_left + *x;
                    self.drag_start_y = *y;
                    self.drag_before_pos = state.settings.notch_position;
                    self.drag_start_pos = state
                        .settings
                        .notch_position
                        .filter(|f| f.is_finite())
                        .unwrap_or(0.5);
                    self.motion.disarm_expand_140ms(&mut engine.motion, now_s);
                    self.motion.disarm_collapse_300ms(&mut engine.motion, now_s);
                    let popup_rects = self.context_menu.popup_rects();
                    let popup_bottom = self.context_menu.popup_bottom();
                    self.motion.set_hover_boost(
                        engine,
                        &mut self.shape,
                        session,
                        &state.settings,
                        self.last_resolved.width,
                        self.last_resolved.height,
                        self.last_resolved.radius,
                        self.last_resolved.scale,
                        self.last_resolved.mini,
                        false,
                        &popup_rects,
                        popup_bottom,
                    );
                }

                self.pointer_pressed = true;
                engine.dispatch_pointer_down(
                    SurfaceRole::OverlayNotch,
                    *x as f32,
                    *y as f32,
                    *button,
                );
                let dirty = self.drain_child_actions(
                    engine,
                    state,
                    platform,
                    sharing,
                    session,
                    dev_top,
                    now_s,
                );
                if dirty {
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            HostEvent::PointerUp { role, x, y, button } if *role == SurfaceRole::OverlayNotch => {
                self.pointer_pressed = false;
                if self.drag_candidate {
                    let was_dragging = self.drag_active;
                    self.drag_candidate = false;
                    self.drag_active = false;
                    self.motion.lean_while_dragging(engine, &state.settings, 0.0);
                    if was_dragging {
                        self.pending_commands.push(NotchCommand::SaveSettings);
                        let clock_pinned = self.home.pinned_clock_open(
                            self.expanded_request || state.notch_state == NotchState::Expanded,
                        );
                        if self.expanded_request && !self.hovered && !clock_pinned {
                            self.motion.arm_collapse_300ms(&mut engine.motion, now_s);
                        }
                        return;
                    }
                }
                let answered = self.click_answered(engine, *x, *y);
                engine.dispatch_pointer_up(
                    SurfaceRole::OverlayNotch,
                    *x as f32,
                    *y as f32,
                    *button,
                );
                if *button == PointerButton::Left && !answered {
                    self.click_on_island(engine, state, sharing, session, now_s);
                }
                if *button == PointerButton::Left
                    && state.notch_state == NotchState::Expanded
                    && self.media_eq.lyrics.card_visible
                    && let Some(surf) = engine.surfaces.get(&SurfaceRole::OverlayNotch)
                    && let Some(can_seek) = self.media_eq.info.as_ref().map(|i| i.can_seek)
                {
                    for node in surf.scene.hit_test_path(*x as f32, *y as f32).into_iter().rev() {
                        if let Some(target_ts) = self.media_eq.lyrics.seek_target_for_node(node, can_seek) {
                            self.media_eq.media.seek(target_ts);
                            break;
                        }
                    }
                }
                let _ = self.drain_child_actions(
                    engine,
                    state,
                    platform,
                    sharing,
                    session,
                    dev_top,
                    now_s,
                );
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            HostEvent::Wheel {
                role,
                x,
                y,
                dx,
                dy,
            } if *role == SurfaceRole::OverlayNotch => {
                engine.dispatch_wheel(
                    SurfaceRole::OverlayNotch,
                    *x as f32,
                    *y as f32,
                    *dx as f32,
                    *dy as f32,
                );
            }
            HostEvent::KeyDown {
                role,
                key,
                modifiers,
            } if *role == SurfaceRole::OverlayNotch => {
                if *key == KeyCode::Escape {
                    self.pointer_pressed = false;
                    if self.drag_candidate || self.drag_active {
                        self.drag_candidate = false;
                        self.drag_active = false;
                        state.settings.notch_position = self.drag_before_pos;
                        self.motion.lean_while_dragging(engine, &state.settings, 0.0);
                        if let Some(sess) = session.as_deref_mut() {
                            self.shape.position_window(sess, &state.settings, dev_top);
                        }
                        return;
                    }
                    if self.context_menu.is_open {
                        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                            self.context_menu.close(&mut surf.scene);
                        }
                        state.menu_open = false;
                        self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                        return;
                    }
                    if state.typing {
                        if self.home.choosing_place {
                            self.end_choosing_place(
                                engine, state, platform, sharing, session, dev_top, true, now_s,
                            );
                        } else {
                            // Escape gives the keyboard back and closes the notch (`AllowTyping`).
                            self.tools.end_typing(engine, state);
                            self.motion.record_closed_at(self.last_pointer);
                            self.expanded_request = false;
                            self.apply_state(
                                engine, state, platform, sharing, session, dev_top, true, now_s,
                            );
                        }
                        return;
                    }
                    if self.home.clock_view_open {
                        let media_ref = self.media_eq.info.as_deref();
                        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                            self.home.set_clock_view(
                                &mut surf.scene,
                                &state.settings,
                                &state.look,
                                false,
                                media_ref,
                            );
                        }
                        self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                        return;
                    }
                    self.motion.record_closed_at(self.last_pointer);
                    self.expanded_request = false;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                    return;
                }

                if state.typing {
                    state.typing_untouched = false;
                    if self.home.choosing_place {
                        match *key {
                            KeyCode::Down => {
                                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                                    self.home.weather_suggest.move_highlight(&mut surf.scene, 1);
                                }
                                return;
                            }
                            KeyCode::Up => {
                                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                                    self.home.weather_suggest.move_highlight(&mut surf.scene, -1);
                                }
                                return;
                            }
                            KeyCode::Enter => {
                                if let Some(place) = self.home.weather_suggest.highlighted_place() {
                                    state.settings.weather_place = Some(place.label);
                                    state.settings.weather_latitude = Some(place.latitude);
                                    state.settings.weather_longitude = Some(place.longitude);
                                    self.pending_commands.push(NotchCommand::SaveSettings);
                                    self.end_choosing_place(
                                        engine, state, platform, sharing, session, dev_top, true, now_s,
                                    );
                                    return;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(sess) = session.as_deref_mut() {
                        let mut bridge = crate::host::HostClipboardBridge(sess.clipboard());
                        let _ = engine.dispatch_key_down(
                            SurfaceRole::OverlayNotch,
                            *key,
                            *modifiers,
                            &mut bridge,
                        );
                    }
                }
            }
            HostEvent::ClipboardReady => {
                self.on_clipboard_ready(
                    engine, state, platform, sharing, session, dev_top, now_s,
                );
            }
            HostEvent::TextInput { role, text } if *role == SurfaceRole::OverlayNotch => {
                if state.typing {
                    state.typing_untouched = false;
                    let _ = engine.dispatch_text_input(SurfaceRole::OverlayNotch, text);
                }
            }
            HostEvent::Focused { role, focused } if *role == SurfaceRole::OverlayNotch => {
                if !focused {
                    self.pointer_pressed = false;
                    let mut changed = false;
                    if state.typing {
                        self.tools.end_typing(engine, state);
                        changed = true;
                    }
                    let clock_pinned = self.home.pinned_clock_open(
                        self.expanded_request || state.notch_state == NotchState::Expanded,
                    );
                    if !self.hovered && !clock_pinned && self.expanded_request {
                        self.expanded_request = false;
                        changed = true;
                    }
                    if changed {
                        self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                    }
                }
            }
            HostEvent::DragEnter { role, .. } | HostEvent::DragOver { role, .. }
                if *role == SurfaceRole::OverlayNotch =>
            {
                if !self.dragging_files {
                    self.dragging_files = true;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            HostEvent::DragLeave(role) if *role == SurfaceRole::OverlayNotch => {
                if self.dragging_files {
                    self.dragging_files = false;
                    self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
            }
            HostEvent::Drop { role, paths, .. } if *role == SurfaceRole::OverlayNotch => {
                self.dragging_files = false;
                let dropped: Vec<PathBuf> = paths.clone();
                if !dropped.is_empty() {
                    sharing.handle_dropped_paths(&dropped);
                }
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            HostEvent::MenuSelected { role, id } if *role == SurfaceRole::OverlayNotch => {
                self.context_menu.on_native_selected(id);
                state.menu_open = false;
                let _ = self.drain_child_actions(
                    engine,
                    state,
                    platform,
                    sharing,
                    session,
                    dev_top,
                    now_s,
                );
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            HostEvent::MenuClosed(role) if *role == SurfaceRole::OverlayNotch => {
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.context_menu.close(&mut surf.scene);
                }
                state.menu_open = false;
                self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
            }
            HostEvent::MonitorsChanged(monitors) => {
                self.monitors = monitors.clone();
                if let Some(sess) = session.as_deref_mut() {
                    self.shape.position_window(sess, &state.settings, dev_top);
                }
                self.apply_state(engine, state, platform, sharing, session, dev_top, false, now_s);
            }
            HostEvent::Resized { role, scale, .. } if *role == SurfaceRole::OverlayNotch => {
                self.shape.render_scale = (*scale).max(0.5);
                let popup_rects = self.context_menu.popup_rects();
                self.shape.update_hit_region(
                    engine,
                    self.last_resolved.width,
                    self.last_resolved.height,
                    self.last_resolved.scale,
                    &popup_rects,
                );
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn drain_child_actions(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) -> bool {
        let mut dirty = false;
        let now_utc = Timestamp::now();

        let pending_ocr = self
            .pending_ocr_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((ocr_path, text_opt)) = pending_ocr {
            self.apply_ocr_result(&ocr_path, text_opt, session, now_s, &mut engine.motion);
            dirty = true;
        }

        // 0. Context menu in-scene overlay picks + MenuCommand
        let root = self.shape.nodes.root;
        let win_w = self.shape.window_width;
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
            && self
                .context_menu
                .drain_in_scene_picks(&mut surf.scene, root, &state.look, win_w)
        {
            state.menu_open = self.context_menu.is_open;
            dirty = true;
        }
        for cmd in self.context_menu.take_commands() {
            dirty = true;
            match cmd {
                MenuCommand::ToggleTimer => self.toggle_timer_pause(&mut engine.motion, now_s),
                MenuCommand::Timer(pick) => self.pick_timer_menu(pick, &mut engine.motion, now_s),
                MenuCommand::VerityFeed => {
                    if let Some(scene) = engine.scene(SurfaceRole::OverlayNotch) {
                        self.verity.feed(scene);
                    }
                }
                MenuCommand::VerityPet => self.verity.pet(&mut engine.motion, now_utc, now_s),
                MenuCommand::Ai(pick) => {
                    if self.pick_ai(pick, engine, state, session) {
                        self.pending_commands.push(NotchCommand::SaveSettings);
                    }
                }
                MenuCommand::OpenSleepTimer => {
                    self.open_sleep_menu_popup(engine, state, session, now_utc);
                }
                MenuCommand::SetSleepMinutes(minutes) => {
                    if state.settings.media_controls
                        && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                        && self.media_eq.start_sleep(
                            &mut surf.scene,
                            &mut engine.motion,
                            &state.settings,
                            minutes,
                            now_utc,
                            now_s,
                        )
                    {
                        self.notify.show_peek(
                            "Sleep timer",
                            &format!("{minutes} min"),
                            3.0,
                            now_s,
                            &mut engine.motion,
                        );
                    }
                }
                MenuCommand::CancelSleep => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.media_eq.cancel_sleep(
                            &mut surf.scene,
                            &mut engine.motion,
                            &state.settings,
                            now_utc,
                            now_s,
                        );
                    }
                }
                MenuCommand::ToggleSleepMoon => {
                    state.settings.sleep_timer = !state.settings.sleep_timer;
                    self.pending_commands.push(NotchCommand::SaveSettings);
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.media_eq.show_sleep(&mut surf.scene, &state.settings, now_utc);
                    }
                }
                MenuCommand::BeamClipboardText => {
                    if let Some(sess) = session.as_deref() {
                        let privacy = sess.clipboard().read_privacy();
                        if privacy != ClipPrivacy::Keep {
                            self.notify.show_peek(
                                "That's private (a password?) – not beamed",
                                "",
                                3.5,
                                now_s,
                                &mut engine.motion,
                            );
                        } else if let Some(text) = sess.clipboard().read_text() {
                            if !text.trim().is_empty() {
                                self.expanded_request = false;
                                self.hovered = false;
                                self.notify.notch_hovered = false;
                            }
                            sharing.beam_text(&text);
                        } else {
                            sharing.beam_text("");
                        }
                    } else {
                        sharing.beam_text("");
                    }
                }
                MenuCommand::BeamReceiveCopiedCode => sharing.receive_copied_code(),
                MenuCommand::BeamReceivePhone => sharing.start_phone_receive(),
                MenuCommand::ToggleMutePopups => {
                    self.popups_muted = !self.popups_muted;
                    state.settings.mute_pop_outs = self.popups_muted;
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::OpenHubPage(page) => {
                    self.pending_commands.push(NotchCommand::OpenHubPage(page));
                }
                MenuCommand::ToggleAiButton => {
                    state.settings.ai_usage = !state.settings.ai_usage;
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::SetCollapsedSize(sz) => {
                    state.settings.collapsed_scale = context_menu::size_scale(&sz);
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::SetExpandedSize(sz) => {
                    state.settings.expanded_scale = context_menu::size_scale(&sz);
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::SetExpandedWidth(w) => {
                    state.settings.expanded_width = AppSettings::clamp_expanded_width(w as f64);
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::ToggleBounce => {
                    state.settings.bounce = !state.settings.bounce;
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::SelectDisplay(name) => {
                    state.settings.monitor = Some(name);
                    if let Some(sess) = session.as_deref_mut() {
                        self.shape.position_window(sess, &state.settings, dev_top);
                    }
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                MenuCommand::Quit => self.pending_commands.push(NotchCommand::Quit),
                other => {
                    self.on_menu_choice(other, engine, state, platform, sharing, session, dev_top, now_s)
                }
            }
        }

        self.tools.poll_mixer_changed(&mut engine.motion, now_s);
        self.poll_screenshots(&mut engine.motion, now_s);

        // 1. AI wing clicks (`OpenFromAiRing`); the launcher opens the chosen AI (`OpenAi`)
        if self.ai_wings.take_launcher_click() {
            dirty = true;
            self.open_ai_launcher(&state.settings, platform, &mut engine.motion, now_s);
        }
        let wing_clicked = self.ai_wings.take_wing_click();
        if wing_clicked {
            dirty = true;
            self.expanded_request = true;
            self.ai_wings.clear_wing_hot();
            if self.tools.active_tool != ActiveTool::Ai {
                self.tools.show_tool(
                    engine,
                    state,
                    &mut self.motion,
                    platform,
                    sharing,
                    &self.ai_wings,
                    session,
                    ActiveTool::Ai,
                    now_utc,
                    now_s,
                );
            }
        }

        // 2. BigClock flags
        {
            let flags = self
                .views
                .big_clock_flags
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let mut clock_changed = false;
            if flags.toggle_cust.swap(false, Ordering::AcqRel) {
                self.home.clock_customizing = !self.home.clock_customizing;
                clock_changed = true;
            }
            if flags.toggle_pin.swap(false, Ordering::AcqRel) {
                self.home.clock_pinned = !self.home.clock_pinned;
                clock_changed = true;
                if !self.home.clock_pinned && !self.hovered {
                    self.motion.arm_collapse_300ms(&mut engine.motion, now_s);
                }
            }
            if flags.toggle_secs.swap(false, Ordering::AcqRel) {
                state.settings.clock_show_seconds = !state.settings.clock_show_seconds;
                clock_changed = true;
            }
            if flags.toggle_date.swap(false, Ordering::AcqRel) {
                state.settings.clock_show_date = !state.settings.clock_show_date;
                clock_changed = true;
            }
            if flags.toggle_media.swap(false, Ordering::AcqRel) {
                state.settings.clock_show_media = !state.settings.clock_show_media;
                clock_changed = true;
            }
            if flags.cycle_style.swap(false, Ordering::AcqRel) {
                state.settings.clock_style =
                    BigClock::next_style(Some(&state.settings.clock_style)).to_string();
                clock_changed = true;
            }
            if let Some(color) = flags.pick_color.lock().unwrap_or_else(|e| e.into_inner()).take() {
                state.settings.clock_color = color;
                clock_changed = true;
            }
            if clock_changed {
                dirty = true;
                let media_ref = self.media_eq.info.as_deref();
                if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                    self.home.refresh_big_clock_style(
                        &mut surf.scene,
                        &state.settings,
                        &state.look,
                        media_ref,
                    );
                    self.home
                        .refresh_big_clock_media(&mut surf.scene, &state.settings, media_ref);
                }
                self.pending_commands.push(NotchCommand::SaveSettings);
            }
        }

        // 3. Home events
        for ev in self.home.drain_events() {
            dirty = true;
            match ev {
                HomeEvent::None => {}
                HomeEvent::OpenTool(tool) => {
                    self.tools.show_tool(
                        engine,
                        state,
                        &mut self.motion,
                        platform,
                        sharing,
                        &self.ai_wings,
                        session,
                        tool,
                        now_utc,
                        now_s,
                    );
                }
                HomeEvent::ToggleBigClock(open) => {
                    let media_ref = self.media_eq.info.as_deref();
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.home.set_clock_view(
                            &mut surf.scene,
                            &state.settings,
                            &state.look,
                            open,
                            media_ref,
                        );
                    }
                }
                HomeEvent::SaveSettings => {
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                HomeEvent::OpenWeatherPlacePrompt | HomeEvent::ChooseWeatherPlace => {
                    self.choose_place(engine, state, platform, sharing, session, dev_top, true, now_s);
                }
                HomeEvent::FocusWeatherInput(id) => {
                    self.tools.begin_typing(engine, state, session, id, false);
                }
                HomeEvent::WeatherInputChanged(txt) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.home.weather_suggest.on_input_changed(
                            &mut surf.scene,
                            &mut engine.motion,
                            &txt,
                            self.home.choosing_place,
                            now_s,
                        );
                    }
                }
                HomeEvent::SubmitWeatherPlace(text) => {
                    // A name alone has no weather: the first suggestion, or a search for it.
                    if let Some(place) = self.submit_weather_place(engine, &text) {
                        self.apply_weather_place(state, place);
                        self.end_choosing_place(
                            engine, state, platform, sharing, session, dev_top, true, now_s,
                        );
                    }
                }
                HomeEvent::ToggleAudioMute => {
                    platform.audio.toggle_mute();
                    if let Some((v, m)) = platform.audio.try_get_volume() {
                        self.notify.volume_level = v;
                        self.notify.volume_muted = m;
                    }
                }
                HomeEvent::SetVolume(v) => {
                    platform.audio.set_volume(v);
                    self.notify.volume_level = v;
                }
                HomeEvent::OpenBluetoothMenu => {
                    self.ask_bluetooth_menu(engine, state, platform, session);
                }
                HomeEvent::OpenOutputMenu => self.open_output_menu(engine, state, session),
                HomeEvent::ToggleBluetooth(addr) => {
                    self.toggle_bluetooth(platform, &addr);
                }
                HomeEvent::ShelfOpenPath(p) => {
                    // Close up, so the notch isn't in front of what opens (`ShelfChip`).
                    self.motion.record_closed_at(self.last_pointer);
                    self.expanded_request = false;
                    let path = std::path::Path::new(&p);
                    // A received file that could run is shown in its folder, never started.
                    if !path.exists() {
                        let name = holm_core::tools::shelf::Shelf::display_name(&p);
                        let title = format!("{}{name}", crate::l10n::L10n::t("Can't open "));
                        self.notify.show_peek(&title, "", 3.0, now_s, &mut engine.motion);
                    } else if !path.is_dir()
                        && holm_core::security::SecurityGuards::is_dangerous_received_file(Some(&p))
                    {
                        platform.shell.reveal(path);
                    } else {
                        platform.shell.open(path);
                    }
                }
                HomeEvent::ShelfRemovePath(p) => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    state.settings.shelf.retain(|x| x != &p);
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                HomeEvent::ShelfDragOut(paths) => {
                    let gone = self.drag_off_shelf(&paths, session);
                    if !gone.is_empty() {
                        self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                        holm_core::tools::shelf::Shelf::remove(
                            &mut state.settings.shelf,
                            gone.iter().map(String::as_str),
                        );
                        self.pending_commands.push(NotchCommand::SaveSettings);
                    }
                }
                HomeEvent::ShelfClear => {
                    // Only the shelf forgets them: the files stay where they are.
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    state.settings.shelf.clear();
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                HomeEvent::OpenFocumon => {
                    self.motion.record_closed_at(self.last_pointer);
                    self.expanded_request = false;
                    platform.shell.open(std::path::Path::new(holm_core::system::focumon::Focumon::APP_URL));
                }
                HomeEvent::BigClockMediaPrev => self.media_eq.media.previous(),
                HomeEvent::BigClockMediaPlayPause => self.media_eq.media.play_pause(),
                HomeEvent::BigClockMediaNext => self.media_eq.media.next(),
            }
        }

        // 4. Views events
        for target_id in self.views.take_picked_targets() {
            dirty = true;
            sharing.send_to_share_target(&target_id);
        }
        for act in self.views.take_actions() {
            dirty = true;
            match act {
                ViewAction::StopPhone => sharing.stop_phone(),
                ViewAction::CopyPhoneLink => {
                    let url = sharing
                        .phone_state()
                        .and_then(|s| s.url)
                        .or_else(|| self.views.current_phone_url().map(str::to_string));
                    if let (Some(sess), Some(u)) = (session.as_deref_mut(), url)
                        && sess.clipboard().set_text(&u)
                    {
                        self.notify
                            .show_peek("Link copied", "", 2.0, now_s, &mut engine.motion);
                    }
                }
                ViewAction::PhoneAnswer(accept) => {
                    sharing.answer_phone(accept);
                }
                ViewAction::CancelShare => {
                    self.dragging_files = false;
                    sharing.cancel_share();
                }
                ViewAction::CloseBigClock => {
                    let media_ref = self.media_eq.info.as_deref();
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.home.set_clock_view(
                            &mut surf.scene,
                            &state.settings,
                            &state.look,
                            false,
                            media_ref,
                        );
                    }
                }
                ViewAction::OpenSettingsBigClock => {
                    self.pending_commands
                        .push(NotchCommand::OpenHubPage("big_clock".into()));
                }
                ViewAction::SaveSettings => {
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
            }
        }

        // 5. Tools events
        for act in self.tools.drain_actions() {
            dirty = true;
            match act {
                ToolAction::ToggleTool(tool) => {
                    if tool == ActiveTool::ColorPicker {
                        self.pending_commands.push(NotchCommand::OpenColorPicker);
                    } else if tool == ActiveTool::None {
                        self.tools.show_tool(
                            engine,
                            state,
                            &mut self.motion,
                            platform,
                            sharing,
                            &self.ai_wings,
                            session,
                            ActiveTool::None,
                            now_utc,
                            now_s,
                        );
                    } else {
                        self.tools.show_tool(
                            engine,
                            state,
                            &mut self.motion,
                            platform,
                            sharing,
                            &self.ai_wings,
                            session,
                            tool,
                            now_utc,
                            now_s,
                        );
                    }
                }
                ToolAction::OpenColorPicker => {
                    self.pending_commands.push(NotchCommand::OpenColorPicker);
                }
                ToolAction::OpenSettings => {
                    self.pending_commands
                        .push(NotchCommand::OpenHubPage("settings".into()));
                }
                ToolAction::FocusTyping(box_node) => {
                    self.tools
                        .begin_typing(engine, state, session, box_node, false);
                }
                ToolAction::NotesChanged(txt) => {
                    self.tools
                        .on_notes_changed(&mut engine.motion, &mut state.settings, &txt, now_s);
                    engine
                        .motion
                        .set_timer(timers::TIMER_NOTES_SAVE_800MS, 0.8, true, now_s);
                }
                ToolAction::CalcInputChanged(txt) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools
                            .on_calc_input_changed(&mut surf.scene, &state.look, &txt);
                    }
                }
                ToolAction::CalcCopyResult => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                    {
                        self.tools
                            .copy_calc_result(&mut surf.scene, &state.look, sess.clipboard());
                    }
                }
                ToolAction::ClipRestore(key) => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                    {
                        self.tools.restore_clipboard_entry(
                            &mut surf.scene,
                            &state.look,
                            &key,
                            sess.clipboard(),
                            now_utc,
                        );
                    }
                }
                ToolAction::ClipRemove(key) => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools
                            .remove_clipboard_entry(&mut surf.scene, &state.look, &key, now_utc);
                    }
                }
                ToolAction::ClipClearAll => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools
                            .clear_clipboard_history(&mut surf.scene, &state.look, now_utc);
                    }
                }
                ToolAction::ReminderInputChanged(txt) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools
                            .on_reminder_input_changed(&mut surf.scene, &state.look, &txt, now_utc);
                    }
                }
                ToolAction::ReminderSubmit(txt) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                        && self.tools.add_reminder(
                            &mut surf.scene,
                            &mut state.settings,
                            &state.look,
                            &txt,
                            now_utc,
                        )
                    {
                        self.arm_reminders(&mut engine.motion, state.settings.reminders, now_s);
                        self.pending_commands.push(NotchCommand::SaveSettings);
                    }
                }
                ToolAction::ReminderDelete(id) => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                        && self.tools.remove_reminder(
                            &mut surf.scene,
                            &mut state.settings,
                            &state.look,
                            &id,
                            now_utc,
                            now_s,
                        )
                    {
                        self.arm_reminders(&mut engine.motion, state.settings.reminders, now_s);
                        self.pending_commands.push(NotchCommand::SaveSettings);
                    }
                }
                ToolAction::OpenChat => {
                    self.pending_commands
                        .push(NotchCommand::OpenHubPage("friends".into()));
                }
                ToolAction::MixerToggleMute(id) => {
                    let current_muted = self
                        .tools
                        .mixer_rows
                        .iter()
                        .find(|r| r.key == id)
                        .map(|r| r.muted)
                        .unwrap_or_else(|| {
                            platform
                                .app_volumes
                                .read()
                                .into_iter()
                                .find(|e| e.key == id)
                                .is_some_and(|e| e.muted)
                        });
                    platform.app_volumes.set_mute(&id, !current_muted);
                    self.tools
                        .refresh_mixer(engine, &*platform.app_volumes, &state.look);
                }
                ToolAction::MixerSetVolume(id, vol) => {
                    platform.app_volumes.set_volume(&id, vol);
                }
                ToolAction::BeamPickFiles => {
                    if let Some(sess) = session.as_deref_mut() {
                        state.file_picks.open(
                            sess,
                            Some(SurfaceRole::OverlayNotch),
                            &crate::host::FilePickerOptions {
                                title: "Choose files to Beam".into(),
                                allow_multiple: true,
                                filters: Vec::new(),
                            },
                            crate::host::FilePickPurpose::BeamFiles,
                        );
                    }
                }
                ToolAction::BeamReceivePhone => sharing.start_phone_receive(),
                ToolAction::BeamReceiveCode => sharing.receive_copied_code(),
            }
        }

        // 5b. Search, TOTP, and Calculator extras + background async polls
        for s_act in self.tools.search.drain_actions() {
            dirty = true;
            match s_act {
                SearchAction::FocusInput(id) => {
                    self.tools.begin_typing(engine, state, session, id, false);
                }
                SearchAction::QueryChanged => {}
                SearchAction::PickEngine(engine_id) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools.search.pick_engine(
                            &mut surf.scene,
                            &state.look,
                            &mut state.settings,
                            &engine_id,
                            state.typing,
                        );
                    }
                    self.pending_commands.push(NotchCommand::SaveSettings);
                }
                SearchAction::Submit => {
                    let outcome = if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        self.tools
                            .search
                            .run_search(&mut surf.scene, &state.settings, &*platform.shell)
                    } else {
                        SearchSubmitOutcome::Empty
                    };
                    if matches!(outcome, SearchSubmitOutcome::Opened(_)) {
                        self.motion.record_closed_at(self.last_pointer);
                        self.tools.end_typing(engine, state);
                        self.expanded_request = false;
                        self.hovered = false;
                    }
                }
            }
        }
        for t_act in self.tools.totp.drain_actions() {
            dirty = true;
            match t_act {
                TotpAction::OpenSettings => {
                    self.pending_commands
                        .push(NotchCommand::OpenHubPage("totp".into()));
                }
                TotpAction::CopyEntry(id) => {
                    let unix_s = now_utc.as_second();
                    let now_ms = (now_s.max(0.0) * 1000.0).round() as i64;
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                        && let Some(code) = self
                            .tools
                            .totp
                            .copy_entry_code(&mut surf.scene, &id, unix_s, now_ms)
                        && let Some(sess) = session.as_deref_mut()
                    {
                        let _ = sess.clipboard().set_text(&code);
                    }
                }
            }
        }
        for c_act in self.tools.calc_extra.drain_actions() {
            dirty = true;
            match c_act {
                CalculatorExtraAction::InsertScientific(key) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        let updated = if let Some(n) = surf.scene.nodes.get_mut(self.tools.calc_input)
                            && let holm_ui::NodeKind::TextInput(ref mut ti) = n.kind
                        {
                            let (next_txt, next_caret) =
                                calculator::insert_typed_calc_text(&ti.text, ti.caret_index, &key);
                            ti.text = next_txt.clone();
                            ti.caret_index = next_caret;
                            ti.selection_anchor = None;
                            ti.cached_layout = None;
                            surf.scene.mark_dirty(
                                self.tools.calc_input,
                                holm_ui::DirtyFlags::LAYOUT | holm_ui::DirtyFlags::PAINT,
                            );
                            Some(next_txt)
                        } else {
                            None
                        };
                        if let Some(txt) = updated {
                            self.tools
                                .on_calc_input_changed(&mut surf.scene, &state.look, &txt);
                        }
                    }
                    if state.typing {
                        engine.set_focus(SurfaceRole::OverlayNotch, Some(self.tools.calc_input));
                    }
                }
                CalculatorExtraAction::PressKeypad(key) => {
                    if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                        let res = self.tools.calc_extra.press(
                            &mut surf.scene,
                            &state.look,
                            &key,
                            self.tools.calc_hint,
                        );
                        self.tools.calc_result = res;
                    }
                }
                CalculatorExtraAction::CopyResult => {
                    if let Some(sess) = session.as_deref_mut()
                        && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
                    {
                        self.tools
                            .copy_calc_result(&mut surf.scene, &state.look, sess.clipboard());
                    }
                }
            }
        }

        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            if self.media_eq.lyrics.poll_pending(
                &mut surf.scene,
                &state.settings,
                self.media_eq.info.as_deref(),
            ) {
                dirty = true;
            }
            if self
                .home
                .weather_suggest
                .poll_pending(&mut surf.scene, self.home.choosing_place)
            {
                dirty = true;
            }
            if self.tools.totp.take_store_dirty() && self.tools.active_tool == ActiveTool::Totp {
                let unix_s = now_utc.as_second();
                let now_ms = (now_s.max(0.0) * 1000.0).round() as i64;
                self.tools.totp.show(
                    &mut surf.scene,
                    &state.look,
                    &mut engine.motion,
                    true,
                    now_s,
                    unix_s,
                    now_ms,
                );
                dirty = true;
            }
        }
        if let Some(place) = self.home.weather_suggest.take_accepted() {
            state.settings.weather_place = Some(place.label);
            state.settings.weather_latitude = Some(place.latitude);
            state.settings.weather_longitude = Some(place.longitude);
            self.pending_commands.push(NotchCommand::SaveSettings);
            self.end_choosing_place(
                engine, state, platform, sharing, session, dev_top, true, now_s,
            );
            dirty = true;
        }

        // 6. Media commands (sleep moon click / SleepMenu)
        if self.media_eq.drain_commands(
            now_s,
            &mut self.motion,
            engine,
            state.settings.animations,
        ) {
            dirty = true;
            if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
                self.media_eq
                    .show_sleep(&mut surf.scene, &state.settings, now_utc);
            }
            self.open_sleep_menu_popup(engine, state, session, now_utc);
        }

        // 7. Notify center actions
        for act in self.notify.take_actions() {
            dirty = true;
            match act {
                NotifyAction::OpenApp(id) => {
                    let _ = platform.shell.open_app(&id);
                }
                NotifyAction::OpenMessage(item) => {
                    self.open_message(&item, state, platform, now_s, &mut engine.motion);
                }
                NotifyAction::RevealPath(p) => platform.shell.reveal(&p),
                NotifyAction::OpenStorage => platform.shell.open_storage(),
                NotifyAction::DismissPopup => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    self.notify.popup_message = None;
                    self.notify.peek = None;
                }
                NotifyAction::MarkAppRead(app) => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    self.mark_messages_read(Some(&app), state);
                }
                NotifyAction::ClearAllNotifications => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    self.mark_messages_read(None, state);
                }
                NotifyAction::EjectDrive(id) => {
                    self.eject_drive(&id, platform, now_s, &mut engine.motion);
                }
                NotifyAction::ToggleMicMute => {
                    let next = !self.notify.mic_muted;
                    platform.sensors.set_microphone_mute(next);
                    self.notify.mic_muted = next;
                }
                NotifyAction::TimerStartPause => self.toggle_timer_pause(&mut engine.motion, now_s),
                NotifyAction::TimerReset => self.stop_timer(&mut engine.motion, now_s),
                NotifyAction::TimerAddMinute => {
                    self.add_timer_time(SignedDuration::from_mins(1), &mut engine.motion, now_s);
                }
                NotifyAction::OpenUpdater => self.pending_commands.push(NotchCommand::OpenUpdater),
                NotifyAction::InstallUpdate => {
                    self.expanded_request = false;
                    self.install_update(platform, sharing, now_s, &mut engine.motion);
                }
                NotifyAction::DismissUpdate => {
                    self.motion.hold_open_after_ui_rebuild(now_s, 250.0);
                    self.dismiss_update();
                }
                NotifyAction::TriggerOcr(path) => {
                    self.trigger_ocr(path, platform, session, now_s, &mut engine.motion);
                }
                NotifyAction::TaskButton(idx) => {
                    if self.tool_task_button(idx, state, now_s, &mut engine.motion)
                        || self.screenshot_task_button(idx, state, sharing, &mut engine.motion, now_s)
                    {
                        // A reminder, the timer or a screenshot: answered.
                    } else if self.handy_task_button(idx, engine, platform, now_s) {
                        // One of the Handy cards: answered.
                    } else if self.update_task_button(idx, platform, sharing, now_s, &mut engine.motion) {
                        // The "is available" card: answered.
                    } else if self.notify.active_task_tag() == Some("totp-import") {
                        let offer = self.pending_totp_offer.take();
                        self.notify.hide_task_with_motion(now_s, &mut engine.motion);
                        if idx == 0
                            && let Some(entries) = offer
                        {
                            let added = self.tools.totp.store.add_many(&entries);
                            let msg = if added.is_empty() {
                                if self.tools.totp.store.last_error().as_deref() == Some("full") {
                                    format!("You can store up to {} codes", TotpStore::MAX_ENTRIES)
                                } else {
                                    "Couldn't save the code securely".to_string()
                                }
                            } else if added.len() == 1 {
                                format!("Added {}", added[0].display_title())
                            } else {
                                format!("Added {} codes", added.len())
                            };
                            self.notify
                                .show_peek(&msg, "", 3.0, now_s, &mut engine.motion);
                        }
                    } else {
                        self.notify.handle_task_button_click(idx, now_s);
                    }
                }
                NotifyAction::TaskPicture => self.open_screenshot(platform, &mut engine.motion, now_s),
                NotifyAction::TaskExtraButton => {
                    if let Some(shot) = self.screenshot_for_text() {
                        // "Copy text" on a screenshot: read it on this computer (`CopyScreenshotTextAsync`).
                        self.reading_screenshot_text(&mut engine.motion, now_s);
                        self.trigger_ocr(shot, platform, session, now_s, &mut engine.motion);
                    } else {
                        self.notify.handle_task_extra_click(now_s);
                    }
                }
            }
        }

        // 8. Verity flags
        if self.verity.petted_flag.swap(false, Ordering::AcqRel) {
            self.verity.pet(&mut engine.motion, now_utc, now_s);
        }
        if self.verity.ate_flag.swap(false, Ordering::AcqRel) {
            state.settings.verity_fed_at = Some(now_utc.to_string());
            self.pending_commands.push(NotchCommand::SaveSettings);
        }

        dirty
    }

    /// Handles a system/UI volume change and updates expanded or closed-notch feedback.
    #[allow(clippy::too_many_arguments)]
    pub fn on_volume_changed(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        level: f32,
        muted: bool,
        animate: bool,
        now_s: f64,
    ) {
        self.notify.volume_level = level;
        self.notify.volume_muted = muted;
        self.notify
            .show_volume(level, muted, now_s, &mut engine.motion);
        self.apply_state(engine, state, platform, sharing, session, dev_top, animate, now_s);
    }

    /// Opens the inline weather location picker inside `clock_panel` (`NotchWindow.Weather.cs`).
    #[allow(clippy::too_many_arguments)]
    pub fn choose_place(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            self.home
                .choose_place(&mut surf.scene, &state.settings, &state.look);
        }
        self.tools
            .begin_typing(engine, state, session, self.home.weather_input, true);
        self.apply_state(engine, state, platform, sharing, session, dev_top, animate, now_s);
    }

    /// Closes the inline weather location picker and restores the media view if playing.
    #[allow(clippy::too_many_arguments)]
    pub fn end_choosing_place(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        animate: bool,
        now_s: f64,
    ) {
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            self.home
                .weather_suggest
                .clear(&mut surf.scene, &mut engine.motion, now_s);
            self.home
                .end_choosing_place(&mut surf.scene, &state.settings, &state.look);
        }
        self.tools.end_typing(engine, state);
        self.apply_state(engine, state, platform, sharing, session, dev_top, animate, now_s);
    }

    pub fn current_window_left_logical(
        &self,
        session: Option<&dyn HostSession>,
        settings: &AppSettings,
    ) -> f64 {
        let Some(sess) = session else {
            return 0.0;
        };
        let Some(mon) = NotchShape::chosen_screen(sess, settings) else {
            return 0.0;
        };
        let width_px = (self.shape.window_width * mon.scale).round() as i32;
        let left_px = NotchPlacement::left(
            mon.bounds_px.x,
            mon.bounds_px.x + mon.bounds_px.width,
            width_px,
            settings.notch_position,
        );
        left_px as f64 / mon.scale.max(0.5)
    }

    fn open_sleep_menu_popup(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        session: &mut Option<&mut dyn HostSession>,
        now_utc: Timestamp,
    ) {
        let root = self.shape.nodes.root;
        let win_w = self.shape.window_width;
        let sleep_running = self.media_eq.sleep_timer.running();
        let active_minutes = if sleep_running {
            let mins = (self.media_eq.sleep_timer.length().as_secs() / 60).max(0) as u32;
            (mins > 0).then_some(mins)
        } else {
            None
        };
        let rem_short = if sleep_running {
            Some(SleepTimer::short(self.media_eq.sleep_timer.remaining(now_utc)))
        } else {
            None
        };
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            let (ax, ay) = surf
                .scene
                .nodes
                .get(self.media_eq.sleep_btn_node)
                .filter(|n| n.window_rect.width > 0.0)
                .map(|n| {
                    (
                        n.window_rect.x as f64,
                        (n.window_rect.y + n.window_rect.height + 4.0) as f64,
                    )
                })
                .unwrap_or(((win_w - 170.0).max(16.0), 52.0));
            self.context_menu.open_sleep_menu(
                &mut surf.scene,
                session,
                root,
                &state.look,
                ax,
                ay,
                win_w,
                sleep_running,
                active_minutes,
                rem_short.as_deref(),
                state.settings.sleep_timer,
            );
            state.menu_open = self.context_menu.is_open;
        }
    }

    fn trigger_ocr(
        &mut self,
        path: PathBuf,
        platform: &PlatformServices,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
        motion: &mut holm_ui::MotionScheduler,
    ) {
        let rt = tokio::runtime::Handle::try_current()
            .ok()
            .filter(|h| h.runtime_flavor() != tokio::runtime::RuntimeFlavor::CurrentThread)
            .or_else(|| {
                self.runtime_handle
                    .as_ref()
                    .filter(|h| h.runtime_flavor() != tokio::runtime::RuntimeFlavor::CurrentThread)
                    .cloned()
            })
            .unwrap_or_else(|| ocr_fallback_runtime().clone());

        let screen = Arc::clone(&platform.screen);
        let out_slot = Arc::clone(&self.pending_ocr_result);
        let disp = Arc::clone(&self.dispatcher);
        let pair = Arc::new((Mutex::new((false, None::<Option<String>>)), Condvar::new()));
        let pair_bg = Arc::clone(&pair);
        let p_clone = path.clone();
        rt.spawn(async move {
            let res = screen.read_text_async(&p_clone).await;
            let mut g = pair_bg.0.lock().unwrap_or_else(|e| e.into_inner());
            if !g.0 {
                g.1 = Some(res);
                pair_bg.1.notify_one();
            } else {
                drop(g);
                *out_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((p_clone, res));
                disp.post(Box::new(|| {}));
            }
        });

        let wait_limit = std::time::Duration::from_millis(10);
        let (mut guard, _) = pair
            .1
            .wait_timeout_while(
                pair.0.lock().unwrap_or_else(|e| e.into_inner()),
                wait_limit,
                |state| state.1.is_none(),
            )
            .unwrap_or_else(|e| e.into_inner());
        if let Some(res) = guard.1.take() {
            drop(guard);
            self.apply_ocr_result(&path, res, session, now_s, motion);
        } else {
            guard.0 = true;
        }
    }

    fn apply_ocr_result(
        &mut self,
        path: &std::path::Path,
        res: Option<String>,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
        motion: &mut holm_ui::MotionScheduler,
    ) {
        // The screenshot's card, while it still shows, says what was found (`CopyScreenshotTextAsync`).
        if self.screenshot_for_text().as_deref() == Some(path) {
            let copied = res
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .is_some_and(|t| session.as_deref().is_some_and(|s| s.clipboard().set_text(t)));
            self.screenshot_text_read(path, res.as_deref(), copied, motion, now_s);
            return;
        }
        match res {
            None => {
                let hint = if cfg!(windows) {
                    "Add an OCR language"
                } else {
                    "Install tesseract to read text"
                };
                self.notify
                    .show_peek("OCR unavailable", hint, 3.5, now_s, motion);
            }
            Some(text) if text.trim().is_empty() => {
                self.notify
                    .show_peek("No text found", "", 3.0, now_s, motion);
            }
            Some(text) => {
                let lines = text.lines().count().max(1);
                let copied = session
                    .as_deref()
                    .is_some_and(|s| s.clipboard().set_text(&text));
                if copied {
                    let sub = if lines == 1 {
                        "1 line".to_string()
                    } else {
                        format!("{lines} lines")
                    };
                    self.notify
                        .show_peek("Text copied", &sub, 3.5, now_s, motion);
                } else {
                    self.notify.show_peek(
                        "Clipboard busy",
                        "Try again",
                        3.0,
                        now_s,
                        motion,
                    );
                }
            }
        }
    }

    /// Saves the note; the first one written unlocks its achievement (`SaveNotes`).
    fn save_notes(&mut self, engine: &mut UiEngine, state: &mut AppState, now_s: f64) {
        if self
            .tools
            .save_notes(&mut engine.motion, &mut state.settings, now_s)
        {
            let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
            if book.value(AchievementBook::NOTES) == 0 {
                let _ = book.add(AchievementBook::NOTES, 1);
            }
        }
    }

    pub fn open_from_ai_ring(&mut self, tool: AiTool) {
        self.ai_wings.ai_ring_hot = true;
        let _ = tool;
    }

    /// Applies updated `AppSettings` from Hub (`SettingsWindow` / `StartPage`) live onto `NotchWindow`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_saved_settings(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        state.inputs.mini_idle = state.settings.mini_idle;
        state.inputs.ai_usage = state.settings.ai_usage;
        state.inputs.ai_rings = state.settings.ai_rings;
        state.inputs.verity_closed =
            state.settings.show_verity && state.settings.verity_in_closed_notch;
        state.inputs.collapsed_scale = state.settings.collapsed_scale;
        state.inputs.expanded_scale = state.settings.expanded_scale;
        state.inputs.expanded_width = AppSettings::clamp_expanded_width(state.settings.expanded_width);
        state.inputs.closed_notch_messages = state.settings.closed_notch_messages;
        self.popups_muted = state.settings.mute_pop_outs;
        self.refresh_ai_launcher(engine, state);
        if state.settings.show_verity && !self.verity.was_on {
            // She moved in: her achievement (`SwitchVerity`), once per switch, not per pet.
            let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
            let _ = book.set(AchievementBook::VERITY, 1);
        }
        self.verity.was_on = state.settings.show_verity;
        // History off forgets everything it kept (`SetClipboardHistory`).
        if !state.settings.clipboard_history
            && !self.tools.clips.items().is_empty()
            && let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch)
        {
            self.tools
                .clear_clipboard_history(&mut surf.scene, &state.look, Timestamp::now());
        }
        if !self.selftest_mode {
            self.check_reminders(engine, state, platform, sharing.has_active_share(), now_s);
        }
        self.sync_screenshots(state, platform);
        if self.services_started {
            self.request_dictation(state.settings.dictation, false);
            self.reset_known_sensors(&state.settings);
        }

        if let Some((title, sub)) = self.hot_key.start(&state.settings, &*platform.hot_key) {
            self.notify
                .show_peek(&title, &sub, 5.0, now_s, &mut engine.motion);
        }
        if !self.selftest_mode {
            let hidden = self.hot_key.apply_hide_notch(
                &state.settings,
                state.inputs.hidden_for_fullscreen,
                now_s,
            );
            if let Some(w) = session
                .as_deref_mut()
                .and_then(|s| s.window_mut(SurfaceRole::OverlayNotch))
            {
                w.set_visible(!hidden);
            }
        }

        let layout = holm_core::layout::HomeLayout::read(&state.settings);
        let has_ai_usage = !self.ai_wings.snapshots.is_empty();
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::OverlayNotch) {
            self.tools.rebuild_toolbar(
                &mut surf.scene,
                &state.look,
                &state.settings,
                &layout,
                has_ai_usage,
            );
            if state.active_tool == ActiveTool::Calculator {
                let (kp, res) = self.tools.calc_extra.sync_layout(
                    &mut surf.scene,
                    &state.look,
                    &state.settings,
                    self.tools.calc_hint,
                );
                if kp {
                    self.tools.calc_result = res;
                }
            }
        }
        self.refresh_platform_once(&state.settings, platform);
        if let Some(sess) = session.as_deref_mut() {
            self.shape.position_window(sess, &state.settings, dev_top);
        }
        self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_clipboard_ready(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        self.on_clipboard_for_screenshot(state, platform, &mut engine.motion, now_s);
        let can_offer = !self.notify.is_task_active()
            && !state.inputs.hidden_for_fullscreen
            && !self.hot_key.hidden_by_choice(&state.settings);
        if !can_offer {
            return;
        }
        let Some(sess) = session.as_deref() else {
            return;
        };
        let privacy = sess.clipboard().read_privacy();
        let text = if privacy == ClipPrivacy::Keep {
            sess.clipboard().read_text()
        } else {
            None
        };
        if let Some(fresh) = self.tools.totp.check_clipboard_offer(
            &state.settings,
            privacy,
            text.as_deref(),
            can_offer,
        ) {
            let title = if fresh.len() == 1 {
                format!("Add {} to Authenticator?", fresh[0].display_title())
            } else {
                format!("Import {} 2FA codes?", fresh.len())
            };
            let detail = if fresh.len() == 1 {
                "2FA key found on the clipboard".to_string()
            } else {
                "Google Authenticator export found on the clipboard".to_string()
            };
            self.pending_totp_offer = Some(fresh);
            let noop_action: Arc<dyn Fn(String, usize) + Send + Sync> = Arc::new(|_, _| {});
            self.notify.show_task_card(
                "totp-import",
                &title,
                &detail,
                Some("Add"),
                Some("Not now"),
                None,
                None,
                None,
                None,
                Some(TOTP_GLYPH),
                Some(18.0),
                now_s,
                &mut engine.motion,
                noop_action,
            );
            self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_shortcut(
        &mut self,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        picked: holm_platform::HotKeyCombo,
        dev_top: i32,
        now_s: f64,
    ) {
        match self
            .hot_key
            .try_apply_shortcut(&mut state.settings, &*platform.hot_key, picked)
        {
            crate::windows::notch::hot_key::ShortcutApplyOutcome::Unchanged => {}
            crate::windows::notch::hot_key::ShortcutApplyOutcome::Applied { peek, .. } => {
                if let Some((title, sub)) = peek {
                    self.notify
                        .show_peek(&title, &sub, 4.0, now_s, &mut engine.motion);
                }
            }
            crate::windows::notch::hot_key::ShortcutApplyOutcome::Taken { peek, .. } => {
                self.notify
                    .show_peek(&peek.0, &peek.1, 5.0, now_s, &mut engine.motion);
            }
        }
        self.apply_state(engine, state, platform, sharing, session, dev_top, true, now_s);
    }
}

/// The dragged files that leave the shelf: every one the drop took (the app it went to moved
/// or copied it, as in C#), and any no longer on disk.
fn left_shelf(paths: &[String], outcome: DragOutcome, exists: impl Fn(&str) -> bool) -> Vec<String> {
    paths
        .iter()
        .filter(|p| outcome != DragOutcome::None || !exists(p))
        .cloned()
        .collect()
}

pub fn is_node_effectively_visible(scene: &holm_ui::Scene, mut cur: holm_ui::NodeId) -> bool {
    loop {
        let Some(n) = scene.nodes.get(cur) else {
            return false;
        };
        if !n.visible {
            return false;
        }
        match n.parent {
            Some(p) => cur = p,
            None => return true,
        }
    }
}

fn ocr_fallback_runtime() -> &'static tokio::runtime::Handle {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("holm-ocr")
            .enable_all()
            .build()
            .expect("ocr tokio runtime")
    })
    .handle()
}

#[cfg(test)]
mod shelf_drag_tests {
    use super::*;

    #[test]
    fn dragged_files_leave_the_shelf_once_dropped_or_gone() {
        let paths = vec!["a".to_string(), "b".to_string()];
        let exists = |p: &str| p == "a";
        assert_eq!(left_shelf(&paths, DragOutcome::Copy, exists), paths);
        assert_eq!(left_shelf(&paths, DragOutcome::Move, exists), paths);
        assert_eq!(left_shelf(&paths, DragOutcome::None, exists), vec!["b".to_string()]);
    }
}

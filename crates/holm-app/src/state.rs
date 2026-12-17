//! Application state model, 15 `NotchState` priority cascade, shape/hit-region geometry,
//! 8 `ActiveTool` variants, gated timer IDs, and M5a <-> M5b hook traits.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use holm_core::layout::{HomeLayout, NotchPlacement};
use holm_core::settings::AppSettings;
use holm_core::tools::achievements::AchievementBook;
use holm_platform::{HitRect, PlatformServices, UiDispatcher};
use holm_ui::{Look, NodeId, Scene, TextureStore};

pub const BASE_WIDTH: f64 = 560.0;
pub const EXPANDED_WIDTH: f64 = 520.0;
pub const MAX_EAR: f64 = 10.0;
pub const AI_WING_WIDTH: f64 = 48.0;
pub const VERITY_CLOSED_ROOM: f64 = 24.0;
pub const BADGE_LOGO_SIZE: f64 = 20.0;
pub const MEDIA_BADGE_LOGO_SIZE: f64 = 18.0;
pub const BADGE_LOGO_SPACING: f64 = 3.0;

pub const SCALE_MIN: f64 = 0.7;
pub const SCALE_MAX: f64 = 1.5;

/// Well-known `GatedTimer` IDs registered with `holm_ui::MotionScheduler`.
pub mod timers {
    pub const TIMER_LIVE_500MS: u64 = 1;
    pub const TIMER_MINUTE: u64 = 2;
    pub const TIMER_EQ_40MS: u64 = 3;
    pub const TIMER_GIF_40MS: u64 = 4;
    pub const TIMER_EXPAND_140MS: u64 = 5;
    pub const TIMER_COLLAPSE_300MS: u64 = 6;
    pub const TIMER_VOLUME_1600MS: u64 = 7;
    pub const TIMER_NOTES_SAVE_800MS: u64 = 8;
    pub const TIMER_TRIM_MEM: u64 = 9;
    pub const TIMER_UPDATE_2H: u64 = 10;
    pub const TIMER_AI_REFRESH: u64 = 11;
    pub const TIMER_VERITY_CALM: u64 = 12;
    pub const TIMER_HUB_GIF_40MS: u64 = 13;
    pub const TIMER_SOCIAL_1S: u64 = 14;
    pub const TIMER_LYRICS_60MS: u64 = 21;
    pub const TIMER_TOTP_1S: u64 = 22;
    pub const TIMER_WEATHER_SUGGEST_220MS: u64 = 23;
    pub const TIMER_HOTKEY_FADE_15MS: u64 = 24;
    pub const TIMER_HUB_TOTP_1S: u64 = 25;
    pub const TIMER_AI_SPIN_33MS: u64 = 26;
}

/// The 15 notch states ordered from lowest to highest display priority (`NotchWindow.cs:28, 296-310`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum NotchState {
    #[default]
    Idle,
    Badge,
    Focumon,
    Timer,
    Media,
    Download,
    Call,
    Dictation,
    Peek,
    Message,
    Volume,
    Phone,
    Task,
    Share,
    Expanded,
}

impl NotchState {
    pub const ALL: [Self; 15] = [
        Self::Idle,
        Self::Badge,
        Self::Focumon,
        Self::Timer,
        Self::Media,
        Self::Download,
        Self::Call,
        Self::Dictation,
        Self::Peek,
        Self::Message,
        Self::Volume,
        Self::Phone,
        Self::Task,
        Self::Share,
        Self::Expanded,
    ];

    /// Priority rank matching C# `ApplyState` ternary chain (`Expanded` = 15 highest, `Idle` = 1 lowest).
    pub const fn priority_rank(self) -> u8 {
        match self {
            Self::Expanded => 15,
            Self::Share => 14,
            Self::Task => 13,
            Self::Phone => 12,
            Self::Volume => 11,
            Self::Message => 10,
            Self::Peek => 9,
            Self::Dictation => 8,
            Self::Call => 7,
            Self::Download => 6,
            Self::Media => 5,
            Self::Timer => 4,
            Self::Focumon => 3,
            Self::Badge => 2,
            Self::Idle => 1,
        }
    }
}

/// The 10 productivity tools in the open notch toolbar (+ `None` for Home).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ActiveTool {
    #[default]
    None,
    Notes,
    Reminders,
    Calculator,
    Search,
    Totp,
    Clipboard,
    Mixer,
    Ai,
    Beam,
    ColorPicker,
}

impl ActiveTool {
    pub const PRODUCTIVITY_TOOLS: [Self; 10] = [
        Self::Notes,
        Self::Reminders,
        Self::Calculator,
        Self::Search,
        Self::Totp,
        Self::Clipboard,
        Self::Mixer,
        Self::Ai,
        Self::Beam,
        Self::ColorPicker,
    ];

    /// Returns `true` for the 9 tools that render inline inside the open notch page stack.
    /// `ColorPicker` closes the notch and opens the fullscreen `ColorPickerOverlay` instead.
    #[inline]
    pub const fn inline_page(self) -> bool {
        matches!(
            self,
            Self::Notes
                | Self::Reminders
                | Self::Calculator
                | Self::Search
                | Self::Totp
                | Self::Clipboard
                | Self::Mixer
                | Self::Ai
                | Self::Beam
        )
    }

    pub fn home_id(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Notes => Some(HomeLayout::NOTES),
            Self::Reminders => Some(HomeLayout::REMINDERS),
            Self::Calculator => Some(HomeLayout::CALCULATOR),
            Self::Search => Some(HomeLayout::SEARCH),
            Self::Totp => Some(HomeLayout::TOTP),
            Self::Clipboard => Some(HomeLayout::CLIPBOARD),
            Self::Mixer => Some(HomeLayout::MIXER),
            Self::Ai => Some(HomeLayout::AI),
            Self::Beam => Some(HomeLayout::BEAM),
            Self::ColorPicker => Some(HomeLayout::COLOR_PICKER),
        }
    }

    pub fn from_home_id(id: &str) -> Option<Self> {
        match id {
            HomeLayout::NOTES => Some(Self::Notes),
            HomeLayout::REMINDERS => Some(Self::Reminders),
            HomeLayout::CALCULATOR => Some(Self::Calculator),
            HomeLayout::SEARCH => Some(Self::Search),
            HomeLayout::TOTP => Some(Self::Totp),
            HomeLayout::CLIPBOARD => Some(Self::Clipboard),
            HomeLayout::MIXER => Some(Self::Mixer),
            HomeLayout::AI => Some(Self::Ai),
            HomeLayout::BEAM => Some(Self::Beam),
            HomeLayout::COLOR_PICKER => Some(Self::ColorPicker),
            _ => None,
        }
    }
}

/// Transient UI/system inputs evaluated by [`resolve_notch_state`].
#[derive(Debug, Clone, PartialEq)]
pub struct StateInputs {
    pub hovered: bool,
    pub sharing: bool,
    pub task_visible: bool,
    pub task_extra_visible: bool,
    pub phone_showing: bool,
    pub volume_peek: bool,
    pub peek_active: bool,
    pub peek_message: bool,
    pub dictating: bool,
    pub call_active: bool,
    pub download_active: bool,
    pub download_peek: bool,
    pub media_playing: bool,
    pub media_badge_logos: usize,
    pub timer_active: bool,
    pub has_focumon: bool,
    pub message_count: usize,
    pub has_update_notification: bool,
    pub browser_in_front: bool,
    pub hidden_for_fullscreen: bool,
    pub sensors_in_use: usize,
    pub expanded_desired_h: f64,
    pub share_desired_h: f64,
    pub ai_usage: bool,
    pub ai_rings: bool,
    pub ai_has_claude: bool,
    pub ai_has_codex: bool,
    pub verity_closed: bool,
    pub mini_idle: bool,
    pub instrument_look: bool,
    pub collapsed_scale: f64,
    pub expanded_scale: f64,
    pub expanded_width: f64,
    pub closed_notch_messages: bool,
    pub hide_notch: bool,
    pub screen_width: f64,
}

impl Default for StateInputs {
    fn default() -> Self {
        Self {
            hovered: false,
            sharing: false,
            task_visible: false,
            task_extra_visible: false,
            phone_showing: false,
            volume_peek: false,
            peek_active: false,
            peek_message: false,
            dictating: false,
            call_active: false,
            download_active: false,
            download_peek: false,
            media_playing: false,
            media_badge_logos: 0,
            timer_active: false,
            has_focumon: false,
            message_count: 0,
            has_update_notification: false,
            browser_in_front: false,
            hidden_for_fullscreen: false,
            sensors_in_use: 0,
            expanded_desired_h: 220.0,
            share_desired_h: 150.0,
            ai_usage: false,
            ai_rings: true,
            ai_has_claude: false,
            ai_has_codex: false,
            verity_closed: false,
            mini_idle: false,
            instrument_look: false,
            collapsed_scale: 1.0,
            expanded_scale: 1.0,
            expanded_width: EXPANDED_WIDTH,
            closed_notch_messages: true,
            hide_notch: false,
            screen_width: 1920.0,
        }
    }
}

/// Output of [`resolve_notch_state`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedNotchShape {
    pub state: NotchState,
    pub mini: bool,
    pub browser_mini: bool,
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    pub ear: f64,
    pub scale: f64,
    pub ai_left: bool,
    pub ai_right: bool,
    pub verity_room: f64,
}

/// Resolves active `NotchState`, `mini`/`browser_mini`, dimensions, AI wings, Verity room,
/// ear size, and display-clamped scale matching `NotchWindow.cs:296-373`.
pub fn resolve_notch_state(inputs: &StateInputs) -> ResolvedNotchShape {
    let mut target = if inputs.hovered {
        NotchState::Expanded
    } else if inputs.sharing {
        NotchState::Share
    } else if inputs.task_visible {
        NotchState::Task
    } else if inputs.phone_showing {
        NotchState::Phone
    } else if inputs.volume_peek {
        NotchState::Volume
    } else if inputs.peek_message {
        NotchState::Message
    } else if inputs.peek_active {
        NotchState::Peek
    } else if inputs.dictating {
        NotchState::Dictation
    } else if inputs.call_active {
        NotchState::Call
    } else if inputs.download_active && (inputs.download_peek || !inputs.media_playing) {
        NotchState::Download
    } else if inputs.media_playing {
        NotchState::Media
    } else if inputs.timer_active {
        NotchState::Timer
    } else if inputs.has_focumon {
        NotchState::Focumon
    } else if (inputs.closed_notch_messages && inputs.message_count > 0) || inputs.has_update_notification {
        NotchState::Badge
    } else {
        NotchState::Idle
    };

    let browser_mini = inputs.browser_in_front
        && !inputs.hidden_for_fullscreen
        && inputs.sensors_in_use == 0
        && matches!(
            target,
            NotchState::Idle
                | NotchState::Badge
                | NotchState::Media
                | NotchState::Timer
                | NotchState::Focumon
        );
    if browser_mini {
        target = NotchState::Idle;
    }

    let mini = browser_mini
        || (target == NotchState::Idle && inputs.mini_idle && inputs.sensors_in_use == 0);

    let (mut width, height, radius) = match target {
        NotchState::Expanded => (
            AppSettings::clamp_expanded_width(inputs.expanded_width),
            inputs.expanded_desired_h.max(0.0).ceil() + 18.0,
            32.0,
        ),
        NotchState::Share => (400.0, inputs.share_desired_h.max(0.0).ceil() + 6.0, 28.0),
        NotchState::Phone => (420.0, 160.0, 28.0),
        NotchState::Task => (if inputs.task_extra_visible { 490.0 } else { 420.0 }, 60.0, 26.0),
        NotchState::Volume => (250.0, 34.0, 17.0),
        NotchState::Peek => (320.0, 38.0, 19.0),
        NotchState::Message => (350.0, 54.0, 24.0),
        NotchState::Badge => (if inputs.instrument_look { 110.0 } else { 170.0 }, 30.0, 15.0),
        NotchState::Download => (330.0, 34.0, 17.0),
        NotchState::Media => (
            220.0
                + (inputs.media_badge_logos.saturating_sub(2) as f64)
                    * (MEDIA_BADGE_LOGO_SIZE + BADGE_LOGO_SPACING),
            32.0,
            16.0,
        ),
        NotchState::Call => (190.0, 32.0, 16.0),
        NotchState::Dictation => (190.0, 32.0, 16.0),
        NotchState::Timer => (170.0, 30.0, 15.0),
        NotchState::Focumon => (190.0, 30.0, 15.0),
        NotchState::Idle => {
            if mini {
                (96.0, 6.0, 3.0)
            } else {
                (150.0, 30.0, 15.0)
            }
        }
    };

    // PlaceAiWings (`NotchWindow.AiUsage.cs:238-257`)
    let ai_on = inputs.ai_usage
        && inputs.ai_rings
        && !mini
        && !inputs.hidden_for_fullscreen
        && (inputs.ai_has_claude || inputs.ai_has_codex)
        && matches!(
            target,
            NotchState::Idle
                | NotchState::Media
                | NotchState::Badge
                | NotchState::Timer
                | NotchState::Focumon
                | NotchState::Call
                | NotchState::Dictation
        );
    let ai_left = ai_on && inputs.ai_has_claude && inputs.ai_has_codex;
    let ai_right = ai_on;
    if ai_left {
        width += AI_WING_WIDTH;
    }
    if ai_right {
        width += AI_WING_WIDTH;
    }

    // VerityRoom (`NotchWindow.Verity.cs:138`)
    let verity_room = if inputs.verity_closed
        && !mini
        && matches!(target, NotchState::Idle | NotchState::Media)
    {
        VERITY_CLOSED_ROOM
    } else {
        0.0
    };
    width += verity_room;

    let raw_scale = if target == NotchState::Expanded {
        inputs.expanded_scale
    } else {
        inputs.collapsed_scale
    }
    .clamp(SCALE_MIN, SCALE_MAX);
    let scale = NotchPlacement::fit_scale(raw_scale, width + 2.0 * MAX_EAR, inputs.screen_width);
    let ear = if mini { 0.0 } else { MAX_EAR };

    ResolvedNotchShape {
        state: target,
        mini,
        browser_mini,
        width,
        height,
        radius,
        ear,
        scale,
        ai_left,
        ai_right,
        verity_room,
    }
}

/// Overshoot-safe native overlay height matching `NotchWindow.cs:618`.
#[inline]
pub fn needed_window_height(height: f64, scale: f64) -> f64 {
    (height.max(1.0) * scale.max(0.1) * 1.15).ceil() + 2.0
}

/// Preferred overlay window width accommodating custom expanded widths and scale factors.
#[inline]
pub fn overlay_window_width(expanded_width: f64, collapsed_scale: f64, expanded_scale: f64) -> f64 {
    let exp_w = AppSettings::clamp_expanded_width(expanded_width);
    let max_scale = collapsed_scale.max(expanded_scale).clamp(SCALE_MIN, SCALE_MAX);
    BASE_WIDTH
        .max((exp_w + 2.0 * MAX_EAR) * 1.12)
        .mul_add(max_scale, 0.0)
        .ceil()
}

/// Clickable hit-test rectangle matching `NotchWindow.cs:670-687`.
pub fn hit_region_rect(
    window_width: f64,
    shape_w: f64,
    shape_h: f64,
    notch_scale: f64,
    render_scale: f64,
) -> HitRect {
    let hit_w = (shape_w + 2.0 * MAX_EAR) * 1.12 * notch_scale;
    let hit_h = shape_h * notch_scale * 1.15 + 2.0;
    let rs = render_scale.max(0.5);
    let left = (((window_width - hit_w) / 2.0) * rs).floor() as i32;
    let right = (((window_width + hit_w) / 2.0) * rs).ceil() as i32;
    let height = (hit_h * rs).ceil().max(1.0) as i32;
    HitRect::new(left, 0, (right - left).max(1), height)
}

/// Shared runtime context passed to M5a/M5b hooks.
#[derive(Clone)]
pub struct AppContext {
    pub platform: PlatformServices,
    pub dispatcher: Arc<dyn UiDispatcher>,
    pub runtime_handle: Option<tokio::runtime::Handle>,
    pub gif_cache: Arc<holm_gif::GifCache>,
    pub achievements: Arc<Mutex<AchievementBook>>,
    pub settings: AppSettings,
    pub selftest_mode: bool,
}

impl AppContext {
    pub fn new(platform: PlatformServices, dispatcher: Arc<dyn UiDispatcher>) -> Self {
        Self {
            platform,
            dispatcher,
            runtime_handle: None,
            gif_cache: Arc::new(holm_gif::GifCache::new()),
            achievements: Arc::new(Mutex::new(AchievementBook::new(None))),
            settings: AppSettings::default(),
            selftest_mode: false,
        }
    }
}

/// Modal dialog request emitted by M5b social/account hooks for `SettingsWindow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubDialogRequest {
    pub kind_tag: String,
    pub title: String,
    pub message: String,
    pub buttons: Vec<(String, usize)>,
}

/// Snapshot of active PhoneShare state rendered in the notch `Phone` view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhoneUiSnapshot {
    pub visible: bool,
    pub title: String,
    pub subtitle: String,
    pub status: String,
    pub hint: String,
    pub url: Option<String>,
    pub asking: bool,
    pub ask_title: String,
    pub ask_subtitle: String,
}

/// Single destination entry in the notch `Share` drop-target view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareTargetEntry {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub glyph: Option<String>,
    pub color_hex: Option<String>,
    pub online: bool,
    pub is_friend: bool,
}

/// Snapshot of active `Share` drop-target state rendered in the notch `Share` view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShareUiSnapshot {
    pub visible: bool,
    pub title: String,
    pub hint: String,
    pub targets: Vec<ShareTargetEntry>,
}

/// UI-thread commands emitted by M5b social, account, and streaming services.
#[derive(Debug, Clone, PartialEq)]
pub enum SocialCommand {
    ShowPeek {
        glyph: Option<String>,
        title: String,
        subtitle: String,
        duration_s: f64,
    },
    ShowTask {
        tag: String,
        title: String,
        detail: String,
        extra_label: Option<String>,
        primary_label: Option<String>,
        secondary_label: Option<String>,
        auto_hide_s: Option<f64>,
    },
    HideTask,
    HideTaskIfTag(String),
    PlayIncomingFileWav,
    VerityCheer,
    OpenHubPage(String),
    ShowHubDialog(HubDialogRequest),
    RefreshHubBadges,
    RefreshHubView,
    SyncSettingsToUi(Box<AppSettings>),
    SettingsMutated,
    CopyToClipboard(String),
    PickFiles {
        title: String,
        multiple: bool,
        tag: String,
    },
    OpenStreamViewer {
        friend_key: String,
        friend_name: String,
        initials: Option<String>,
        color_hex: Option<String>,
    },
    OpenStreamBadge,
    CloseStreamBadge,
    StreamViewerEnded(String),
    UpdateStreamMask,
    PhoneUiUpdated,
    ShareUiUpdated,
    RequestNotchApply,
}

/// M5a <-> M5b hook trait for Beam, PhoneShare, Friends, Chat, and Activity.
pub trait SharingHooks: Send + Sync {
    fn start(&mut self, _ctx: &AppContext) {}
    fn stop(&mut self) {}
    fn has_pending_phone(&self) -> bool {
        false
    }
    fn has_active_share(&self) -> bool {
        false
    }
    fn unread_chat_count(&self) -> usize {
        0
    }
    fn incoming_friend_requests(&self) -> usize {
        0
    }
    fn build_beam_page(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn build_phone_view(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn build_share_view(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn build_hub_social_page(&mut self, _key: &str, _scene: &mut Scene, _parent: NodeId) -> bool {
        false
    }
    fn start_phone_receive(&mut self) {}
    fn stop_phone(&mut self) {}
    fn open_chat(&mut self, _friend_key: Option<&str>) {}
    fn receive_copied_code(&mut self) {}
    fn handle_dropped_paths(&mut self, _paths: &[PathBuf]) {}
    fn active_gif_players(&self) -> Vec<holm_ui::GifPlayer> {
        Vec::new()
    }
    fn set_hub_active(&mut self, _active: bool, _now_ms: u64) {}
    fn on_hub_page_shown(&mut self, _key: &str) {}
    /// Re-render the shown friends page's lists in place (never rebuild it).
    fn refresh_hub_social_page(&mut self) {}
    /// Our own friends public key, for the sidebar card's dev/admin rank.
    fn my_public_key(&self) -> Option<String> {
        None
    }
    fn on_hub_closed(&mut self) {}
    fn has_profile_draft_changes(&self) -> bool {
        false
    }
    fn apply_profile_draft(&mut self, _settings: &mut AppSettings) {}
    fn merge_owned_settings(&self, _ui_settings: &mut AppSettings) {}
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        Vec::new()
    }
    fn tick_gifs(&mut self, _now_ms: u64, _textures: &mut TextureStore) -> bool {
        false
    }
    fn on_settings_saved(&mut self, _settings: &AppSettings) {}
    fn on_task_action(&mut self, _tag: &str, _action_index: usize) {}
    fn on_files_picked(&mut self, _tag: &str, _paths: Vec<PathBuf>) {}
    fn on_clipboard_changed(&mut self, _text: &str) {}
    fn phone_state(&self) -> Option<PhoneUiSnapshot> {
        None
    }
    fn share_state(&self) -> Option<ShareUiSnapshot> {
        None
    }
    fn answer_phone(&mut self, _accept: bool) {}
    fn stop_phone_share(&mut self) {}
    fn beam_text(&mut self, _text: &str) {}
    fn on_tick(&mut self, _now_ms: u64) {}
    /// `on_tick` has a deadline to check, so the loop wakes each second for it.
    fn needs_tick(&self) -> bool {
        false
    }
    /// The notch is hidden (by choice or for fullscreen): calls are declined, nobody sees them ring.
    fn set_notch_hidden(&mut self, _hidden: bool) {}
    fn step_hub_scene(
        &mut self,
        _scene: &mut Scene,
        _textures: &mut TextureStore,
        _now_ms: u64,
    ) -> bool {
        false
    }
    fn send_to_share_target(&mut self, _target_id: &str) {}
    fn cancel_share(&mut self) {}
    fn report_clipboard_result(&mut self, _ok: bool) {}
    fn set_my_activity(&mut self, _activity: Option<holm_core::sharing::FriendActivity>) {}
    fn active_call_window(
        &self,
    ) -> Option<Arc<crate::social::call_window::CallWindowController>> {
        None
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoSharingHooks;
impl SharingHooks for NoSharingHooks {}

/// M5a <-> M5b hook trait for Account vault & Firebase sync.
pub trait AccountHooks: Send + Sync {
    fn start(&mut self, _ctx: &AppContext) {}
    fn stop(&mut self) {}
    fn build_account_page(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn sync_now(&mut self) {}
    fn account_email(&self) -> Option<String> {
        None
    }
    fn sign_out(&mut self) {}
    fn delete_account(&mut self) {}
    fn choose_identity(&mut self, _use_account: bool) {}
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        Vec::new()
    }
    fn on_local_settings_change(&mut self) {}
    fn on_settings_saved(&mut self, _settings: &AppSettings) {}
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoAccountHooks;
impl AccountHooks for NoAccountHooks {}

/// M5a <-> M5b hook trait for screen streaming viewer & outgoing badge.
pub trait StreamHooks: Send + Sync {
    fn is_streaming(&self) -> bool {
        false
    }
    fn stop_stream(&mut self) {}
    fn build_stream_viewer(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn build_stream_badge(&mut self, _scene: &mut Scene, _parent: NodeId) {}
    fn viewer_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn poll_badge_dirty(&mut self) -> bool {
        false
    }
    fn has_reconnecting_viewers(&self) -> bool {
        false
    }
    fn drain_viewer_frames(&mut self) -> Vec<Vec<u8>> {
        Vec::new()
    }
    fn take_viewer_reconnecting(&mut self) -> Option<String> {
        None
    }
    fn take_viewer_ended(&mut self) -> Option<String> {
        None
    }
    fn on_viewer_closed(&mut self) {}
    fn poll_ui_commands(&mut self) -> Vec<SocialCommand> {
        Vec::new()
    }
    fn set_capture_mask_rects(&mut self, _rects: Vec<(i32, i32, i32, i32)>) {}
    fn start_stream_to_friend(&mut self, _friend_key: &str) {}
    fn respond_stream_offer(&mut self, _friend_key: &str, _accept: bool) {}
    fn on_tick(&mut self, _now_s: f64) {}
    /// `on_tick` has a deadline to check, so the loop wakes each second for it.
    fn needs_tick(&self) -> bool {
        false
    }
    fn set_capture_area(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn configure_capture_exclusion(&mut self, _windows: &[holm_platform::NativeWindow]) -> bool {
        false
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoStreamHooks;
impl StreamHooks for NoStreamHooks {}

/// Mutable application state owned by the UI thread.
pub struct AppState {
    pub settings: AppSettings,
    pub look: Look,
    pub notch_state: NotchState,
    pub active_tool: ActiveTool,
    pub inputs: StateInputs,
    pub typing: bool,
    pub typing_untouched: bool,
    pub menu_open: bool,
    pub mini: bool,
    /// File pickers that are open; their answers come as `HostEvent::FilesPicked`.
    pub file_picks: crate::host::FilePicks,
}

impl AppState {
    pub fn from_settings(settings: AppSettings) -> Self {
        let look = Look::from_settings(&settings);
        let inputs = StateInputs {
            mini_idle: settings.mini_idle,
            ai_usage: settings.ai_usage,
            ai_rings: settings.ai_rings,
            verity_closed: settings.show_verity && settings.verity_in_closed_notch,
            instrument_look: look.instrument,
            collapsed_scale: settings.collapsed_scale,
            expanded_scale: settings.expanded_scale,
            expanded_width: AppSettings::clamp_expanded_width(settings.expanded_width),
            closed_notch_messages: settings.closed_notch_messages,
            hide_notch: settings.hide_notch,
            ..Default::default()
        };

        Self {
            settings,
            look,
            notch_state: NotchState::Idle,
            active_tool: ActiveTool::None,
            inputs,
            typing: false,
            typing_untouched: false,
            menu_open: false,
            mini: false,
            file_picks: crate::host::FilePicks::default(),
        }
    }

    pub fn resolve_shape(&self) -> ResolvedNotchShape {
        resolve_notch_state(&self.inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_state_15_priorities_match_csharp_order() {
        // Verify all 15 variants exist and priority ordering is strictly increasing.
        assert_eq!(NotchState::ALL.len(), 15);
        for pair in NotchState::ALL.windows(2) {
            assert!(pair[0].priority_rank() < pair[1].priority_rank());
        }

        // Start with everything enabled and turn off one by one from highest to lowest.
        let mut inp = StateInputs {
            hovered: true,
            sharing: true,
            task_visible: true,
            phone_showing: true,
            volume_peek: true,
            peek_active: true,
            peek_message: true,
            dictating: true,
            call_active: true,
            download_active: true,
            download_peek: true,
            media_playing: true,
            timer_active: true,
            has_focumon: true,
            message_count: 2,
            ..Default::default()
        };

        assert_eq!(resolve_notch_state(&inp).state, NotchState::Expanded);
        inp.hovered = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Share);
        inp.sharing = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Task);
        inp.task_visible = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Phone);
        inp.phone_showing = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Volume);
        inp.volume_peek = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Message);
        inp.peek_message = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Peek);
        inp.peek_active = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Dictation);
        inp.dictating = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Call);
        inp.call_active = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Download);
        // Download without download_peek yields to Media when media is playing.
        inp.download_peek = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Media);
        // Media off -> Download shows again.
        inp.media_playing = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Download);
        inp.download_active = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Timer);
        inp.timer_active = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Focumon);
        inp.has_focumon = false;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Badge);
        inp.message_count = 0;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Idle);
        inp.has_update_notification = true;
        assert_eq!(resolve_notch_state(&inp).state, NotchState::Badge);
    }

    #[test]
    fn shape_dimensions_browser_mini_ai_wings_verity_and_hit_rect() {
        // Idle normal vs mini
        let idle = resolve_notch_state(&StateInputs::default());
        assert_eq!((idle.width, idle.height, idle.radius, idle.ear), (150.0, 30.0, 15.0, 10.0));
        assert!(!idle.mini);

        let mini_idle = resolve_notch_state(&StateInputs {
            mini_idle: true,
            ..Default::default()
        });
        assert!(mini_idle.mini);
        assert_eq!(
            (mini_idle.width, mini_idle.height, mini_idle.radius, mini_idle.ear),
            (96.0, 6.0, 3.0, 0.0)
        );

        // Sensors in use prevents mini_idle and browser_mini
        let sensor_idle = resolve_notch_state(&StateInputs {
            mini_idle: true,
            browser_in_front: true,
            sensors_in_use: 1,
            ..Default::default()
        });
        assert!(!sensor_idle.mini);
        assert!(!sensor_idle.browser_mini);
        assert_eq!(sensor_idle.width, 150.0);

        // browser_mini collapses Media/Badge/Timer/Focumon/Idle to mini Idle, but NOT Call/Peek/Expanded
        let browser_media = resolve_notch_state(&StateInputs {
            browser_in_front: true,
            media_playing: true,
            ..Default::default()
        });
        assert!(browser_media.browser_mini);
        assert!(browser_media.mini);
        assert_eq!(browser_media.state, NotchState::Idle);
        assert_eq!((browser_media.width, browser_media.height), (96.0, 6.0));

        let browser_call = resolve_notch_state(&StateInputs {
            browser_in_front: true,
            call_active: true,
            ..Default::default()
        });
        assert!(!browser_call.browser_mini);
        assert_eq!(browser_call.state, NotchState::Call);
        assert_eq!((browser_call.width, browser_call.height, browser_call.radius), (190.0, 32.0, 16.0));

        // Media badge logo expansion (>2 logos adds 21px each)
        let media4 = resolve_notch_state(&StateInputs {
            media_playing: true,
            media_badge_logos: 4,
            ..Default::default()
        });
        assert_eq!(media4.width, 220.0 + 2.0 * 21.0);

        // Task normal vs extra
        let task1 = resolve_notch_state(&StateInputs {
            task_visible: true,
            ..Default::default()
        });
        assert_eq!((task1.width, task1.height, task1.radius), (420.0, 60.0, 26.0));
        let task2 = resolve_notch_state(&StateInputs {
            task_visible: true,
            task_extra_visible: true,
            ..Default::default()
        });
        assert_eq!((task2.width, task2.height, task2.radius), (490.0, 60.0, 26.0));

        // Badge instrument vs classic
        let badge_inst = resolve_notch_state(&StateInputs {
            message_count: 1,
            instrument_look: true,
            ..Default::default()
        });
        assert_eq!(badge_inst.width, 110.0);
        let badge_classic = resolve_notch_state(&StateInputs {
            message_count: 1,
            instrument_look: false,
            ..Default::default()
        });
        assert_eq!(badge_classic.width, 170.0);

        // AI wings (+48 one side, +96 both sides) + Verity (+24 on Idle|Media)
        let one_wing = resolve_notch_state(&StateInputs {
            ai_usage: true,
            ai_rings: true,
            ai_has_claude: true,
            verity_closed: true,
            ..Default::default()
        });
        assert!(!one_wing.ai_left);
        assert!(one_wing.ai_right);
        assert_eq!(one_wing.verity_room, 24.0);
        assert_eq!(one_wing.width, 150.0 + 48.0 + 24.0);

        let two_wings = resolve_notch_state(&StateInputs {
            ai_usage: true,
            ai_rings: true,
            ai_has_claude: true,
            ai_has_codex: true,
            ..Default::default()
        });
        assert!(two_wings.ai_left);
        assert!(two_wings.ai_right);
        assert_eq!(two_wings.width, 150.0 + 96.0);

        // Needed window height & hit region
        assert_eq!(needed_window_height(30.0, 1.0), 37.0);
        assert_eq!(needed_window_height(300.0, 1.0), 347.0);
        let hr = hit_region_rect(560.0, 150.0, 30.0, 1.0, 2.0);
        assert_eq!(hr.y, 0);
        assert!(hr.width > 0);
        assert_eq!(hr.height, 73);
    }

    #[test]
    fn active_tools_and_noop_hooks_contract() {
        assert_eq!(ActiveTool::PRODUCTIVITY_TOOLS.len(), 10);
        let inline_count = ActiveTool::PRODUCTIVITY_TOOLS
            .iter()
            .filter(|t| t.inline_page())
            .count();
        assert_eq!(inline_count, 9);
        assert!(ActiveTool::Search.inline_page());
        assert!(ActiveTool::Totp.inline_page());
        assert!(!ActiveTool::ColorPicker.inline_page());
        assert!(!ActiveTool::None.inline_page());
        assert_eq!(ActiveTool::None.home_id(), None);
        assert_eq!(ActiveTool::from_home_id("unknown"), None);
        assert_eq!(ActiveTool::Search.home_id(), Some(HomeLayout::SEARCH));
        assert_eq!(ActiveTool::Totp.home_id(), Some(HomeLayout::TOTP));

        for &tool in &ActiveTool::PRODUCTIVITY_TOOLS {
            let id = tool.home_id().expect("productivity tool has home_id");
            assert_eq!(ActiveTool::from_home_id(id), Some(tool));
        }

        // ExpandedWidth clamping & closed_notch_messages gating
        let wide = resolve_notch_state(&StateInputs {
            hovered: true,
            expanded_width: 950.0,
            ..Default::default()
        });
        assert_eq!(wide.width, AppSettings::MAX_EXPANDED_WIDTH);
        let hidden_msg_badge = resolve_notch_state(&StateInputs {
            message_count: 3,
            closed_notch_messages: false,
            ..Default::default()
        });
        assert_eq!(hidden_msg_badge.state, NotchState::Idle);
        let upd_badge = resolve_notch_state(&StateInputs {
            message_count: 3,
            closed_notch_messages: false,
            has_update_notification: true,
            ..Default::default()
        });
        assert_eq!(upd_badge.state, NotchState::Badge);

        let sharing = NoSharingHooks;
        assert!(!sharing.has_pending_phone());
        assert!(!sharing.has_active_share());
        assert_eq!(sharing.unread_chat_count(), 0);
        assert_eq!(sharing.incoming_friend_requests(), 0);

        let stream = NoStreamHooks;
        assert!(!stream.is_streaming());
        let _acc = NoAccountHooks;
    }
}

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::diag::Diag;
use crate::security::SecurityGuards;

static READ_ONLY: AtomicBool = AtomicBool::new(false);
pub static TEST_READ_ONLY_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static SAVE_GATE: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
type SavedCallback = Arc<dyn Fn() + Send + Sync>;
type ScopedSavedCallback = (PathBuf, SavedCallback);
static SAVED_CALLBACKS: LazyLock<Mutex<Vec<SavedCallback>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));
static SCOPED_SAVED_CALLBACKS: LazyLock<Mutex<Vec<ScopedSavedCallback>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Default quick reactions matching `ChatReaction.Defaults`.
pub const DEFAULT_QUICK_REACTIONS: &[&str] = &["❤️", "😂", "😮", "😢", "😡", "👍"];

/// Default `WinterFeature` bitmask matching C# `Winter.Defaults` (`0xFFEF`, bits 0..=3 and 5..=15).
pub const DEFAULT_WINTER_FEATURES: u32 = 0xFFEF;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReadToast {
    #[serde(default)]
    pub id: u32,
    #[serde(default, deserialize_with = "null_as_default")]
    pub app: String,
    #[serde(default)]
    pub utc_ticks: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Reminder {
    #[serde(default = "new_guid_n", deserialize_with = "null_as_guid")]
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub text: String,
    #[serde(default = "default_min_datetime", deserialize_with = "null_as_min_datetime")]
    pub due: String,
}

impl Default for Reminder {
    fn default() -> Self {
        Self {
            id: new_guid_n(),
            text: String::new(),
            due: default_min_datetime(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct QueuedSend {
    #[serde(default = "new_guid_n", deserialize_with = "null_as_guid")]
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub friend_key: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub friend_name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub paths: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub text: bool,
    #[serde(default = "default_min_datetime", deserialize_with = "null_as_min_datetime")]
    pub queued_utc: String,
    #[serde(default)]
    pub asked_utc: Option<String>,
    #[serde(default)]
    pub noted_utc: Option<String>,
}

impl Default for QueuedSend {
    fn default() -> Self {
        Self {
            id: new_guid_n(),
            friend_key: String::new(),
            friend_name: String::new(),
            paths: Vec::new(),
            text: false,
            queued_utc: default_min_datetime(),
            asked_utc: None,
            noted_utc: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Friend {
    #[serde(default, deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub topic: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub key: String,
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub added_by_request_id: Option<String>,
    #[serde(default)]
    pub picture: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub profile_sent: Option<String>,
    /// Safety number the user explicitly verified for this friend (persisted key pinning).
    #[serde(default)]
    pub verified_safety_number: Option<String>,
    /// Unix time when the user pinned/verified this friend's public key.
    #[serde(default)]
    pub key_pinned_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct OwnInvite {
    #[serde(default, deserialize_with = "null_as_default")]
    pub code: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub proof: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub expires: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PendingFriendRequest {
    #[serde(default, deserialize_with = "null_as_default")]
    pub request_id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub card: Friend,
    #[serde(default, deserialize_with = "null_as_default")]
    pub sent: i64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub by_invite: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub language: String,
    pub animations: bool,
    pub winter_sidebar_hat: bool,
    pub winter_features: u32,
    pub winter_sleigh_seen: Option<String>,
    pub bounce: bool,
    pub bounce_level: f64,
    pub jelly: bool,
    pub show_verity: bool,
    pub verity_in_closed_notch: bool,
    pub verity_fed_at: Option<String>,
    pub reactive_equalizer: bool,
    pub mini_idle: bool,
    pub draggable: bool,
    pub notch_position: Option<f64>,
    pub hide_over_browsers: bool,
    pub media_controls: bool,
    pub check_for_updates_automatically: bool,
    pub monitor: Option<String>,
    pub ai: Option<String>,
    pub ai_path: Option<String>,
    pub messages: bool,
    pub muted_apps: Vec<String>,
    pub read_toasts: Vec<ReadToast>,
    pub quiet_hours: bool,
    pub mute_pop_outs: bool,
    pub quiet_from: String,
    pub quiet_until: String,
    pub quiet_vips: Vec<String>,
    pub downloads: bool,
    pub vpn: bool,
    pub privacy: bool,
    pub calls: bool,
    pub pause_for_calls: bool,
    pub shelf: Vec<String>,
    pub screenshots: bool,
    pub screenshot_text: bool,
    pub sleep_timer: bool,
    pub notes: bool,
    pub note_text: String,
    pub reminders: bool,
    pub reminder_list: Vec<Reminder>,
    pub calculator: bool,
    pub calculator_keypad: bool,
    pub calculator_scientific: bool,
    pub web_search: bool,
    pub search_engine: String,
    pub clipboard_history: bool,
    pub totp: bool,
    pub app_volume: bool,
    pub clear_passwords: bool,
    pub color_picker: bool,
    pub focumon: bool,
    pub home_sections: Vec<String>,
    pub home_hidden: Vec<String>,
    pub home_swapped: Vec<String>,
    pub home_tools: Vec<String>,
    pub home_hidden_tools: Vec<String>,
    pub caps_lock: bool,
    pub all_notifications: bool,
    pub teams_popups: bool,
    pub spotify_popups: bool,
    pub closed_notch_messages: bool,
    pub expanded_width: f64,
    pub notch_only_popups: bool,
    pub dictation: bool,
    pub hot_key: bool,
    pub hot_key_combo: String,
    pub hide_notch: bool,
    pub disk_warning: bool,
    pub disk_warned: bool,
    pub usb_drives: bool,
    pub connectivity: bool,
    pub weather: bool,
    pub sky_colors: bool,
    pub instrument_look: bool,
    pub design: String,
    pub accent_color: String,
    pub ai_usage: bool,
    pub ai_rings: bool,
    pub clock_show_seconds: bool,
    pub clock_show_date: bool,
    pub clock_show_media: bool,
    pub clock_style: String,
    pub clock_color: String,
    pub weather_auto_location: bool,
    pub weather_place: Option<String>,
    pub weather_latitude: Option<f64>,
    pub weather_longitude: Option<f64>,
    pub beam: bool,
    pub relay: Option<String>,
    pub achievement_popups: bool,
    pub share_activity: bool,
    pub chat_popups: bool,
    pub quick_reactions: Vec<String>,
    pub recent_gifs: Vec<String>,
    pub gif_search_key: Option<String>,
    pub waves: bool,
    pub send_folders: bool,
    pub beam_text: bool,
    pub send_later: bool,
    pub send_queue: Vec<QueuedSend>,
    pub collapsed_scale: f64,
    pub expanded_scale: f64,
    pub profile_name: Option<String>,
    pub profile_status: Option<String>,
    pub profile_color: Option<String>,
    pub profile_picture: Option<String>,
    pub friends: Vec<Friend>,
    pub friends_topic: Option<String>,
    pub friends_key: Option<String>,
    pub friends_server: Option<String>,
    pub friends_since: Option<i64>,
    pub friends_relay: bool,
    /// Opt-in compatibility for legacy pre-1.18 friends on unauthenticated ntfy.sh; off by default.
    pub allow_legacy_ntfy: bool,
    /// Canonical P-256 public keys of peers blocked locally; all notes from them are dropped immediately.
    pub blocked_keys: Vec<String>,
    pub friends_relay_since: Option<i64>,
    pub friends_seen: Vec<String>,
    pub friends_seen_times: Vec<i64>,
    pub device_id: Option<String>,
    pub friend_invites: Vec<OwnInvite>,
    pub pending_friend_requests: Vec<PendingFriendRequest>,
    pub incoming_friend_requests: Vec<PendingFriendRequest>,
    pub account_offered: bool,
    pub account_hidden: bool,
    pub lyrics: bool,
    pub settings_lock_enabled: bool,
    pub settings_lock_hash: Option<String>,
    /// Preserves unknown JSON keys (e.g. future fields or legacy settings) across load/save.
    pub extra_fields: BTreeMap<String, Value>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: "system".to_string(),
            animations: true,
            winter_sidebar_hat: true,
            winter_features: DEFAULT_WINTER_FEATURES,
            winter_sleigh_seen: None,
            bounce: true,
            bounce_level: 1.0,
            jelly: false,
            show_verity: false,
            verity_in_closed_notch: false,
            verity_fed_at: None,
            reactive_equalizer: true,
            mini_idle: false,
            draggable: false,
            notch_position: None,
            hide_over_browsers: false,
            media_controls: true,
            check_for_updates_automatically: true,
            monitor: None,
            ai: Some("claude".to_string()),
            ai_path: None,
            messages: true,
            muted_apps: Vec::new(),
            read_toasts: Vec::new(),
            quiet_hours: false,
            mute_pop_outs: false,
            quiet_from: "22:00".to_string(),
            quiet_until: "07:00".to_string(),
            quiet_vips: Vec::new(),
            downloads: true,
            vpn: true,
            privacy: true,
            calls: true,
            pause_for_calls: true,
            shelf: Vec::new(),
            screenshots: true,
            screenshot_text: true,
            sleep_timer: true,
            notes: true,
            note_text: String::new(),
            reminders: true,
            reminder_list: Vec::new(),
            calculator: true,
            calculator_keypad: false,
            calculator_scientific: false,
            web_search: true,
            search_engine: "google".to_string(),
            clipboard_history: true,
            totp: true,
            app_volume: true,
            clear_passwords: true,
            color_picker: true,
            focumon: true,
            home_sections: Vec::new(),
            home_hidden: Vec::new(),
            home_swapped: Vec::new(),
            home_tools: Vec::new(),
            home_hidden_tools: Vec::new(),
            caps_lock: true,
            all_notifications: false,
            teams_popups: true,
            spotify_popups: false,
            closed_notch_messages: true,
            expanded_width: Self::DEFAULT_EXPANDED_WIDTH,
            notch_only_popups: false,
            dictation: false,
            hot_key: true,
            hot_key_combo: "Ctrl+H".to_string(),
            hide_notch: false,
            disk_warning: true,
            disk_warned: false,
            usb_drives: true,
            connectivity: true,
            weather: true,
            sky_colors: true,
            instrument_look: false,
            design: String::new(),
            accent_color: String::new(),
            ai_usage: true,
            ai_rings: true,
            clock_show_seconds: true,
            clock_show_date: true,
            clock_show_media: true,
            clock_style: "light".to_string(),
            clock_color: "white".to_string(),
            weather_auto_location: true,
            weather_place: None,
            weather_latitude: None,
            weather_longitude: None,
            beam: true,
            relay: None,
            achievement_popups: true,
            share_activity: true,
            chat_popups: true,
            quick_reactions: DEFAULT_QUICK_REACTIONS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            recent_gifs: Vec::new(),
            gif_search_key: None,
            waves: true,
            send_folders: true,
            beam_text: true,
            send_later: true,
            send_queue: Vec::new(),
            collapsed_scale: 1.0,
            expanded_scale: 1.0,
            profile_name: None,
            profile_status: None,
            profile_color: None,
            profile_picture: None,
            friends: Vec::new(),
            friends_topic: None,
            friends_key: None,
            friends_server: None,
            friends_since: None,
            friends_relay: false,
            allow_legacy_ntfy: false,
            blocked_keys: Vec::new(),
            friends_relay_since: None,
            friends_seen: Vec::new(),
            friends_seen_times: Vec::new(),
            device_id: None,
            friend_invites: Vec::new(),
            pending_friend_requests: Vec::new(),
            incoming_friend_requests: Vec::new(),
            account_offered: false,
            account_hidden: false,
            lyrics: false,
            settings_lock_enabled: false,
            settings_lock_hash: None,
            extra_fields: BTreeMap::new(),
        }
    }
}

impl AppSettings {
    pub const DEFAULT_EXPANDED_WIDTH: f64 = 520.0;
    pub const MIN_EXPANDED_WIDTH: f64 = 420.0;
    pub const MAX_EXPANDED_WIDTH: f64 = 820.0;

    pub fn clamp_expanded_width(width: f64) -> f64 {
        if width.is_finite() && width > 0.0 {
            width.clamp(Self::MIN_EXPANDED_WIDTH, Self::MAX_EXPANDED_WIDTH)
        } else {
            Self::DEFAULT_EXPANDED_WIDTH
        }
    }

    pub fn file_path() -> PathBuf {
        Diag::folder().join("settings.json")
    }

    pub fn is_read_only() -> bool {
        READ_ONLY.load(Ordering::Relaxed)
    }

    pub fn set_read_only(read_only: bool) {
        READ_ONLY.store(read_only, Ordering::Relaxed);
    }

    pub fn test_read_only_lock() -> &'static Mutex<()> {
        &TEST_READ_ONLY_LOCK
    }

    pub fn on_saved(cb: impl Fn() + Send + Sync + 'static) {
        SAVED_CALLBACKS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Arc::new(cb));
    }

    pub fn on_saved_in(folder: PathBuf, cb: impl Fn() + Send + Sync + 'static) {
        let normalized = normalize_settings_folder(&folder);
        SCOPED_SAVED_CALLBACKS
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((normalized, Arc::new(cb)));
    }

    pub fn load() -> Self {
        Self::load_in(&Diag::folder())
    }

    pub fn load_in(folder: &Path) -> Self {
        if folder.exists() && SecurityGuards::ensure_private_directory(folder).is_err() {
            return Self::default();
        }
        let path = folder.join("settings.json");
        if !path.exists() && !SecurityGuards::is_link(&path) {
            return Self::default();
        }
        if SecurityGuards::is_link(&path) {
            Diag::log_in(folder, "Settings path is a symlink, using defaults");
            return Self::default();
        }
        SecurityGuards::set_private_permissions(&path);
        match fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<Self>(json.trim_start_matches('\u{feff}')) {
                Ok(settings) => settings,
                Err(e) => {
                    Diag::log_in(
                        folder,
                        &format!("Settings unreadable, kept as settings.json.corrupt: {e}"),
                    );
                    Self::backup_corrupt(&path);
                    Self::default()
                }
            },
            Err(e) => {
                Diag::log_in(
                    folder,
                    &format!("Settings unreadable, kept as settings.json.corrupt: {e}"),
                );
                Self::backup_corrupt(&path);
                Self::default()
            }
        }
    }

    fn backup_corrupt(path: &Path) {
        if SecurityGuards::is_link(path) {
            return;
        }
        let mut corrupt_os = OsString::from(path.as_os_str());
        corrupt_os.push(".corrupt");
        let corrupt_path = PathBuf::from(corrupt_os);
        if SecurityGuards::is_link(&corrupt_path) {
            return;
        }
        if let Ok(bytes) = fs::read(path) {
            let _ = SecurityGuards::write_private_file(&corrupt_path, &bytes);
        }
    }

    pub fn save(&self) {
        self.save_in(&Diag::folder());
    }

    pub fn save_in(&self, folder: &Path) {
        if Self::is_read_only() {
            return;
        }
        {
            let _guard = SAVE_GATE.lock().unwrap_or_else(|p| p.into_inner());
            let path = folder.join("settings.json");
            let json = match serde_json::to_string(self) {
                Ok(j) => j,
                Err(e) => {
                    Diag::log_in(folder, &format!("Settings save: {e}"));
                    return;
                }
            };
            if let Err(e) = SecurityGuards::ensure_private_directory(folder) {
                Diag::log_in(folder, &format!("Settings save: {}", e.kind()));
                return;
            }
            if let Err(e) = SecurityGuards::write_private_text(&path, &json) {
                Diag::log_in(folder, &format!("Settings save: {}", e.kind()));
                return;
            }
        }
        let cbs: Vec<SavedCallback> = {
            let mut list: Vec<SavedCallback> = SAVED_CALLBACKS
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .map(Arc::clone)
                .collect();
            let normalized = normalize_settings_folder(folder);
            let scoped = SCOPED_SAVED_CALLBACKS
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            for (registered_folder, cb) in scoped.iter() {
                if *registered_folder == normalized {
                    list.push(Arc::clone(cb));
                }
            }
            list
        };
        for cb in cbs {
            cb();
        }
    }
}

fn normalize_settings_folder(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };

    let mut lexical = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(p) => lexical.push(p.as_os_str()),
            Component::RootDir => lexical.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(lexical.components().next_back(), Some(Component::Normal(_))) {
                    lexical.pop();
                } else if !lexical.has_root() {
                    lexical.push(comp.as_os_str());
                }
            }
            Component::Normal(c) => lexical.push(c),
        }
    }

    let mut probe = lexical.clone();
    let mut tail = Vec::new();
    loop {
        if let Ok(canon) = fs::canonicalize(&probe) {
            let mut resolved = canon;
            for seg in tail.into_iter().rev() {
                resolved.push(seg);
            }
            return resolved;
        }
        let Some(name) = probe.file_name().map(OsStr::to_os_string) else {
            break;
        };
        tail.push(name);
        if !probe.pop() {
            break;
        }
    }
    lexical
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct AppSettingsWireIn {
    #[serde(deserialize_with = "null_as_default")]
    language: String,
    animations: bool,
    winter_sidebar_hat: bool,
    winter_features: u32,
    winter_sleigh_seen: Option<String>,
    bounce: bool,
    bounce_level: f64,
    jelly: bool,
    show_verity: bool,
    verity_in_closed_notch: bool,
    verity_fed_at: Option<String>,
    reactive_equalizer: bool,
    mini_idle: bool,
    draggable: bool,
    notch_position: Option<f64>,
    hide_over_browsers: bool,
    media_controls: bool,
    check_for_updates_automatically: bool,
    monitor: Option<String>,
    ai: Option<String>,
    ai_path: Option<String>,
    #[serde(rename = "TeamsMessages")]
    messages: bool,
    #[serde(deserialize_with = "null_as_default")]
    muted_apps: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    read_toasts: Vec<ReadToast>,
    quiet_hours: bool,
    mute_pop_outs: bool,
    #[serde(deserialize_with = "null_as_default")]
    quiet_from: String,
    #[serde(deserialize_with = "null_as_default")]
    quiet_until: String,
    #[serde(deserialize_with = "null_as_default")]
    quiet_vips: Vec<String>,
    downloads: bool,
    vpn: bool,
    privacy: bool,
    calls: bool,
    pause_for_calls: bool,
    #[serde(deserialize_with = "null_as_default")]
    shelf: Vec<String>,
    screenshots: bool,
    screenshot_text: bool,
    sleep_timer: bool,
    notes: bool,
    #[serde(deserialize_with = "null_as_default")]
    note_text: String,
    reminders: bool,
    #[serde(deserialize_with = "null_as_default")]
    reminder_list: Vec<Reminder>,
    calculator: bool,
    calculator_keypad: bool,
    calculator_scientific: bool,
    web_search: bool,
    #[serde(deserialize_with = "null_as_default")]
    search_engine: String,
    clipboard_history: bool,
    totp: bool,
    app_volume: bool,
    clear_passwords: bool,
    color_picker: bool,
    focumon: bool,
    #[serde(deserialize_with = "null_as_default")]
    home_sections: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    home_hidden: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    home_swapped: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    home_tools: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    home_hidden_tools: Vec<String>,
    caps_lock: bool,
    all_notifications: bool,
    teams_popups: bool,
    spotify_popups: bool,
    closed_notch_messages: bool,
    expanded_width: f64,
    notch_only_popups: bool,
    dictation: bool,
    hot_key: bool,
    #[serde(deserialize_with = "null_as_default")]
    hot_key_combo: String,
    hide_notch: bool,
    disk_warning: bool,
    disk_warned: bool,
    usb_drives: bool,
    connectivity: bool,
    weather: bool,
    sky_colors: bool,
    instrument_look: bool,
    #[serde(deserialize_with = "null_as_default")]
    design: String,
    #[serde(deserialize_with = "null_as_default")]
    accent_color: String,
    ai_usage: bool,
    ai_rings: bool,
    clock_show_seconds: bool,
    clock_show_date: bool,
    clock_show_media: bool,
    #[serde(deserialize_with = "null_as_default")]
    clock_style: String,
    #[serde(deserialize_with = "null_as_default")]
    clock_color: String,
    weather_auto_location: bool,
    weather_place: Option<String>,
    weather_latitude: Option<f64>,
    weather_longitude: Option<f64>,
    #[serde(rename = "AirDrop")]
    beam: bool,
    relay: Option<String>,
    achievement_popups: bool,
    share_activity: bool,
    chat_popups: bool,
    #[serde(deserialize_with = "null_as_default")]
    quick_reactions: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    recent_gifs: Vec<String>,
    gif_search_key: Option<String>,
    waves: bool,
    send_folders: bool,
    beam_text: bool,
    send_later: bool,
    #[serde(deserialize_with = "null_as_default")]
    send_queue: Vec<QueuedSend>,
    #[serde(deserialize_with = "non_null_opt_f64")]
    collapsed_scale: Option<f64>,
    #[serde(deserialize_with = "non_null_opt_f64")]
    expanded_scale: Option<f64>,
    #[serde(rename = "Scale")]
    scale: Option<f64>,
    profile_name: Option<String>,
    profile_status: Option<String>,
    profile_color: Option<String>,
    profile_picture: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    friends: Vec<Friend>,
    friends_topic: Option<String>,
    friends_key: Option<String>,
    friends_server: Option<String>,
    friends_since: Option<i64>,
    friends_relay: bool,
    allow_legacy_ntfy: bool,
    #[serde(deserialize_with = "null_as_default")]
    blocked_keys: Vec<String>,
    friends_relay_since: Option<i64>,
    #[serde(deserialize_with = "null_as_default")]
    friends_seen: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    friends_seen_times: Vec<i64>,
    device_id: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    friend_invites: Vec<OwnInvite>,
    #[serde(deserialize_with = "null_as_default")]
    pending_friend_requests: Vec<PendingFriendRequest>,
    #[serde(deserialize_with = "null_as_default")]
    incoming_friend_requests: Vec<PendingFriendRequest>,
    account_offered: bool,
    account_hidden: bool,
    lyrics: bool,
    settings_lock_enabled: bool,
    settings_lock_hash: Option<String>,
    #[serde(flatten)]
    extra_fields: BTreeMap<String, Value>,
}

impl Default for AppSettingsWireIn {
    fn default() -> Self {
        let d = AppSettings::default();
        Self {
            language: d.language,
            animations: d.animations,
            winter_sidebar_hat: d.winter_sidebar_hat,
            winter_features: d.winter_features,
            winter_sleigh_seen: d.winter_sleigh_seen,
            bounce: d.bounce,
            bounce_level: d.bounce_level,
            jelly: d.jelly,
            show_verity: d.show_verity,
            verity_in_closed_notch: d.verity_in_closed_notch,
            verity_fed_at: d.verity_fed_at,
            reactive_equalizer: d.reactive_equalizer,
            mini_idle: d.mini_idle,
            draggable: d.draggable,
            notch_position: d.notch_position,
            hide_over_browsers: d.hide_over_browsers,
            media_controls: d.media_controls,
            check_for_updates_automatically: d.check_for_updates_automatically,
            monitor: d.monitor,
            ai: d.ai,
            ai_path: d.ai_path,
            messages: d.messages,
            muted_apps: d.muted_apps,
            read_toasts: d.read_toasts,
            quiet_hours: d.quiet_hours,
            mute_pop_outs: d.mute_pop_outs,
            quiet_from: d.quiet_from,
            quiet_until: d.quiet_until,
            quiet_vips: d.quiet_vips,
            downloads: d.downloads,
            vpn: d.vpn,
            privacy: d.privacy,
            calls: d.calls,
            pause_for_calls: d.pause_for_calls,
            shelf: d.shelf,
            screenshots: d.screenshots,
            screenshot_text: d.screenshot_text,
            sleep_timer: d.sleep_timer,
            notes: d.notes,
            note_text: d.note_text,
            reminders: d.reminders,
            reminder_list: d.reminder_list,
            calculator: d.calculator,
            calculator_keypad: d.calculator_keypad,
            calculator_scientific: d.calculator_scientific,
            web_search: d.web_search,
            search_engine: d.search_engine,
            clipboard_history: d.clipboard_history,
            totp: d.totp,
            app_volume: d.app_volume,
            clear_passwords: d.clear_passwords,
            color_picker: d.color_picker,
            focumon: d.focumon,
            home_sections: d.home_sections,
            home_hidden: d.home_hidden,
            home_swapped: d.home_swapped,
            home_tools: d.home_tools,
            home_hidden_tools: d.home_hidden_tools,
            caps_lock: d.caps_lock,
            all_notifications: d.all_notifications,
            teams_popups: d.teams_popups,
            spotify_popups: d.spotify_popups,
            closed_notch_messages: d.closed_notch_messages,
            expanded_width: d.expanded_width,
            notch_only_popups: d.notch_only_popups,
            dictation: d.dictation,
            hot_key: d.hot_key,
            hot_key_combo: d.hot_key_combo,
            hide_notch: d.hide_notch,
            disk_warning: d.disk_warning,
            disk_warned: d.disk_warned,
            usb_drives: d.usb_drives,
            connectivity: d.connectivity,
            weather: d.weather,
            sky_colors: d.sky_colors,
            instrument_look: d.instrument_look,
            design: d.design,
            accent_color: d.accent_color,
            ai_usage: d.ai_usage,
            ai_rings: d.ai_rings,
            clock_show_seconds: d.clock_show_seconds,
            clock_show_date: d.clock_show_date,
            clock_show_media: d.clock_show_media,
            clock_style: d.clock_style,
            clock_color: d.clock_color,
            weather_auto_location: d.weather_auto_location,
            weather_place: d.weather_place,
            weather_latitude: d.weather_latitude,
            weather_longitude: d.weather_longitude,
            beam: d.beam,
            relay: d.relay,
            achievement_popups: d.achievement_popups,
            share_activity: d.share_activity,
            chat_popups: d.chat_popups,
            quick_reactions: d.quick_reactions,
            recent_gifs: d.recent_gifs,
            gif_search_key: d.gif_search_key,
            waves: d.waves,
            send_folders: d.send_folders,
            beam_text: d.beam_text,
            send_later: d.send_later,
            send_queue: d.send_queue,
            collapsed_scale: None,
            expanded_scale: None,
            scale: None,
            profile_name: d.profile_name,
            profile_status: d.profile_status,
            profile_color: d.profile_color,
            profile_picture: d.profile_picture,
            friends: d.friends,
            friends_topic: d.friends_topic,
            friends_key: d.friends_key,
            friends_server: d.friends_server,
            friends_since: d.friends_since,
            friends_relay: d.friends_relay,
            allow_legacy_ntfy: d.allow_legacy_ntfy,
            blocked_keys: d.blocked_keys,
            friends_relay_since: d.friends_relay_since,
            friends_seen: d.friends_seen,
            friends_seen_times: d.friends_seen_times,
            device_id: d.device_id,
            friend_invites: d.friend_invites,
            pending_friend_requests: d.pending_friend_requests,
            incoming_friend_requests: d.incoming_friend_requests,
            account_offered: d.account_offered,
            account_hidden: d.account_hidden,
            lyrics: d.lyrics,
            settings_lock_enabled: d.settings_lock_enabled,
            settings_lock_hash: d.settings_lock_hash,
            extra_fields: d.extra_fields,
        }
    }
}

impl<'de> Deserialize<'de> for AppSettings {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let w = AppSettingsWireIn::deserialize(deserializer)?;
        let legacy = w.scale.unwrap_or(1.0);
        Ok(Self {
            language: w.language,
            animations: w.animations,
            winter_sidebar_hat: w.winter_sidebar_hat,
            winter_features: w.winter_features,
            winter_sleigh_seen: w.winter_sleigh_seen,
            bounce: w.bounce,
            bounce_level: w.bounce_level,
            jelly: w.jelly,
            show_verity: w.show_verity,
            verity_in_closed_notch: w.verity_in_closed_notch,
            verity_fed_at: w.verity_fed_at,
            reactive_equalizer: w.reactive_equalizer,
            mini_idle: w.mini_idle,
            draggable: w.draggable,
            notch_position: w.notch_position,
            hide_over_browsers: w.hide_over_browsers,
            media_controls: w.media_controls,
            check_for_updates_automatically: w.check_for_updates_automatically,
            monitor: w.monitor,
            ai: w.ai,
            ai_path: w.ai_path,
            messages: w.messages,
            muted_apps: w.muted_apps,
            read_toasts: w.read_toasts,
            quiet_hours: w.quiet_hours,
            mute_pop_outs: w.mute_pop_outs,
            quiet_from: w.quiet_from,
            quiet_until: w.quiet_until,
            quiet_vips: w.quiet_vips,
            downloads: w.downloads,
            vpn: w.vpn,
            privacy: w.privacy,
            calls: w.calls,
            pause_for_calls: w.pause_for_calls,
            shelf: w.shelf,
            screenshots: w.screenshots,
            screenshot_text: w.screenshot_text,
            sleep_timer: w.sleep_timer,
            notes: w.notes,
            note_text: w.note_text,
            reminders: w.reminders,
            reminder_list: w.reminder_list,
            calculator: w.calculator,
            calculator_keypad: w.calculator_keypad,
            calculator_scientific: w.calculator_scientific,
            web_search: w.web_search,
            search_engine: w.search_engine,
            clipboard_history: w.clipboard_history,
            totp: w.totp,
            app_volume: w.app_volume,
            clear_passwords: w.clear_passwords,
            color_picker: w.color_picker,
            focumon: w.focumon,
            home_sections: w.home_sections,
            home_hidden: w.home_hidden,
            home_swapped: w.home_swapped,
            home_tools: w.home_tools,
            home_hidden_tools: w.home_hidden_tools,
            caps_lock: w.caps_lock,
            all_notifications: w.all_notifications,
            teams_popups: w.teams_popups,
            spotify_popups: w.spotify_popups,
            closed_notch_messages: w.closed_notch_messages,
            expanded_width: w.expanded_width,
            notch_only_popups: w.notch_only_popups,
            dictation: w.dictation,
            hot_key: w.hot_key,
            hot_key_combo: w.hot_key_combo,
            hide_notch: w.hide_notch,
            disk_warning: w.disk_warning,
            disk_warned: w.disk_warned,
            usb_drives: w.usb_drives,
            connectivity: w.connectivity,
            weather: w.weather,
            sky_colors: w.sky_colors,
            instrument_look: w.instrument_look,
            design: w.design,
            accent_color: w.accent_color,
            ai_usage: w.ai_usage,
            ai_rings: w.ai_rings,
            clock_show_seconds: w.clock_show_seconds,
            clock_show_date: w.clock_show_date,
            clock_show_media: w.clock_show_media,
            clock_style: w.clock_style,
            clock_color: w.clock_color,
            weather_auto_location: w.weather_auto_location,
            weather_place: w.weather_place,
            weather_latitude: w.weather_latitude,
            weather_longitude: w.weather_longitude,
            beam: w.beam,
            relay: w.relay,
            achievement_popups: w.achievement_popups,
            share_activity: w.share_activity,
            chat_popups: w.chat_popups,
            quick_reactions: w.quick_reactions,
            recent_gifs: w.recent_gifs,
            gif_search_key: w.gif_search_key,
            waves: w.waves,
            send_folders: w.send_folders,
            beam_text: w.beam_text,
            send_later: w.send_later,
            send_queue: w.send_queue,
            collapsed_scale: w.collapsed_scale.unwrap_or(legacy),
            expanded_scale: w.expanded_scale.unwrap_or(legacy),
            profile_name: w.profile_name,
            profile_status: w.profile_status,
            profile_color: w.profile_color,
            profile_picture: w.profile_picture,
            friends: w.friends,
            friends_topic: w.friends_topic,
            friends_key: w.friends_key,
            friends_server: w.friends_server,
            friends_since: w.friends_since,
            friends_relay: w.friends_relay,
            allow_legacy_ntfy: w.allow_legacy_ntfy,
            blocked_keys: w.blocked_keys,
            friends_relay_since: w.friends_relay_since,
            friends_seen: w.friends_seen,
            friends_seen_times: w.friends_seen_times,
            device_id: w.device_id,
            friend_invites: w.friend_invites,
            pending_friend_requests: w.pending_friend_requests,
            incoming_friend_requests: w.incoming_friend_requests,
            account_offered: w.account_offered,
            account_hidden: w.account_hidden,
            lyrics: w.lyrics,
            settings_lock_enabled: w.settings_lock_enabled,
            settings_lock_hash: w.settings_lock_hash,
            extra_fields: w.extra_fields,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct AppSettingsWireOut<'a> {
    language: &'a String,
    animations: bool,
    winter_sidebar_hat: bool,
    winter_features: u32,
    winter_sleigh_seen: &'a Option<String>,
    bounce: bool,
    bounce_level: f64,
    jelly: bool,
    show_verity: bool,
    verity_in_closed_notch: bool,
    verity_fed_at: &'a Option<String>,
    reactive_equalizer: bool,
    mini_idle: bool,
    draggable: bool,
    notch_position: Option<f64>,
    hide_over_browsers: bool,
    media_controls: bool,
    check_for_updates_automatically: bool,
    monitor: &'a Option<String>,
    ai: &'a Option<String>,
    ai_path: &'a Option<String>,
    #[serde(rename = "TeamsMessages")]
    messages: bool,
    muted_apps: &'a Vec<String>,
    read_toasts: &'a Vec<ReadToast>,
    quiet_hours: bool,
    mute_pop_outs: bool,
    quiet_from: &'a String,
    quiet_until: &'a String,
    quiet_vips: &'a Vec<String>,
    downloads: bool,
    vpn: bool,
    privacy: bool,
    calls: bool,
    pause_for_calls: bool,
    shelf: &'a Vec<String>,
    screenshots: bool,
    screenshot_text: bool,
    sleep_timer: bool,
    notes: bool,
    note_text: &'a String,
    reminders: bool,
    reminder_list: &'a Vec<Reminder>,
    calculator: bool,
    calculator_keypad: bool,
    calculator_scientific: bool,
    web_search: bool,
    search_engine: &'a String,
    clipboard_history: bool,
    totp: bool,
    app_volume: bool,
    clear_passwords: bool,
    color_picker: bool,
    focumon: bool,
    home_sections: &'a Vec<String>,
    home_hidden: &'a Vec<String>,
    home_swapped: &'a Vec<String>,
    home_tools: &'a Vec<String>,
    home_hidden_tools: &'a Vec<String>,
    caps_lock: bool,
    all_notifications: bool,
    teams_popups: bool,
    spotify_popups: bool,
    closed_notch_messages: bool,
    expanded_width: f64,
    notch_only_popups: bool,
    dictation: bool,
    hot_key: bool,
    hot_key_combo: &'a String,
    hide_notch: bool,
    disk_warning: bool,
    disk_warned: bool,
    usb_drives: bool,
    connectivity: bool,
    weather: bool,
    sky_colors: bool,
    instrument_look: bool,
    design: &'a String,
    accent_color: &'a String,
    ai_usage: bool,
    ai_rings: bool,
    clock_show_seconds: bool,
    clock_show_date: bool,
    clock_show_media: bool,
    clock_style: &'a String,
    clock_color: &'a String,
    weather_auto_location: bool,
    weather_place: &'a Option<String>,
    weather_latitude: Option<f64>,
    weather_longitude: Option<f64>,
    #[serde(rename = "AirDrop")]
    beam: bool,
    relay: &'a Option<String>,
    achievement_popups: bool,
    share_activity: bool,
    chat_popups: bool,
    quick_reactions: &'a Vec<String>,
    recent_gifs: &'a Vec<String>,
    gif_search_key: &'a Option<String>,
    waves: bool,
    send_folders: bool,
    beam_text: bool,
    send_later: bool,
    send_queue: &'a Vec<QueuedSend>,
    collapsed_scale: f64,
    expanded_scale: f64,
    profile_name: &'a Option<String>,
    profile_status: &'a Option<String>,
    profile_color: &'a Option<String>,
    profile_picture: &'a Option<String>,
    friends: &'a Vec<Friend>,
    friends_topic: &'a Option<String>,
    friends_key: &'a Option<String>,
    friends_server: &'a Option<String>,
    friends_since: Option<i64>,
    friends_relay: bool,
    allow_legacy_ntfy: bool,
    blocked_keys: &'a Vec<String>,
    friends_relay_since: Option<i64>,
    friends_seen: &'a Vec<String>,
    friends_seen_times: &'a Vec<i64>,
    device_id: &'a Option<String>,
    friend_invites: &'a Vec<OwnInvite>,
    pending_friend_requests: &'a Vec<PendingFriendRequest>,
    incoming_friend_requests: &'a Vec<PendingFriendRequest>,
    account_offered: bool,
    account_hidden: bool,
    lyrics: bool,
    settings_lock_enabled: bool,
    settings_lock_hash: &'a Option<String>,
    #[serde(flatten)]
    extra_fields: &'a BTreeMap<String, Value>,
}

impl Serialize for AppSettings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let out = AppSettingsWireOut {
            language: &self.language,
            animations: self.animations,
            winter_sidebar_hat: self.winter_sidebar_hat,
            winter_features: self.winter_features,
            winter_sleigh_seen: &self.winter_sleigh_seen,
            bounce: self.bounce,
            bounce_level: self.bounce_level,
            jelly: self.jelly,
            show_verity: self.show_verity,
            verity_in_closed_notch: self.verity_in_closed_notch,
            verity_fed_at: &self.verity_fed_at,
            reactive_equalizer: self.reactive_equalizer,
            mini_idle: self.mini_idle,
            draggable: self.draggable,
            notch_position: self.notch_position,
            hide_over_browsers: self.hide_over_browsers,
            media_controls: self.media_controls,
            check_for_updates_automatically: self.check_for_updates_automatically,
            monitor: &self.monitor,
            ai: &self.ai,
            ai_path: &self.ai_path,
            messages: self.messages,
            muted_apps: &self.muted_apps,
            read_toasts: &self.read_toasts,
            quiet_hours: self.quiet_hours,
            mute_pop_outs: self.mute_pop_outs,
            quiet_from: &self.quiet_from,
            quiet_until: &self.quiet_until,
            quiet_vips: &self.quiet_vips,
            downloads: self.downloads,
            vpn: self.vpn,
            privacy: self.privacy,
            calls: self.calls,
            pause_for_calls: self.pause_for_calls,
            shelf: &self.shelf,
            screenshots: self.screenshots,
            screenshot_text: self.screenshot_text,
            sleep_timer: self.sleep_timer,
            notes: self.notes,
            note_text: &self.note_text,
            reminders: self.reminders,
            reminder_list: &self.reminder_list,
            calculator: self.calculator,
            calculator_keypad: self.calculator_keypad,
            calculator_scientific: self.calculator_scientific,
            web_search: self.web_search,
            search_engine: &self.search_engine,
            clipboard_history: self.clipboard_history,
            totp: self.totp,
            app_volume: self.app_volume,
            clear_passwords: self.clear_passwords,
            color_picker: self.color_picker,
            focumon: self.focumon,
            home_sections: &self.home_sections,
            home_hidden: &self.home_hidden,
            home_swapped: &self.home_swapped,
            home_tools: &self.home_tools,
            home_hidden_tools: &self.home_hidden_tools,
            caps_lock: self.caps_lock,
            all_notifications: self.all_notifications,
            teams_popups: self.teams_popups,
            spotify_popups: self.spotify_popups,
            closed_notch_messages: self.closed_notch_messages,
            expanded_width: self.expanded_width,
            notch_only_popups: self.notch_only_popups,
            dictation: self.dictation,
            hot_key: self.hot_key,
            hot_key_combo: &self.hot_key_combo,
            hide_notch: self.hide_notch,
            disk_warning: self.disk_warning,
            disk_warned: self.disk_warned,
            usb_drives: self.usb_drives,
            connectivity: self.connectivity,
            weather: self.weather,
            sky_colors: self.sky_colors,
            instrument_look: self.instrument_look,
            design: &self.design,
            accent_color: &self.accent_color,
            ai_usage: self.ai_usage,
            ai_rings: self.ai_rings,
            clock_show_seconds: self.clock_show_seconds,
            clock_show_date: self.clock_show_date,
            clock_show_media: self.clock_show_media,
            clock_style: &self.clock_style,
            clock_color: &self.clock_color,
            weather_auto_location: self.weather_auto_location,
            weather_place: &self.weather_place,
            weather_latitude: self.weather_latitude,
            weather_longitude: self.weather_longitude,
            beam: self.beam,
            relay: &self.relay,
            achievement_popups: self.achievement_popups,
            share_activity: self.share_activity,
            chat_popups: self.chat_popups,
            quick_reactions: &self.quick_reactions,
            recent_gifs: &self.recent_gifs,
            gif_search_key: &self.gif_search_key,
            waves: self.waves,
            send_folders: self.send_folders,
            beam_text: self.beam_text,
            send_later: self.send_later,
            send_queue: &self.send_queue,
            collapsed_scale: self.collapsed_scale,
            expanded_scale: self.expanded_scale,
            profile_name: &self.profile_name,
            profile_status: &self.profile_status,
            profile_color: &self.profile_color,
            profile_picture: &self.profile_picture,
            friends: &self.friends,
            friends_topic: &self.friends_topic,
            friends_key: &self.friends_key,
            friends_server: &self.friends_server,
            friends_since: self.friends_since,
            friends_relay: self.friends_relay,
            allow_legacy_ntfy: self.allow_legacy_ntfy,
            blocked_keys: &self.blocked_keys,
            friends_relay_since: self.friends_relay_since,
            friends_seen: &self.friends_seen,
            friends_seen_times: &self.friends_seen_times,
            device_id: &self.device_id,
            friend_invites: &self.friend_invites,
            pending_friend_requests: &self.pending_friend_requests,
            incoming_friend_requests: &self.incoming_friend_requests,
            account_offered: self.account_offered,
            account_hidden: self.account_hidden,
            lyrics: self.lyrics,
            settings_lock_enabled: self.settings_lock_enabled,
            settings_lock_hash: &self.settings_lock_hash,
            extra_fields: &self.extra_fields,
        };
        out.serialize(serializer)
    }
}

fn non_null_opt_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = f64::deserialize(deserializer)?;
    if !val.is_finite() {
        return Err(serde::de::Error::custom("expected finite f64"));
    }
    Ok(Some(val))
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn null_as_guid<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_else(new_guid_n))
}

fn null_as_min_datetime<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_else(default_min_datetime))
}

fn new_guid_n() -> String {
    let bytes: [u8; 16] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn default_min_datetime() -> String {
    "0001-01-01T00:00:00".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: &str) -> AppSettings {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn automatic_update_preference_defaults_on_and_round_trips() {
        assert!(read("{}").check_for_updates_automatically);
        let mut settings = AppSettings {
            check_for_updates_automatically: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert!(read(&json).check_for_updates_automatically);
        settings.check_for_updates_automatically = false;
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!read(&json).check_for_updates_automatically);
    }

    #[test]
    fn synced_lyrics_and_new_291_defaults_round_trip() {
        let def = read("{}");
        assert_eq!(def.language, "system");
        assert!(def.winter_sidebar_hat);
        assert_eq!(def.winter_features, DEFAULT_WINTER_FEATURES);
        assert!(def.winter_sleigh_seen.is_none());
        assert!(!def.calculator_keypad);
        assert!(!def.calculator_scientific);
        assert!(def.web_search);
        assert_eq!(def.search_engine, "google");
        assert!(def.totp);
        assert!(def.teams_popups);
        assert!(!def.spotify_popups);
        assert!(def.closed_notch_messages);
        assert_eq!(def.expanded_width, 520.0);
        assert_eq!(def.hot_key_combo, "Ctrl+H");
        assert!(!def.hide_notch);
        assert!(def.friends_seen_times.is_empty());
        assert!(!def.lyrics);
        assert!(!def.settings_lock_enabled);
        assert!(def.settings_lock_hash.is_none());

        let settings = AppSettings {
            language: "de".to_string(),
            lyrics: true,
            expanded_width: 640.0,
            hot_key_combo: "Ctrl+Alt+N".to_string(),
            winter_sleigh_seen: Some("2026-12-24".to_string()),
            winter_features: 50,
            ..Default::default()
        };
        let reloaded = read(&serde_json::to_string(&settings).unwrap());
        assert_eq!(reloaded.language, "de");
        assert!(reloaded.lyrics);
        assert_eq!(reloaded.expanded_width, 640.0);
        assert_eq!(reloaded.hot_key_combo, "Ctrl+Alt+N");
        assert_eq!(reloaded.winter_sleigh_seen.as_deref(), Some("2026-12-24"));
        assert_eq!(reloaded.winter_features, 50);
    }

    #[test]
    fn expanded_width_clamps_to_valid_range() {
        assert_eq!(AppSettings::clamp_expanded_width(0.0), 520.0);
        assert_eq!(AppSettings::clamp_expanded_width(-10.0), 520.0);
        assert_eq!(AppSettings::clamp_expanded_width(f64::NAN), 520.0);
        assert_eq!(AppSettings::clamp_expanded_width(300.0), 420.0);
        assert_eq!(AppSettings::clamp_expanded_width(460.0), 460.0);
        assert_eq!(AppSettings::clamp_expanded_width(820.0), 820.0);
        assert_eq!(AppSettings::clamp_expanded_width(1200.0), 820.0);
    }

    #[test]
    fn missing_sizes_default_to_normal() {
        let settings = read("{}");
        assert_eq!(settings.collapsed_scale, 1.0);
        assert_eq!(settings.expanded_scale, 1.0);
    }

    #[test]
    fn legacy_shared_size_migrates_to_both_sizes() {
        for scale in [0.85, 1.0, 1.15, 1.3] {
            let settings = read(&format!(r#"{{"Scale":{scale}}}"#));
            assert_eq!(settings.collapsed_scale, scale);
            assert_eq!(settings.expanded_scale, scale);
        }
    }

    #[test]
    fn explicit_sizes_override_legacy_size_regardless_of_property_order() {
        let cases = [
            (r#"{"Scale":1.15,"CollapsedScale":0.85}"#, 0.85, 1.15),
            (r#"{"CollapsedScale":0.85,"Scale":1.15}"#, 0.85, 1.15),
            (r#"{"Scale":1.15,"ExpandedScale":1.3}"#, 1.15, 1.3),
            (r#"{"ExpandedScale":1.3,"Scale":1.15}"#, 1.15, 1.3),
            (
                r#"{"CollapsedScale":0.85,"ExpandedScale":1.3,"Scale":1.15}"#,
                0.85,
                1.3,
            ),
        ];
        for (json, collapsed, expanded) in cases {
            let settings = read(json);
            assert_eq!(settings.collapsed_scale, collapsed, "{json}");
            assert_eq!(settings.expanded_scale, expanded, "{json}");
        }
    }

    #[test]
    fn setting_one_size_leaves_the_other_at_normal() {
        let s1 = read(r#"{"CollapsedScale":0.85}"#);
        assert_eq!(s1.collapsed_scale, 0.85);
        assert_eq!(s1.expanded_scale, 1.0);

        let s2 = read(r#"{"ExpandedScale":1.3}"#);
        assert_eq!(s2.collapsed_scale, 1.0);
        assert_eq!(s2.expanded_scale, 1.3);
    }

    #[test]
    fn sizes_can_change_independently_and_survive_saving_without_legacy_size() {
        let mut settings = read(r#"{"Scale":1.15}"#);
        settings.collapsed_scale = 0.85;
        assert_eq!(settings.expanded_scale, 1.15);
        settings.expanded_scale = 1.3;
        assert_eq!(settings.collapsed_scale, 0.85);

        let json = serde_json::to_string(&settings).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(saved.get("Scale").is_none());
        assert_eq!(saved["CollapsedScale"].as_f64(), Some(0.85));
        assert_eq!(saved["ExpandedScale"].as_f64(), Some(1.3));

        let reloaded = read(&json);
        assert_eq!(reloaded.collapsed_scale, 0.85);
        assert_eq!(reloaded.expanded_scale, 1.3);
    }

    #[test]
    fn classic_look_and_jelly_are_off_by_default() {
        let d = AppSettings::default();
        assert!(!d.instrument_look);
        assert!(!d.jelly);
        assert_eq!(d.ai.as_deref(), Some("claude"));
        assert!(d.messages);
        assert!(d.beam);
    }

    #[test]
    fn blocked_keys_legacy_ntfy_and_pinned_safety_numbers_written_by_csharp_292_round_trip() {
        let def = read("{}");
        assert!(!def.allow_legacy_ntfy);
        assert!(def.blocked_keys.is_empty());
        assert!(read(r#"{"BlockedKeys": null}"#).blocked_keys.is_empty());

        let json = r#"{
            "FriendsRelay": true,
            "AllowLegacyNtfy": true,
            "BlockedKeys": ["key-a", "key-b"],
            "Friends": [{
                "Name": "Noah", "Topic": "wnf-noah", "Key": "k", "Server": null,
                "VerifiedSafetyNumber": "12345 67890", "KeyPinnedAt": 1700000000
            }],
            "FutureField": 7
        }"#;
        let s = read(json);
        assert!(s.allow_legacy_ntfy);
        assert_eq!(s.blocked_keys, vec!["key-a".to_string(), "key-b".to_string()]);
        assert_eq!(s.friends[0].verified_safety_number.as_deref(), Some("12345 67890"));
        assert_eq!(s.friends[0].key_pinned_at, Some(1_700_000_000));
        assert!(!s.extra_fields.contains_key("AllowLegacyNtfy"));
        assert!(!s.extra_fields.contains_key("BlockedKeys"));

        let val: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(val["AllowLegacyNtfy"].as_bool(), Some(true));
        assert_eq!(val["BlockedKeys"], serde_json::json!(["key-a", "key-b"]));
        assert_eq!(val["Friends"][0]["VerifiedSafetyNumber"].as_str(), Some("12345 67890"));
        assert_eq!(val["Friends"][0]["KeyPinnedAt"].as_i64(), Some(1_700_000_000));
        assert_eq!(val["FutureField"].as_i64(), Some(7));
        assert_eq!(read(&val.to_string()), s);

        let unpinned: serde_json::Value = serde_json::to_value(Friend::default()).unwrap();
        assert!(unpinned["VerifiedSafetyNumber"].is_null());
        assert!(unpinned["KeyPinnedAt"].is_null());
    }

    #[test]
    fn teams_messages_and_airdrop_json_aliases_and_unknown_fields_preserve_round_trip() {
        let json = r#"{
            "TeamsMessages": false,
            "AirDrop": false,
            "Ai": null,
            "MutedApps": null,
            "UnknownLegacyPhoneSetting": true,
            "PhoneDeviceId": "old-android-123"
        }"#;
        let s = read(json);
        assert!(!s.messages);
        assert!(!s.beam);
        assert!(s.ai.is_none());
        assert!(s.muted_apps.is_empty());
        assert_eq!(
            s.extra_fields.get("UnknownLegacyPhoneSetting"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            s.extra_fields.get("PhoneDeviceId"),
            Some(&Value::String("old-android-123".to_string()))
        );

        let out = serde_json::to_string(&s).unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(val["TeamsMessages"].as_bool(), Some(false));
        assert_eq!(val["AirDrop"].as_bool(), Some(false));
        assert!(val.get("Messages").is_none());
        assert!(val.get("Beam").is_none());
        assert_eq!(val["UnknownLegacyPhoneSetting"].as_bool(), Some(true));
        assert_eq!(val["PhoneDeviceId"].as_str(), Some("old-android-123"));
        assert_eq!(val.as_object().unwrap().len(), 128 + 2);

        let def_val: serde_json::Value =
            serde_json::to_value(AppSettings::default()).unwrap();
        assert_eq!(def_val.as_object().unwrap().len(), 128);
    }

    #[test]
    fn save_in_writes_atomically_and_load_in_recovers_and_backs_up_corrupt() {
        let _ro_guard = TEST_READ_ONLY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "holm-settings-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();

        let mut s = AppSettings {
            design: "neon".to_string(),
            accent_color: "#22F0FF".to_string(),
            collapsed_scale: 0.9,
            expanded_scale: 1.2,
            ..Default::default()
        };
        s.extra_fields
            .insert("FutureSetting".to_string(), Value::String("kept".to_string()));
        s.reminder_list.push(Reminder {
            id: "abc".to_string(),
            text: "laundry".to_string(),
            due: "2026-11-27T22:00:00Z".to_string(),
        });
        s.save_in(&dir);

        let loaded = AppSettings::load_in(&dir);
        assert_eq!(loaded.design, "neon");
        assert_eq!(loaded.accent_color, "#22F0FF");
        assert_eq!(loaded.collapsed_scale, 0.9);
        assert_eq!(loaded.expanded_scale, 1.2);
        assert_eq!(loaded.reminder_list.len(), 1);
        assert_eq!(loaded.reminder_list[0].text, "laundry");
        assert_eq!(
            loaded.extra_fields.get("FutureSetting"),
            Some(&Value::String("kept".to_string()))
        );

        // Corrupt file is backed up to settings.json.corrupt before returning defaults
        fs::write(dir.join("settings.json"), "{broken json").unwrap();
        let fallback = AppSettings::load_in(&dir);
        assert_eq!(fallback, AppSettings::default());
        let corrupt = dir.join("settings.json.corrupt");
        assert!(corrupt.exists());
        assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{broken json");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_null_on_non_nullable_scales_fails_deserialization_and_load_resets() {
        assert!(
            serde_json::from_str::<AppSettings>(r#"{"Animations":false,"CollapsedScale":null}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<AppSettings>(r#"{"Animations":false,"ExpandedScale":null}"#)
                .is_err()
        );

        let legacy_null: AppSettings =
            serde_json::from_str(r#"{"Animations":false,"Scale":null}"#).unwrap();
        assert!(!legacy_null.animations);
        assert_eq!(legacy_null.collapsed_scale, 1.0);
        assert_eq!(legacy_null.expanded_scale, 1.0);

        for payload in [
            r#"{"Animations":false,"CollapsedScale":null}"#,
            r#"{"Animations":false,"ExpandedScale":null}"#,
        ] {
            let dir = std::env::temp_dir().join(format!(
                "holm-settings-null-test-{}-{}",
                std::process::id(),
                rand::random::<u64>()
            ));
            SecurityGuards::ensure_private_directory(&dir).unwrap();
            SecurityGuards::write_private_text(&dir.join("settings.json"), payload).unwrap();

            let loaded = AppSettings::load_in(&dir);
            assert!(
                loaded.animations,
                "expected default Animations=true for {payload}"
            );
            assert_eq!(loaded.collapsed_scale, 1.0);
            assert_eq!(loaded.expanded_scale, 1.0);
            assert!(dir.join("settings.json.corrupt").exists());

            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn read_only_prevents_save_in_and_on_saved() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicUsize;

        struct ResetReadOnly;
        impl Drop for ResetReadOnly {
            fn drop(&mut self) {
                AppSettings::set_read_only(false);
            }
        }

        let _ro_guard = TEST_READ_ONLY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let _reset = ResetReadOnly;

        let dir = std::env::temp_dir().join(format!(
            "holm-settings-ro-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();

        let saved_calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&saved_calls);
        AppSettings::on_saved(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        let s = AppSettings {
            design: "neon".to_string(),
            ..Default::default()
        };

        AppSettings::set_read_only(true);
        assert!(AppSettings::is_read_only());
        s.save_in(&dir);
        assert!(!dir.join("settings.json").exists());
        assert_eq!(saved_calls.load(Ordering::SeqCst), 0);

        AppSettings::set_read_only(false);
        assert!(!AppSettings::is_read_only());
        s.save_in(&dir);
        assert!(dir.join("settings.json").exists());
        assert_eq!(saved_calls.load(Ordering::SeqCst), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn on_saved_in_only_fires_for_matching_normalized_folder() {
        use std::sync::atomic::AtomicUsize;

        let _ro_guard = TEST_READ_ONLY_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let root = std::env::temp_dir().join(format!(
            "holm-settings-scoped-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&root).unwrap();

        let dir_a = root.join("pc1");
        let dir_b = root.join("pc2");

        let hits_a = Arc::new(AtomicUsize::new(0));
        let hits_b = Arc::new(AtomicUsize::new(0));
        let hits_a_cb = Arc::clone(&hits_a);
        let hits_b_cb = Arc::clone(&hits_b);

        AppSettings::on_saved_in(dir_a.clone(), move || {
            hits_a_cb.fetch_add(1, Ordering::SeqCst);
        });
        AppSettings::on_saved_in(dir_b.clone(), move || {
            hits_b_cb.fetch_add(1, Ordering::SeqCst);
        });

        let s = AppSettings::default();
        s.save_in(&dir_a);
        assert_eq!(hits_a.load(Ordering::SeqCst), 1);
        assert_eq!(hits_b.load(Ordering::SeqCst), 0);

        s.save_in(&root.join("pc2").join("..").join("pc1").join("."));
        assert_eq!(hits_a.load(Ordering::SeqCst), 2);
        assert_eq!(hits_b.load(Ordering::SeqCst), 0);

        s.save_in(&dir_b);
        assert_eq!(hits_a.load(Ordering::SeqCst), 2);
        assert_eq!(hits_b.load(Ordering::SeqCst), 1);

        let _ = fs::remove_dir_all(&root);
    }
}

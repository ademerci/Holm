use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use aws_lc_rs::digest;
use base64::Engine as _;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Number, Value};
use zeroize::Zeroizing;

use super::vault::VaultError;
use crate::security::SecurityGuards;
use crate::settings::{AppSettings, Friend};
use crate::sharing::crypto::{
    base64url_encode, export_p256_spki_der, hex_upper, import_p256_private_pkcs8,
};
use crate::sharing::friends::{FriendExt, FriendProfile};
use crate::tools::achievements::AchievementData;

/// C# `Convert.FromBase64String`: standard alphabet, padding required, spaces and line breaks
/// skipped, loose bits in the last character accepted.
fn dotnet_from_base64(text: &str) -> Option<Vec<u8>> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
    );
    let compact: String = text
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect();
    LENIENT.decode(compact).ok()
}

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

pub struct SyncSections;

impl SyncSections {
    pub const SETTINGS: &'static str = "settings";
    pub const PROFILE: &'static str = "profile";
    pub const ACHIEVEMENTS: &'static str = "achievements";
    pub const FRIENDS: &'static str = "friends";
    pub const IDENTITY: &'static str = "identity";

    pub const ALL: [&'static str; 5] = [
        Self::IDENTITY,
        Self::FRIENDS,
        Self::PROFILE,
        Self::SETTINGS,
        Self::ACHIEVEMENTS,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SettingsPayload {
    #[serde(deserialize_with = "null_as_default")]
    pub values: BTreeMap<String, Value>,
    /// When each value was last changed (Unix ms); 0 for "never changed since this PC joined".
    #[serde(deserialize_with = "null_as_default")]
    pub stamps: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ProfilePayload {
    pub name: Option<String>,
    pub status: Option<String>,
    pub color: Option<String>,
    pub picture: Option<String>,
    pub stamp: i64,
}

pub type AchievementsPayload = AchievementData;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SyncedFriend {
    #[serde(deserialize_with = "null_as_default")]
    pub name: String,
    #[serde(deserialize_with = "null_as_default")]
    pub topic: String,
    #[serde(deserialize_with = "null_as_default")]
    pub key: String,
    pub server: Option<String>,
    pub picture: Option<String>,
    pub status: Option<String>,
    pub color: Option<String>,
    /// When the friend was (last) added on any PC of the account.
    pub added: i64,
}

impl SyncedFriend {
    pub fn from_friend(f: &Friend, added: i64) -> Self {
        Self {
            name: f.name.clone(),
            topic: f.topic.clone(),
            key: f.key.clone(),
            server: f.server.clone(),
            picture: f.picture.clone(),
            status: f.status.clone(),
            color: f.color.clone(),
            added,
        }
    }

    pub fn to_friend(&self) -> Friend {
        Friend {
            name: self.name.clone(),
            topic: self.topic.clone(),
            key: self.key.clone(),
            server: self.server.clone(),
            added_by_request_id: None,
            picture: self.picture.clone(),
            status: self.status.clone(),
            color: self.color.clone(),
            profile_sent: None,
            verified_safety_number: None,
            key_pinned_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FriendsPayload {
    #[serde(deserialize_with = "null_as_default")]
    pub friends: Vec<SyncedFriend>,
    /// Friends removed, by key, and when. A friend added again later counts again.
    #[serde(deserialize_with = "null_as_default")]
    pub removed: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct IdentityPayload {
    #[serde(deserialize_with = "null_as_default")]
    pub topic: String,
    pub server: Option<String>,
    /// Private key, PKCS#8, standard base64. Only ever stored sealed with the account's data key.
    #[serde(deserialize_with = "null_as_default")]
    pub key: String,
    pub stamp: i64,
}

impl IdentityPayload {
    /// Tells two identities apart without the private key: `"{topic}|{public_key_b64url}"`.
    pub fn fingerprint(&self) -> Result<String, VaultError> {
        let pkcs8 = Zeroizing::new(STANDARD.decode(&self.key).map_err(|_| VaultError::Damaged)?);
        let priv_key =
            import_p256_private_pkcs8(&pkcs8).map_err(|_| VaultError::AuthenticationFailed)?;
        let spki = export_p256_spki_der(&priv_key).map_err(|_| VaultError::AuthenticationFailed)?;
        Ok(format!("{}|{}", self.topic, base64url_encode(&spki)))
    }
}

/// What this computer remembers about the last sync, to tell its own changes from the account's.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SyncState {
    #[serde(deserialize_with = "null_as_default")]
    pub settings_values: BTreeMap<String, Value>,
    #[serde(deserialize_with = "null_as_default")]
    pub settings_stamps: BTreeMap<String, i64>,
    pub profile_hash: Option<String>,
    pub profile_stamp: i64,
    #[serde(deserialize_with = "null_as_default")]
    pub friends_added: BTreeMap<String, i64>,
    #[serde(deserialize_with = "null_as_default")]
    pub friends_known: Vec<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub friends_removed: BTreeMap<String, i64>,
    /// The identity last in sync (`IdentityPayload::fingerprint`), `None` before the first sync.
    pub identity_fingerprint: Option<String>,
    pub identity_stamp: i64,
}

pub struct AccountJson;

impl AccountJson {
    pub fn to_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(value)
    }

    pub fn from_bytes<T: DeserializeOwned>(bytes: &[u8]) -> Result<Option<T>, serde_json::Error> {
        serde_json::from_slice(bytes)
    }

    pub fn same<T: Serialize>(a: &T, b: &T) -> bool {
        match (Self::to_bytes(a), Self::to_bytes(b)) {
            (Ok(ba), Ok(bb)) => ba == bb,
            _ => false,
        }
    }
}

/// UTF-16 code-unit lexicographical comparison matching C# `string.CompareOrdinal`.
pub(crate) fn compare_ordinal(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn compare_opt_ordinal(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(sa), Some(sb)) => compare_ordinal(sa, sb),
    }
}

/// Canonicalizes integer-valued finite `f64` as integer JSON `Number` (matching `System.Text.Json`).
fn canonical_f64(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v >= (i64::MIN as f64) && v <= (i64::MAX as f64) {
        Value::Number(Number::from(v as i64))
    } else {
        serde_json::to_value(v).unwrap_or(Value::Null)
    }
}

fn canonical_setting_value(name: &str, val: &Value) -> Value {
    if name == "BounceLevel"
        && let Some(f) = val.as_f64()
    {
        return canonical_f64(f);
    }
    val.clone()
}

pub(crate) fn raw_text(val: &Value) -> String {
    serde_json::to_string(val).unwrap_or_default()
}

fn canonical_raw(name: &str, val: &Value) -> String {
    raw_text(&canonical_setting_value(name, val))
}

/// Settings that travel with the account (76 fields matching C# `SettingsSync.Names`).
pub struct SettingsSync;

impl SettingsSync {
    pub const NEW_NAMES_291: [&'static str; 9] = [
        "Lyrics",
        "CalculatorKeypad",
        "CalculatorScientific",
        "WebSearch",
        "SearchEngine",
        "Totp",
        "TeamsPopups",
        "SpotifyPopups",
        "ClosedNotchMessages",
    ];

    pub const NAMES: [&'static str; 76] = [
        "Animations",
        "Bounce",
        "BounceLevel",
        "ReactiveEqualizer",
        "Lyrics",
        "MiniIdle",
        "Draggable",
        "HideOverBrowsers",
        "MediaControls",
        "CheckForUpdatesAutomatically",
        "Ai",
        "Messages",
        "MutedApps",
        "QuietHours",
        "QuietFrom",
        "QuietUntil",
        "QuietVips",
        "Downloads",
        "Vpn",
        "Privacy",
        "Calls",
        "PauseForCalls",
        "Screenshots",
        "ScreenshotText",
        "SleepTimer",
        "Notes",
        "Reminders",
        "Calculator",
        "CalculatorKeypad",
        "CalculatorScientific",
        "WebSearch",
        "SearchEngine",
        "ClipboardHistory",
        "AppVolume",
        "ClearPasswords",
        "ColorPicker",
        "Focumon",
        "Totp",
        "CapsLock",
        "AllNotifications",
        "TeamsPopups",
        "SpotifyPopups",
        "ClosedNotchMessages",
        "NotchOnlyPopups",
        "Dictation",
        "HotKey",
        "DiskWarning",
        "UsbDrives",
        "Connectivity",
        "Weather",
        "SkyColors",
        "InstrumentLook",
        "AiUsage",
        "AiRings",
        "ClockShowSeconds",
        "ClockShowDate",
        "ClockShowMedia",
        "ClockStyle",
        "ClockColor",
        "WeatherAutoLocation",
        "Beam",
        "AchievementPopups",
        "ShareActivity",
        "ChatPopups",
        "QuickReactions",
        "Waves",
        "SendFolders",
        "BeamText",
        "SendLater",
        "HomeSections",
        "HomeHidden",
        "HomeSwapped",
        "HomeTools",
        "HomeHiddenTools",
        "ShowVerity",
        "VerityInClosedNotch",
    ];

    pub const NAMES_291: [&'static str; 76] = Self::NAMES;

    pub fn capture_field(s: &AppSettings, name: &str) -> Value {
        match name {
            "Animations" => Value::Bool(s.animations),
            "Bounce" => Value::Bool(s.bounce),
            "BounceLevel" => canonical_f64(s.bounce_level),
            "ReactiveEqualizer" => Value::Bool(s.reactive_equalizer),
            "Lyrics" => Value::Bool(s.lyrics),
            "MiniIdle" => Value::Bool(s.mini_idle),
            "Draggable" => Value::Bool(s.draggable),
            "HideOverBrowsers" => Value::Bool(s.hide_over_browsers),
            "MediaControls" => Value::Bool(s.media_controls),
            "CheckForUpdatesAutomatically" => Value::Bool(s.check_for_updates_automatically),
            "Ai" => serde_json::to_value(&s.ai).unwrap_or(Value::Null),
            "Messages" => Value::Bool(s.messages),
            "MutedApps" => serde_json::to_value(&s.muted_apps).unwrap_or(Value::Null),
            "QuietHours" => Value::Bool(s.quiet_hours),
            "QuietFrom" => Value::String(s.quiet_from.clone()),
            "QuietUntil" => Value::String(s.quiet_until.clone()),
            "QuietVips" => serde_json::to_value(&s.quiet_vips).unwrap_or(Value::Null),
            "Downloads" => Value::Bool(s.downloads),
            "Vpn" => Value::Bool(s.vpn),
            "Privacy" => Value::Bool(s.privacy),
            "Calls" => Value::Bool(s.calls),
            "PauseForCalls" => Value::Bool(s.pause_for_calls),
            "Screenshots" => Value::Bool(s.screenshots),
            "ScreenshotText" => Value::Bool(s.screenshot_text),
            "SleepTimer" => Value::Bool(s.sleep_timer),
            "Notes" => Value::Bool(s.notes),
            "Reminders" => Value::Bool(s.reminders),
            "Calculator" => Value::Bool(s.calculator),
            "CalculatorKeypad" => Value::Bool(s.calculator_keypad),
            "CalculatorScientific" => Value::Bool(s.calculator_scientific),
            "WebSearch" => Value::Bool(s.web_search),
            "SearchEngine" => Value::String(s.search_engine.clone()),
            "ClipboardHistory" => Value::Bool(s.clipboard_history),
            "AppVolume" => Value::Bool(s.app_volume),
            "ClearPasswords" => Value::Bool(s.clear_passwords),
            "ColorPicker" => Value::Bool(s.color_picker),
            "Focumon" => Value::Bool(s.focumon),
            "Totp" => Value::Bool(s.totp),
            "CapsLock" => Value::Bool(s.caps_lock),
            "AllNotifications" => Value::Bool(s.all_notifications),
            "TeamsPopups" => Value::Bool(s.teams_popups),
            "SpotifyPopups" => Value::Bool(s.spotify_popups),
            "ClosedNotchMessages" => Value::Bool(s.closed_notch_messages),
            "NotchOnlyPopups" => Value::Bool(s.notch_only_popups),
            "Dictation" => Value::Bool(s.dictation),
            "HotKey" => Value::Bool(s.hot_key),
            "DiskWarning" => Value::Bool(s.disk_warning),
            "UsbDrives" => Value::Bool(s.usb_drives),
            "Connectivity" => Value::Bool(s.connectivity),
            "Weather" => Value::Bool(s.weather),
            "SkyColors" => Value::Bool(s.sky_colors),
            "InstrumentLook" => Value::Bool(s.instrument_look),
            "AiUsage" => Value::Bool(s.ai_usage),
            "AiRings" => Value::Bool(s.ai_rings),
            "ClockShowSeconds" => Value::Bool(s.clock_show_seconds),
            "ClockShowDate" => Value::Bool(s.clock_show_date),
            "ClockShowMedia" => Value::Bool(s.clock_show_media),
            "ClockStyle" => Value::String(s.clock_style.clone()),
            "ClockColor" => Value::String(s.clock_color.clone()),
            "WeatherAutoLocation" => Value::Bool(s.weather_auto_location),
            "Beam" => Value::Bool(s.beam),
            "AchievementPopups" => Value::Bool(s.achievement_popups),
            "ShareActivity" => Value::Bool(s.share_activity),
            "ChatPopups" => Value::Bool(s.chat_popups),
            "QuickReactions" => serde_json::to_value(&s.quick_reactions).unwrap_or(Value::Null),
            "Waves" => Value::Bool(s.waves),
            "SendFolders" => Value::Bool(s.send_folders),
            "BeamText" => Value::Bool(s.beam_text),
            "SendLater" => Value::Bool(s.send_later),
            "HomeSections" => serde_json::to_value(&s.home_sections).unwrap_or(Value::Null),
            "HomeHidden" => serde_json::to_value(&s.home_hidden).unwrap_or(Value::Null),
            "HomeSwapped" => serde_json::to_value(&s.home_swapped).unwrap_or(Value::Null),
            "HomeTools" => serde_json::to_value(&s.home_tools).unwrap_or(Value::Null),
            "HomeHiddenTools" => {
                serde_json::to_value(&s.home_hidden_tools).unwrap_or(Value::Null)
            }
            "ShowVerity" => Value::Bool(s.show_verity),
            "VerityInClosedNotch" => Value::Bool(s.verity_in_closed_notch),
            _ => panic!("unknown synced setting: {name}"),
        }
    }

    fn apply_field(s: &mut AppSettings, name: &str, value: &Value) -> Result<(), ()> {
        let de_bool = || serde_json::from_value::<bool>(value.clone()).map_err(|_| ());
        let de_string = || serde_json::from_value::<String>(value.clone()).map_err(|_| ());
        let de_opt_string =
            || serde_json::from_value::<Option<String>>(value.clone()).map_err(|_| ());
        let de_vec_string =
            || serde_json::from_value::<Vec<String>>(value.clone()).map_err(|_| ());

        match name {
            "Animations" => s.animations = de_bool()?,
            "Bounce" => s.bounce = de_bool()?,
            "BounceLevel" => {
                let v = serde_json::from_value::<f64>(value.clone()).map_err(|_| ())?;
                if !v.is_finite() {
                    return Err(());
                }
                s.bounce_level = v;
            }
            "ReactiveEqualizer" => s.reactive_equalizer = de_bool()?,
            "Lyrics" => s.lyrics = de_bool()?,
            "MiniIdle" => s.mini_idle = de_bool()?,
            "Draggable" => s.draggable = de_bool()?,
            "HideOverBrowsers" => s.hide_over_browsers = de_bool()?,
            "MediaControls" => s.media_controls = de_bool()?,
            "CheckForUpdatesAutomatically" => s.check_for_updates_automatically = de_bool()?,
            "Ai" => s.ai = de_opt_string()?,
            "Messages" => s.messages = de_bool()?,
            "MutedApps" => s.muted_apps = de_vec_string()?,
            "QuietHours" => s.quiet_hours = de_bool()?,
            "QuietFrom" => s.quiet_from = de_string()?,
            "QuietUntil" => s.quiet_until = de_string()?,
            "QuietVips" => s.quiet_vips = de_vec_string()?,
            "Downloads" => s.downloads = de_bool()?,
            "Vpn" => s.vpn = de_bool()?,
            "Privacy" => s.privacy = de_bool()?,
            "Calls" => s.calls = de_bool()?,
            "PauseForCalls" => s.pause_for_calls = de_bool()?,
            "Screenshots" => s.screenshots = de_bool()?,
            "ScreenshotText" => s.screenshot_text = de_bool()?,
            "SleepTimer" => s.sleep_timer = de_bool()?,
            "Notes" => s.notes = de_bool()?,
            "Reminders" => s.reminders = de_bool()?,
            "Calculator" => s.calculator = de_bool()?,
            "CalculatorKeypad" => s.calculator_keypad = de_bool()?,
            "CalculatorScientific" => s.calculator_scientific = de_bool()?,
            "WebSearch" => s.web_search = de_bool()?,
            "SearchEngine" => s.search_engine = de_string()?,
            "ClipboardHistory" => s.clipboard_history = de_bool()?,
            "AppVolume" => s.app_volume = de_bool()?,
            "ClearPasswords" => s.clear_passwords = de_bool()?,
            "ColorPicker" => s.color_picker = de_bool()?,
            "Focumon" => s.focumon = de_bool()?,
            "Totp" => s.totp = de_bool()?,
            "CapsLock" => s.caps_lock = de_bool()?,
            "AllNotifications" => s.all_notifications = de_bool()?,
            "TeamsPopups" => s.teams_popups = de_bool()?,
            "SpotifyPopups" => s.spotify_popups = de_bool()?,
            "ClosedNotchMessages" => s.closed_notch_messages = de_bool()?,
            "NotchOnlyPopups" => s.notch_only_popups = de_bool()?,
            "Dictation" => s.dictation = de_bool()?,
            "HotKey" => s.hot_key = de_bool()?,
            "DiskWarning" => s.disk_warning = de_bool()?,
            "UsbDrives" => s.usb_drives = de_bool()?,
            "Connectivity" => s.connectivity = de_bool()?,
            "Weather" => s.weather = de_bool()?,
            "SkyColors" => s.sky_colors = de_bool()?,
            "InstrumentLook" => s.instrument_look = de_bool()?,
            "AiUsage" => s.ai_usage = de_bool()?,
            "AiRings" => s.ai_rings = de_bool()?,
            "ClockShowSeconds" => s.clock_show_seconds = de_bool()?,
            "ClockShowDate" => s.clock_show_date = de_bool()?,
            "ClockShowMedia" => s.clock_show_media = de_bool()?,
            "ClockStyle" => s.clock_style = de_string()?,
            "ClockColor" => s.clock_color = de_string()?,
            "WeatherAutoLocation" => s.weather_auto_location = de_bool()?,
            "Beam" => s.beam = de_bool()?,
            "AchievementPopups" => s.achievement_popups = de_bool()?,
            "ShareActivity" => s.share_activity = de_bool()?,
            "ChatPopups" => s.chat_popups = de_bool()?,
            "QuickReactions" => s.quick_reactions = de_vec_string()?,
            "Waves" => s.waves = de_bool()?,
            "SendFolders" => s.send_folders = de_bool()?,
            "BeamText" => s.beam_text = de_bool()?,
            "SendLater" => s.send_later = de_bool()?,
            "HomeSections" => s.home_sections = de_vec_string()?,
            "HomeHidden" => s.home_hidden = de_vec_string()?,
            "HomeSwapped" => s.home_swapped = de_vec_string()?,
            "HomeTools" => s.home_tools = de_vec_string()?,
            "HomeHiddenTools" => s.home_hidden_tools = de_vec_string()?,
            "ShowVerity" => s.show_verity = de_bool()?,
            "VerityInClosedNotch" => s.verity_in_closed_notch = de_bool()?,
            _ => return Err(()),
        }
        Ok(())
    }

    pub fn capture(settings: &AppSettings) -> BTreeMap<String, Value> {
        let mut values = BTreeMap::new();
        for name in Self::NAMES {
            values.insert(name.to_string(), Self::capture_field(settings, name));
        }
        values
    }

    /// `"custom"` points at a program on this PC: another PC's choice doesn't replace it, nor is it taken there.
    fn applies(name: &str, settings: &AppSettings, value: &Value) -> bool {
        name != "Ai"
            || (settings.ai.as_deref() != Some("custom") && value.as_str() != Some("custom"))
    }

    /// Notes this PC's changes since the last sync in `state`, dated `now_ms`.
    pub fn note_local_changes(
        state: &mut SyncState,
        current: BTreeMap<String, Value>,
        now_ms: i64,
    ) {
        for (name, raw_value) in current {
            let value = canonical_setting_value(&name, &raw_value);
            if let Some(before) = state.settings_values.get(&name) {
                if canonical_raw(&name, before) != raw_text(&value) {
                    state.settings_stamps.insert(name.clone(), now_ms);
                }
            } else {
                // First sync on this PC: the account's choice wins.
                state.settings_stamps.entry(name.clone()).or_insert(0);
            }
            state.settings_values.insert(name, value);
        }
    }

    /// Puts this PC's settings and the account's together, newest change per setting.
    pub fn merge(
        settings: &mut AppSettings,
        state: &mut SyncState,
        remote: Option<&SettingsPayload>,
    ) -> (SettingsPayload, Vec<String>) {
        let mut merged = SettingsPayload::default();
        let mut changed = Vec::new();

        for name in Self::NAMES {
            let mut local = state
                .settings_values
                .get(name)
                .map(|v| canonical_setting_value(name, v))
                .unwrap_or_else(|| Self::capture_field(settings, name));
            let mut local_stamp = state.settings_stamps.get(name).copied().unwrap_or(0);

            if let Some(rem) = remote
                && let Some(raw_theirs) = rem.values.get(name)
            {
                let theirs = canonical_setting_value(name, raw_theirs);
                let their_stamp = rem.stamps.get(name).copied().unwrap_or(0);
                let theirs_raw = raw_text(&theirs);
                let local_raw = raw_text(&local);

                let remote_wins = their_stamp > local_stamp
                    || (their_stamp == local_stamp
                        && (local_stamp == 0
                            || compare_ordinal(&theirs_raw, &local_raw) == Ordering::Greater));

                if remote_wins {
                    if theirs_raw != local_raw
                        && Self::applies(name, settings, &theirs)
                        && Self::apply_field(settings, name, &theirs).is_ok()
                    {
                        changed.push(name.to_string());
                        local = theirs;
                    }
                    local_stamp = their_stamp;
                }
            }

            merged.values.insert(name.to_string(), local.clone());
            merged.stamps.insert(name.to_string(), local_stamp);
            state.settings_values.insert(name.to_string(), local);
            state.settings_stamps.insert(name.to_string(), local_stamp);
        }

        (merged, changed)
    }
}

pub struct ProfileSync;

impl ProfileSync {
    pub const MAX_PICTURE_BYTES: usize = 64 * 1024;
    pub const MAX_PICTURE_SIDE: u32 = 512;

    /// Validates a synced base64 avatar picture: enforces the byte cap, decodes base64, verifies
    /// PNG/JPEG/WebP/GIF magic bytes, and checks the header dimensions against
    /// [`Self::MAX_PICTURE_SIDE`].
    pub fn clean_picture(base64: Option<&str>) -> Option<String> {
        Self::clean_picture_with_max(base64, Self::MAX_PICTURE_BYTES)
    }

    pub fn clean_picture_with_max(base64: Option<&str>, max_bytes: usize) -> Option<String> {
        let trimmed = base64?.trim();
        if trimmed.is_empty() || trimmed.encode_utf16().count() > max_bytes * 2 {
            return None;
        }
        let bytes = dotnet_from_base64(trimmed)?;
        if bytes.is_empty() || bytes.len() > max_bytes {
            return None;
        }
        Self::has_safe_image_header(&bytes).then(|| trimmed.to_string())
    }

    fn side_ok(w: u32, h: u32) -> bool {
        (1..=Self::MAX_PICTURE_SIDE).contains(&w) && (1..=Self::MAX_PICTURE_SIDE).contains(&h)
    }

    fn has_safe_image_header(bytes: &[u8]) -> bool {
        // PNG: 8-byte signature + IHDR chunk (width/height big-endian at bytes 16..23)
        if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1A\n") && &bytes[12..16] == b"IHDR" {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            return Self::side_ok(w, h);
        }
        // JPEG: SOI followed by markers up to a Start-Of-Frame (SOF) marker with valid dimensions
        if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
            return Self::has_safe_jpeg_dimensions(bytes);
        }
        // WebP: RIFF....WEBP with VP8 / VP8L / VP8X header dimensions
        if bytes.len() >= 16 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            return Self::has_safe_webp_dimensions(bytes);
        }
        // GIF: GIF87a / GIF89a + logical screen dimensions
        if bytes.len() >= 10 && SecurityGuards::is_gif_header(bytes) {
            let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
            let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
            return Self::side_ok(w, h);
        }
        false
    }

    fn has_safe_jpeg_dimensions(bytes: &[u8]) -> bool {
        let mut i = 2;
        while i + 1 < bytes.len() {
            if bytes[i] != 0xFF {
                return false;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                return false;
            }
            let marker = bytes[i];
            i += 1;

            // Standalone markers with no payload
            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                continue;
            }
            // EOI or SOS before finding SOF -> missing/malformed dimensions
            if marker == 0xD9 || marker == 0xDA {
                return false;
            }

            if i + 2 > bytes.len() {
                return false;
            }
            let length = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
            if length < 2 || i + length > bytes.len() {
                return false;
            }

            // Start of Frame markers (excluding DHT 0xC4, JPG 0xC8, DAC 0xCC)
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                if length < 7 {
                    return false;
                }
                let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
                let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
                return Self::side_ok(w, h);
            }
            i += length;
        }
        false
    }

    fn has_safe_webp_dimensions(bytes: &[u8]) -> bool {
        let kind = &bytes[12..16];
        // VP8  (lossy keyframe)
        if bytes.len() >= 30 && kind == b"VP8 " {
            if bytes[23] != 0x9D || bytes[24] != 0x01 || bytes[25] != 0x2A {
                return false;
            }
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            return Self::side_ok(w, h);
        }
        // VP8L (lossless)
        if bytes.len() >= 25 && kind == b"VP8L" {
            if bytes[20] != 0x2F {
                return false;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            return Self::side_ok((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1);
        }
        // VP8X (extended)
        if bytes.len() >= 30 && kind == b"VP8X" {
            let chunk_size = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            if chunk_size < 10 {
                return false;
            }
            let w = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]) + 1;
            let h = u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]) + 1;
            return Self::side_ok(w, h);
        }
        false
    }

    pub fn capture(s: &AppSettings) -> ProfilePayload {
        ProfilePayload {
            name: s.profile_name.clone(),
            status: s.profile_status.clone(),
            color: s.profile_color.clone(),
            picture: s.profile_picture.clone(),
            stamp: 0,
        }
    }

    pub fn hash(p: &ProfilePayload) -> String {
        let joined = format!(
            "{}\n{}\n{}\n{}",
            p.name.as_deref().unwrap_or(""),
            p.status.as_deref().unwrap_or(""),
            p.color.as_deref().unwrap_or(""),
            p.picture.as_deref().unwrap_or(""),
        );
        let digest = digest::digest(&digest::SHA256, joined.as_bytes());
        hex_upper(digest.as_ref())
    }

    /// The newer profile wins; returns `(merged, changed_here)`.
    pub fn merge(
        settings: &mut AppSettings,
        state: &mut SyncState,
        remote: Option<&ProfilePayload>,
        now_ms: i64,
    ) -> (ProfilePayload, bool) {
        let mut local = Self::capture(settings);
        let hash = Self::hash(&local);
        if state.profile_hash.is_none() {
            state.profile_stamp = 0; // first sync on this PC: the account's profile wins
        } else if state.profile_hash.as_deref() != Some(hash.as_str()) {
            state.profile_stamp = now_ms;
        }
        local.stamp = state.profile_stamp;

        let mut changed = false;
        if let Some(rem) = remote {
            let remote_hash = Self::hash(rem);
            if remote_hash != hash
                && (rem.stamp > local.stamp
                    || (rem.stamp == local.stamp
                        && (local.stamp == 0
                            || compare_ordinal(&remote_hash, &hash) == Ordering::Greater)))
            {
                settings.profile_name =
                    FriendProfile::clean_text(rem.name.as_deref(), FriendProfile::MAX_NAME);
                settings.profile_status =
                    FriendProfile::clean_text(rem.status.as_deref(), FriendProfile::MAX_STATUS);
                settings.profile_color = FriendProfile::clean_color(rem.color.as_deref());
                settings.profile_picture = Self::clean_picture(rem.picture.as_deref());
                local = Self::capture(settings);
                local.stamp = rem.stamp;
                changed = true;
            } else if rem.stamp > local.stamp {
                local.stamp = rem.stamp;
            }
        }

        state.profile_hash = Some(Self::hash(&local));
        state.profile_stamp = local.stamp;
        (local, changed)
    }
}

pub struct AchievementsSync;

impl AchievementsSync {
    /// Higher counters, earlier unlocks, the later day of the streak.
    pub fn merge(
        local: &AchievementsPayload,
        remote: Option<&AchievementsPayload>,
    ) -> AchievementsPayload {
        let mut merged = local.clone();
        let Some(rem) = remote else {
            return merged;
        };
        for (counter, &value) in &rem.counters {
            let cur = merged.counters.get(counter).copied().unwrap_or(0);
            if value > cur {
                merged.counters.insert(counter.clone(), value);
            }
        }
        for (id, &at) in &rem.unlocked {
            match merged.unlocked.get(id).copied() {
                None => {
                    merged.unlocked.insert(id.clone(), at);
                }
                Some(mine) if at < mine => {
                    merged.unlocked.insert(id.clone(), at);
                }
                Some(_) => {}
            }
        }
        if compare_opt_ordinal(rem.streak_day.as_deref(), merged.streak_day.as_deref())
            == Ordering::Greater
        {
            merged.streak_day = rem.streak_day.clone();
        }
        merged
    }
}

pub struct FriendsSync;

impl FriendsSync {
    pub const ONE_YEAR_MS: i64 = 365 * 24 * 60 * 60 * 1000;

    /// Puts this PC's friends and the account's together. A friend counts while their latest
    /// `added` is greater than their latest `removed`. Preserves local order, appends new
    /// remote friends in `remote.friends` order, and prunes removals older than 1 year.
    pub fn merge(
        local_friends: &[Friend],
        state: &mut SyncState,
        remote: Option<&FriendsPayload>,
        now_ms: i64,
    ) -> (Vec<Friend>, FriendsPayload, bool) {
        let present: HashSet<String> = local_friends.iter().map(|f| f.key.clone()).collect();
        let known: HashSet<String> = state.friends_known.iter().cloned().collect();

        for key in &present {
            if !known.contains(key) || !state.friends_added.contains_key(key) {
                state.friends_added.insert(key.clone(), now_ms);
            }
        }
        for key in &known {
            if !present.contains(key) {
                state.friends_removed.insert(key.clone(), now_ms);
            }
        }

        let mut added: HashMap<String, i64> = state
            .friends_added
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        let mut removed: HashMap<String, i64> = state
            .friends_removed
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();

        let mut cards: HashMap<String, Friend> = HashMap::new();
        for friend in local_friends {
            cards.insert(friend.key.clone(), friend.clone());
        }

        let mut remote_new_order: Vec<String> = Vec::new();
        if let Some(rem) = remote {
            for theirs in &rem.friends {
                let Some(canonical_key) = Self::canonicalize_friend_key(Some(&theirs.key)) else {
                    continue;
                };
                let topic = theirs.topic.trim();
                if !Self::is_valid_topic(Some(topic)) {
                    continue;
                }
                let sanitized = Self::sanitize_friend(theirs, &canonical_key, topic);
                let prev_added = added.get(&canonical_key).copied().unwrap_or(i64::MIN);
                if theirs.added > prev_added {
                    added.insert(canonical_key.clone(), theirs.added);
                }
                if let Some(mine) = cards.get_mut(&canonical_key) {
                    mine.keep_profile_of(&sanitized);
                } else {
                    cards.insert(canonical_key.clone(), sanitized);
                    remote_new_order.push(canonical_key);
                }
            }
            for (key, &at) in &rem.removed {
                let canonical_key =
                    Self::canonicalize_friend_key(Some(key)).unwrap_or_else(|| key.clone());
                let prev_rem = removed.get(&canonical_key).copied().unwrap_or(i64::MIN);
                if at > prev_rem {
                    removed.insert(canonical_key, at);
                }
            }
        }

        let counts = |key: &str| -> bool {
            added
                .get(key)
                .is_some_and(|&a| a > removed.get(key).copied().unwrap_or(i64::MIN))
        };

        let mut result: Vec<Friend> = Vec::new();
        for f in local_friends {
            if counts(&f.key)
                && let Some(updated) = cards.get(&f.key)
            {
                result.push(updated.clone());
            }
        }
        for key in remote_new_order {
            if !present.contains(&key)
                && counts(&key)
                && let Some(card) = cards.get(&key)
            {
                result.push(card.clone());
            }
        }

        let changed = result != local_friends;

        let cutoff = now_ms.saturating_sub(Self::ONE_YEAR_MS);
        let merged_removed: BTreeMap<String, i64> = removed
            .iter()
            .filter(|(k, at)| **at > cutoff && !counts(k))
            .map(|(k, &at)| (k.clone(), at))
            .collect();

        let merged = FriendsPayload {
            friends: result
                .iter()
                .map(|f| SyncedFriend::from_friend(f, added[&f.key]))
                .collect(),
            removed: merged_removed.clone(),
        };

        state.friends_added = result.iter().map(|f| (f.key.clone(), added[&f.key])).collect();
        state.friends_removed = merged_removed;
        state.friends_known = result.iter().map(|f| f.key.clone()).collect();

        (result, merged, changed)
    }

    /// `\A[A-Za-z0-9_-]{1,64}\z`
    pub fn is_valid_topic(topic: Option<&str>) -> bool {
        topic.is_some_and(|t| {
            (1..=64).contains(&t.len())
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    }

    /// The friend key as unpadded base64url of a strict NIST P-256 SPKI, or `None`.
    pub fn canonicalize_friend_key(key: Option<&str>) -> Option<String> {
        let key = key?.trim();
        if key.is_empty() {
            return None;
        }
        // C# FriendIdentity.FromBase64Url: either alphabet, padding optional.
        let mut standard = key.replace('-', "+").replace('_', "/");
        let padding = (4 - standard.encode_utf16().count() % 4) % 4;
        standard.push_str(&"=".repeat(padding));
        let spki = dotnet_from_base64(&standard)?;
        SecurityGuards::is_p256_spki(&spki).then(|| base64url_encode(&spki))
    }

    pub fn is_valid_friend_key(key: Option<&str>) -> bool {
        Self::canonicalize_friend_key(key).is_some()
    }

    /// The friend's inbox server if it is a public HTTPS root on port 443, else `None`.
    pub fn clean_server(server: Option<&str>) -> Option<String> {
        let server = server?;
        if server.trim().is_empty() {
            return None;
        }
        let trimmed = server.trim().trim_end_matches('/');
        if !SecurityGuards::is_safe_public_https_uri(Some(trimmed), true) {
            return None;
        }
        let uri = url::Url::parse(trimmed).ok()?;
        let is_loopback_test = SecurityGuards::allow_loopback_for_tests()
            && match uri.host() {
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
                None => false,
            };
        if !is_loopback_test && (uri.scheme() != "https" || uri.port().is_some()) {
            return None;
        }
        if !matches!(uri.path(), "" | "/") {
            return None;
        }
        Some(trimmed.to_string())
    }

    fn sanitize_friend(theirs: &SyncedFriend, canonical_key: &str, topic: &str) -> Friend {
        Friend {
            name: FriendProfile::clean_text(Some(&theirs.name), FriendProfile::MAX_NAME)
                .unwrap_or_else(|| "Friend".to_string()),
            topic: topic.to_string(),
            key: canonical_key.to_string(),
            server: Self::clean_server(theirs.server.as_deref()),
            added_by_request_id: None,
            picture: ProfileSync::clean_picture(theirs.picture.as_deref()),
            status: FriendProfile::clean_text(theirs.status.as_deref(), FriendProfile::MAX_STATUS),
            color: FriendProfile::clean_color(theirs.color.as_deref()),
            profile_sent: None,
            verified_safety_number: None,
            key_pinned_at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityStep {
    Nothing,
    Upload,
    Adopt,
    Ask,
}

pub struct IdentitySync;

impl IdentitySync {
    pub fn decide(
        local_fingerprint: Option<&str>,
        local_friends: usize,
        remote_fingerprint: Option<&str>,
        state: &SyncState,
        choice: Option<bool>,
    ) -> IdentityStep {
        let Some(remote_fp) = remote_fingerprint else {
            return if local_fingerprint.is_none() {
                IdentityStep::Nothing
            } else {
                IdentityStep::Upload
            };
        };
        if local_fingerprint == Some(remote_fp) {
            return IdentityStep::Nothing;
        }
        let Some(local_fp) = local_fingerprint else {
            return IdentityStep::Adopt;
        };
        if state.identity_fingerprint.as_deref() == Some(local_fp) {
            return IdentityStep::Adopt;
        }
        if local_friends == 0 {
            return IdentityStep::Adopt;
        }
        match choice {
            Some(true) => IdentityStep::Adopt,
            Some(false) => IdentityStep::Upload,
            None => IdentityStep::Ask,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::crypto::generate_p256_keypair;
    use crate::sharing::friends::FriendIdentity;

    // Valid 1x1 PNG (67 bytes)
    const TINY_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    fn make_p256_key() -> String {
        base64url_encode(&export_p256_spki_der(&generate_p256_keypair().unwrap()).unwrap())
    }

    fn make_p384_key() -> String {
        use aws_lc_rs::encoding::AsDer;
        use aws_lc_rs::signature::{ECDSA_P384_SHA384_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
        let pair = EcdsaKeyPair::generate(&ECDSA_P384_SHA384_ASN1_SIGNING).unwrap();
        let spki: aws_lc_rs::encoding::PublicKeyX509Der<'_> = pair.public_key().as_der().unwrap();
        base64url_encode(spki.as_ref())
    }

    fn friend(key: &str, name: &str) -> Friend {
        Friend {
            key: key.to_string(),
            topic: format!("t-{}", &key[..8]),
            name: name.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn settings_names_exact_76_and_excludes_device_and_private_fields() {
        assert_eq!(SettingsSync::NAMES.len(), 76);
        let captured = SettingsSync::capture(&AppSettings::default());
        assert_eq!(captured.len(), 76);

        for included in [
            "Messages",
            "Beam",
            "HomeSections",
            "HomeHidden",
            "HomeSwapped",
            "HomeTools",
            "HomeHiddenTools",
            "ShowVerity",
            "VerityInClosedNotch",
            "Lyrics",
            "CalculatorKeypad",
            "CalculatorScientific",
            "WebSearch",
            "SearchEngine",
            "Totp",
            "TeamsPopups",
            "SpotifyPopups",
            "ClosedNotchMessages",
        ] {
            assert!(SettingsSync::NAMES.contains(&included), "missing {included}");
            assert!(captured.contains_key(included));
        }

        for excluded in [
            "TeamsMessages",
            "AirDrop",
            "Monitor",
            "NotchPosition",
            "CollapsedScale",
            "ExpandedScale",
            "ExpandedWidth",
            "HotKeyCombo",
            "HideNotch",
            "SettingsLockEnabled",
            "SettingsLockHash",
            "Language",
            "WinterSidebarHat",
            "WinterFeatures",
            "WinterSleighSeen",
            "FriendsSeenTimes",
            "AiPath",
            "Shelf",
            "NoteText",
            "ReminderList",
            "WeatherPlace",
            "GifSearchKey",
            "RecentGifs",
            "FriendsKey",
            "Relay",
            "SendQueue",
            "Design",
            "AccentColor",
            "Jelly",
        ] {
            assert!(
                !SettingsSync::NAMES.contains(&excluded),
                "should exclude {excluded}"
            );
        }
    }

    #[test]
    fn bounce_level_integer_canonicalization_matches_csharp_without_churn() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.bounce_level, 1.0);
        let captured = SettingsSync::capture(&settings);
        assert_eq!(raw_text(&captured["BounceLevel"]), "1");

        // Remote payload from C# has integer 1, or legacy float 1.0 -> both match without churn
        let mut state = SyncState::default();
        SettingsSync::note_local_changes(&mut state, captured, 100);
        assert_eq!(state.settings_stamps["BounceLevel"], 0);

        let remote_float: SettingsPayload = serde_json::from_str(
            r#"{"Values":{"BounceLevel":1.0},"Stamps":{"BounceLevel":50}}"#,
        )
        .unwrap();
        let (merged, changed) = SettingsSync::merge(&mut settings, &mut state, Some(&remote_float));
        assert!(changed.is_empty());
        assert_eq!(raw_text(&merged.values["BounceLevel"]), "1");
        assert_eq!(state.settings_stamps["BounceLevel"], 50);

        // Non-integer float syncs accurately
        settings.bounce_level = 1.5;
        SettingsSync::note_local_changes(&mut state, SettingsSync::capture(&settings), 200);
        assert_eq!(state.settings_stamps["BounceLevel"], 200);
        assert_eq!(raw_text(&state.settings_values["BounceLevel"]), "1.5");
    }

    #[test]
    fn new_pc_takes_accounts_settings_then_newer_changes_win() {
        let mut first = AppSettings {
            animations: false,
            clock_style: "mono".to_string(),
            ..Default::default()
        };
        let mut first_state = SyncState::default();
        SettingsSync::note_local_changes(&mut first_state, SettingsSync::capture(&first), 100);
        let (account, _) = SettingsSync::merge(&mut first, &mut first_state, None);

        let mut second = AppSettings::default();
        let mut second_state = SyncState::default();
        SettingsSync::note_local_changes(&mut second_state, SettingsSync::capture(&second), 200);
        let (merged, changed) =
            SettingsSync::merge(&mut second, &mut second_state, Some(&account));
        assert!(!second.animations);
        assert_eq!(second.clock_style, "mono");
        assert!(changed.contains(&"Animations".to_string()));

        second.clock_style = "bold".to_string();
        SettingsSync::note_local_changes(&mut second_state, SettingsSync::capture(&second), 300);
        let (merged2, _) = SettingsSync::merge(&mut second, &mut second_state, Some(&merged));
        assert_eq!(merged2.stamps["ClockStyle"], 300);

        SettingsSync::note_local_changes(&mut first_state, SettingsSync::capture(&first), 400);
        SettingsSync::merge(&mut first, &mut first_state, Some(&merged2));
        assert_eq!(first.clock_style, "bold");
    }

    #[test]
    fn two_pcs_with_a_tie_agree_on_one_value() {
        fn pc(style: &str) -> (SettingsPayload, AppSettings, SyncState) {
            let mut settings = AppSettings {
                clock_style: style.to_string(),
                ..Default::default()
            };
            let mut state = SyncState::default();
            SettingsSync::note_local_changes(
                &mut state,
                SettingsSync::capture(&AppSettings::default()),
                1,
            );
            SettingsSync::note_local_changes(&mut state, SettingsSync::capture(&settings), 500);
            let (merged, _) = SettingsSync::merge(&mut settings, &mut state, None);
            (merged, settings, state)
        }

        let (from_a, mut a, mut state_a) = pc("bold");
        let (from_b, mut b, mut state_b) = pc("mono");
        SettingsSync::merge(&mut a, &mut state_a, Some(&from_b));
        SettingsSync::merge(&mut b, &mut state_b, Some(&from_a));
        assert_eq!(a.clock_style, b.clock_style);
        assert_eq!(a.clock_style, "mono");
    }

    #[test]
    fn custom_ai_is_never_overwritten_and_never_adopted() {
        let mut mine = AppSettings {
            ai: Some("custom".to_string()),
            ai_path: Some(r"C:\Tools\ai.exe".to_string()),
            ..Default::default()
        };
        let mut state = SyncState::default();
        SettingsSync::note_local_changes(&mut state, SettingsSync::capture(&mine), 10);

        let other = AppSettings {
            ai: Some("gemini".to_string()),
            ..Default::default()
        };
        let mut account = SettingsPayload {
            values: SettingsSync::capture(&other),
            stamps: BTreeMap::new(),
        };
        for k in account.values.keys() {
            account.stamps.insert(k.clone(), 50);
        }
        SettingsSync::merge(&mut mine, &mut state, Some(&account));
        assert_eq!(mine.ai.as_deref(), Some("custom"));
        assert_eq!(state.settings_stamps["Ai"], 50);

        // Symmetric: remote "custom" does not overwrite local "claude"
        let mut mine2 = AppSettings::default();
        let mut state2 = SyncState::default();
        SettingsSync::note_local_changes(&mut state2, SettingsSync::capture(&mine2), 10);
        account
            .values
            .insert("Ai".to_string(), Value::String("custom".to_string()));
        SettingsSync::merge(&mut mine2, &mut state2, Some(&account));
        assert_eq!(mine2.ai.as_deref(), Some("claude"));
    }

    #[test]
    fn invalid_remote_setting_value_keeps_local() {
        let mut mine = AppSettings::default();
        let mut state = SyncState::default();
        SettingsSync::note_local_changes(&mut state, SettingsSync::capture(&mine), 10);

        let mut account = SettingsPayload {
            values: SettingsSync::capture(&mine),
            stamps: BTreeMap::new(),
        };
        account
            .values
            .insert("Animations".to_string(), Value::String("not-a-bool".into()));
        account.stamps.insert("Animations".to_string(), 999);

        let (_, changed) = SettingsSync::merge(&mut mine, &mut state, Some(&account));
        assert!(mine.animations);
        assert!(!changed.contains(&"Animations".to_string()));
    }

    #[test]
    fn achievements_merge_keeps_max_counters_min_unlocks_and_later_streak() {
        let mut mine = AchievementsPayload::default();
        mine.counters.insert("songs".into(), 40);
        mine.counters.insert("friends".into(), 2);
        mine.unlocked.insert("friend-1".into(), 500);
        mine.streak_day = Some("2026-11-16".into());

        let mut theirs = AchievementsPayload::default();
        theirs.counters.insert("songs".into(), 70);
        theirs.counters.insert("timers".into(), 3);
        theirs.unlocked.insert("friend-1".into(), 300);
        theirs.unlocked.insert("notes-1".into(), 400);
        theirs.streak_day = Some("2026-11-17".into());

        let merged = AchievementsSync::merge(&mine, Some(&theirs));
        assert_eq!(merged.counters["songs"], 70);
        assert_eq!(merged.counters["friends"], 2);
        assert_eq!(merged.counters["timers"], 3);
        assert_eq!(merged.unlocked["friend-1"], 300);
        assert_eq!(merged.unlocked["notes-1"], 400);
        assert_eq!(merged.streak_day.as_deref(), Some("2026-11-17"));
    }

    #[test]
    fn friends_merge_unions_propagates_removals_fills_profiles_and_prunes_one_year() {
        let (lena, max, sam) = (make_p256_key(), make_p256_key(), make_p256_key());
        let keys = |list: &[Friend]| list.iter().map(|f| f.key.clone()).collect::<Vec<_>>();

        let mut state_a = SyncState::default();
        let (mut list_a, account, _) = FriendsSync::merge(
            &[friend(&lena, "Lena"), friend(&max, "Max")],
            &mut state_a,
            None,
            100,
        );
        assert_eq!(account.friends.len(), 2);

        let mut state_b = SyncState::default();
        let (list_b, account2, changed_b) =
            FriendsSync::merge(&[friend(&sam, "Sam")], &mut state_b, Some(&account), 200);
        assert!(changed_b);
        assert_eq!(keys(&list_b), vec![sam.clone(), lena.clone(), max.clone()]);

        // PC A removes Max -> Max removed on PC B too
        list_a.retain(|f| f.key != max);
        let (list_a2, account3, _) =
            FriendsSync::merge(&list_a, &mut state_a, Some(&account2), 300);
        assert_eq!(keys(&list_a2), vec![lena.clone(), sam.clone()]);
        assert!(account3.removed.contains_key(&max));

        let (mut list_b2, _, _) =
            FriendsSync::merge(&list_b, &mut state_b, Some(&account3), 400);
        assert!(!list_b2.iter().any(|f| f.key == max));

        // Max re-added on PC B counts again everywhere
        list_b2.push(friend(&max, "Max"));
        let (_, account4, _) = FriendsSync::merge(&list_b2, &mut state_b, Some(&account3), 500);
        assert!(account4.friends.iter().any(|f| f.key == max));
        assert!(!account4.removed.contains_key(&max));
        let (list_a3, _, _) = FriendsSync::merge(&list_a2, &mut state_a, Some(&account4), 600);
        assert!(list_a3.iter().any(|f| f.key == max));

        // Profile fill-in sets changed = true so Rust persists it
        let mut state_p = SyncState::default();
        let remote_p = FriendsPayload {
            friends: vec![SyncedFriend {
                key: lena.clone(),
                topic: "t".into(),
                name: "Lena".into(),
                picture: Some(TINY_PNG_BASE64.into()),
                added: 5,
                ..Default::default()
            }],
            removed: BTreeMap::new(),
        };
        let (list_p, _, changed_p) =
            FriendsSync::merge(&[friend(&lena, "Lena")], &mut state_p, Some(&remote_p), 10);
        assert!(changed_p);
        assert_eq!(list_p[0].picture.as_deref(), Some(TINY_PNG_BASE64));

        // 365-day removal pruning & saturating subtraction on tiny/negative timestamps
        let mut state_prune = SyncState::default();
        let mut old_remote = FriendsPayload::default();
        old_remote.removed.insert("old".into(), 1_000);
        old_remote
            .removed
            .insert("recent".into(), FriendsSync::ONE_YEAR_MS + 500);
        let (_, pruned, _) = FriendsSync::merge(
            &[],
            &mut state_prune,
            Some(&old_remote),
            FriendsSync::ONE_YEAR_MS + 1_000,
        );
        assert!(!pruned.removed.contains_key("old"));
        assert!(pruned.removed.contains_key("recent"));

        // Extreme negative timestamp does not overflow/panic
        let mut state_min = SyncState::default();
        let (_, _, _) = FriendsSync::merge(&[], &mut state_min, None, i64::MIN);
    }

    #[test]
    fn profile_merge_newer_wins_and_cleans_text_and_color() {
        let mut mine = AppSettings {
            profile_name: Some("Noel".into()),
            ..Default::default()
        };
        let mut state = SyncState::default();
        let (account, changed) = ProfileSync::merge(&mut mine, &mut state, None, 100);
        assert!(!changed);
        assert_eq!(account.name.as_deref(), Some("Noel"));

        let mut other = AppSettings {
            profile_name: Some("Somebody".into()),
            ..Default::default()
        };
        let mut other_state = SyncState::default();
        let (_, changed) = ProfileSync::merge(&mut other, &mut other_state, Some(&account), 200);
        assert!(changed);
        assert_eq!(other.profile_name.as_deref(), Some("Noel"));

        other.profile_status = Some("🎧 in focus".into());
        let (account2, _) = ProfileSync::merge(&mut other, &mut other_state, Some(&account), 300);
        assert_eq!(account2.stamp, 300);
        let (_, changed) = ProfileSync::merge(&mut mine, &mut state, Some(&account2), 400);
        assert!(changed);
        assert_eq!(mine.profile_status.as_deref(), Some("🎧 in focus"));

        // Cleaning control chars & bad color on remote apply
        let mut dirty_remote = account2.clone();
        dirty_remote.name = Some("  Al\x07ice  ".into());
        dirty_remote.color = Some("not-a-hex".into());
        dirty_remote.stamp = 500;
        let (_, changed) = ProfileSync::merge(&mut mine, &mut state, Some(&dirty_remote), 600);
        assert!(changed);
        assert_eq!(mine.profile_name.as_deref(), Some("Alice"));
        assert_eq!(mine.profile_color, None);
    }

    #[test]
    fn account_sync_validates_profile_picture_friend_key_and_server_url() {
        let b64 = |bytes: &[u8]| STANDARD.encode(bytes);

        // Valid tiny 1x1 PNG accepted
        assert_eq!(
            ProfileSync::clean_picture(Some(TINY_PNG_BASE64)).as_deref(),
            Some(TINY_PNG_BASE64)
        );
        assert_eq!(ProfileSync::clean_picture(None), None);
        assert_eq!(ProfileSync::clean_picture(Some("  ")), None);
        assert_eq!(
            ProfileSync::clean_picture_with_max(Some(TINY_PNG_BASE64), 66),
            None,
            "67 bytes are over a cap of 66"
        );

        // Non-image, malformed base64, and oversized PNG (> 512px header) rejected
        assert_eq!(ProfileSync::clean_picture(Some("not-valid-base64!!!")), None);
        assert_eq!(
            ProfileSync::clean_picture(Some(&b64(b"<script>alert(1)</script>"))),
            None
        );
        let mut giant_png_header = [0u8; 32];
        giant_png_header[..24].copy_from_slice(&[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0,
            0, 0x04, 0x00, 0, 0, 0x04, 0x00,
        ]); // 1024x1024 > 512
        assert_eq!(ProfileSync::clean_picture(Some(&b64(&giant_png_header))), None);

        // JPEG: valid 64x64 SOF0 accepted; malformed/truncated/oversized (1024x1024) JPEG rejected
        let valid_jpeg: [u8; 23] = [
            0xFF, 0xD8, // SOI
            0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, // APP0 dummy
            0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x40, 0x00, 0x40, 0x01, 0x01, 0x11, 0x00, // SOF0 64x64
            0xFF, 0xD9, // EOI
        ];
        assert!(ProfileSync::clean_picture(Some(&b64(&valid_jpeg))).is_some());
        assert_eq!(
            ProfileSync::clean_picture(Some(&b64(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xD9]))),
            None
        ); // no SOF
        let mut giant_jpeg = valid_jpeg;
        giant_jpeg[13..17].copy_from_slice(&[0x04, 0x00, 0x04, 0x00]); // 1024x1024 > 512
        assert_eq!(ProfileSync::clean_picture(Some(&b64(&giant_jpeg))), None);

        // WebP: valid VP8/VP8L/VP8X (64x64) accepted; truncated/oversized (1024x1024) WebP rejected
        let mut valid_vp8 = [0u8; 30];
        valid_vp8[..4].copy_from_slice(b"RIFF");
        valid_vp8[8..16].copy_from_slice(b"WEBPVP8 ");
        valid_vp8[23..26].copy_from_slice(&[0x9D, 0x01, 0x2A]);
        valid_vp8[26] = 64;
        valid_vp8[28] = 64; // 64x64
        assert!(ProfileSync::clean_picture(Some(&b64(&valid_vp8))).is_some());
        let mut giant_vp8 = valid_vp8;
        giant_vp8[26..30].copy_from_slice(&[0x00, 0x04, 0x00, 0x04]); // 1024x1024 > 512
        assert_eq!(ProfileSync::clean_picture(Some(&b64(&giant_vp8))), None);
        assert_eq!(
            ProfileSync::clean_picture(Some(&b64(b"RIFF\x10\x00\x00\x00WEBPJUNK"))),
            None
        );

        let mut valid_vp8l = [0u8; 25];
        valid_vp8l[..4].copy_from_slice(b"RIFF");
        valid_vp8l[8..16].copy_from_slice(b"WEBPVP8L");
        valid_vp8l[20] = 0x2F;
        valid_vp8l[21..25].copy_from_slice(&(63u32 | (63u32 << 14)).to_le_bytes()); // 64x64
        assert!(ProfileSync::clean_picture(Some(&b64(&valid_vp8l))).is_some());
        let mut giant_vp8l = valid_vp8l;
        giant_vp8l[21..25].copy_from_slice(&(1023u32 | (1023u32 << 14)).to_le_bytes()); // 1024x1024 > 512
        assert_eq!(ProfileSync::clean_picture(Some(&b64(&giant_vp8l))), None);

        let mut valid_vp8x = [0u8; 30];
        valid_vp8x[..4].copy_from_slice(b"RIFF");
        valid_vp8x[8..16].copy_from_slice(b"WEBPVP8X");
        valid_vp8x[16..20].copy_from_slice(&10u32.to_le_bytes());
        valid_vp8x[24] = 63;
        valid_vp8x[27] = 63; // 64x64
        assert!(ProfileSync::clean_picture(Some(&b64(&valid_vp8x))).is_some());
        let mut giant_vp8x = valid_vp8x;
        giant_vp8x[24] = 0xFF;
        giant_vp8x[25] = 0x03; // 1024 > 512
        assert_eq!(ProfileSync::clean_picture(Some(&b64(&giant_vp8x))), None);

        // GIF: logical screen 1x1 accepted, 513 wide rejected
        assert!(ProfileSync::clean_picture(Some(&b64(b"GIF89a\x01\x00\x01\x00"))).is_some());
        assert_eq!(ProfileSync::clean_picture(Some(&b64(b"GIF89a\x01\x02\x01\x00"))), None);

        // ProfileSync::merge drops invalid remote picture while keeping safe profile fields
        let mut settings = AppSettings {
            profile_name: Some("Local".into()),
            ..Default::default()
        };
        let mut p_state = SyncState::default();
        ProfileSync::merge(
            &mut settings,
            &mut p_state,
            Some(&ProfilePayload {
                name: Some("Remote".into()),
                picture: Some(b64(b"not-an-image")),
                stamp: 100,
                ..Default::default()
            }),
            200,
        );
        assert_eq!(settings.profile_name.as_deref(), Some("Remote"));
        assert_eq!(settings.profile_picture, None);

        // FriendsSync: rejects non-P256 keys and unsafe/non-443/path servers
        let good_key = make_p256_key();
        let p384_key = make_p384_key();

        assert!(FriendsSync::is_valid_friend_key(Some(&good_key)));
        assert!(!FriendsSync::is_valid_friend_key(Some(&p384_key)));
        assert!(!FriendsSync::is_valid_friend_key(Some("not-a-key")));
        assert!(!FriendsSync::is_valid_friend_key(None));
        // The standard alphabet reads too and comes out as base64url
        let standard_key = good_key.replace('-', "+").replace('_', "/");
        assert_eq!(
            FriendsSync::canonicalize_friend_key(Some(&format!(" {standard_key} "))),
            Some(good_key.clone())
        );

        assert_eq!(
            FriendsSync::clean_server(Some("https://relay.holmnotch.ch/")).as_deref(),
            Some("https://relay.holmnotch.ch")
        );
        assert_eq!(FriendsSync::clean_server(Some("https://relay.holmnotch.ch:8443")), None);
        assert_eq!(FriendsSync::clean_server(Some("https://relay.holmnotch.ch/subpath")), None);
        assert_eq!(FriendsSync::clean_server(Some("https://192.168.1.5")), None);
        assert_eq!(FriendsSync::clean_server(Some("http://relay.holmnotch.ch")), None);
        assert_eq!(FriendsSync::clean_server(None), None);

        assert!(FriendsSync::is_valid_topic(Some("wnf-good_1")));
        assert!(!FriendsSync::is_valid_topic(Some("")));
        assert!(!FriendsSync::is_valid_topic(None));

        let mut f_state = SyncState::default();
        let padded_good_key = format!("{good_key}==");
        let synced = |key: &str, topic: &str, name: &str| SyncedFriend {
            key: key.into(),
            topic: topic.into(),
            name: name.into(),
            added: 10,
            ..Default::default()
        };
        let remote_friends = FriendsPayload {
            friends: vec![
                synced(&p384_key, "wnf-bad", "Mallory"),
                synced("garbage", "wnf-bad2", "Evil"),
                synced(&good_key, "../evil/topic", "BadTopic1"),
                synced(&good_key, "wnf-bad?x=1", "BadTopic2"),
                synced(&good_key, &"a".repeat(65), "TooLongTopic"),
                SyncedFriend {
                    server: Some("https://relay.holmnotch.ch:8443/evil".into()),
                    picture: Some("abc".into()),
                    ..synced(&padded_good_key, "wnf-good", "Alice")
                },
            ],
            removed: BTreeMap::new(),
        };
        let (merged, payload, _) = FriendsSync::merge(&[], &mut f_state, Some(&remote_friends), 20);
        assert_eq!(merged.len(), 1);
        let alice = &merged[0];
        assert_eq!(alice.key, good_key); // padded key canonicalized on ingress
        assert_eq!(alice.topic, "wnf-good");
        assert_eq!(alice.server, None); // unsafe non-443/subpath stripped
        assert_eq!(alice.picture, None); // invalid non-image stripped
        assert_eq!(payload.friends.len(), 1);
        assert_eq!(f_state.friends_known, vec![good_key.clone()]);

        // A removal under the padded spelling removes the canonical friend
        let mut removal = FriendsPayload::default();
        removal.removed.insert(padded_good_key, 30);
        let (after, _, _) = FriendsSync::merge(&merged, &mut f_state, Some(&removal), 40);
        assert!(after.is_empty());
    }

    #[test]
    fn identity_sync_decide_all_cases_and_golden_fingerprint() {
        let mut state = SyncState::default();
        assert_eq!(
            IdentitySync::decide(None, 0, None, &state, None),
            IdentityStep::Nothing
        );
        assert_eq!(
            IdentitySync::decide(Some("a"), 3, None, &state, None),
            IdentityStep::Upload
        );
        assert_eq!(
            IdentitySync::decide(None, 0, Some("b"), &state, None),
            IdentityStep::Adopt
        );
        assert_eq!(
            IdentitySync::decide(Some("b"), 3, Some("b"), &state, None),
            IdentityStep::Nothing
        );
        assert_eq!(
            IdentitySync::decide(Some("a"), 0, Some("b"), &state, None),
            IdentityStep::Adopt
        );
        assert_eq!(
            IdentitySync::decide(Some("a"), 3, Some("b"), &state, None),
            IdentityStep::Ask
        );
        assert_eq!(
            IdentitySync::decide(Some("a"), 3, Some("b"), &state, Some(true)),
            IdentityStep::Adopt
        );
        assert_eq!(
            IdentitySync::decide(Some("a"), 3, Some("b"), &state, Some(false)),
            IdentityStep::Upload
        );
        state.identity_fingerprint = Some("a".into());
        assert_eq!(
            IdentitySync::decide(Some("a"), 3, Some("b"), &state, None),
            IdentityStep::Adopt
        );

        // Live FriendIdentity fingerprint check
        let me = FriendIdentity::create("Noel", None).unwrap();
        let pkcs8 = me.export_pkcs8().unwrap();
        let payload = IdentityPayload {
            topic: me.topic.clone(),
            server: None,
            key: STANDARD.encode(pkcs8.as_slice()),
            stamp: 0,
        };
        assert_eq!(
            payload.fingerprint().unwrap(),
            format!("{}|{}", me.topic, me.public_key)
        );

        // Golden vector fingerprint check (Alice)
        let json_text = include_str!("../../../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
        let root: serde_json::Value = serde_json::from_str(json_text).unwrap();
        let alice = &root["friends"]["alice"];
        let alice_pkcs8 = crate::sharing::crypto::hex_decode(alice["pkcs8_der_hex"].as_str().unwrap()).unwrap();
        let alice_topic = alice["topic_v2"].as_str().unwrap();
        let alice_pub = alice["public_key_b64url"].as_str().unwrap();
        let alice_payload = IdentityPayload {
            topic: alice_topic.to_string(),
            server: None,
            key: STANDARD.encode(&alice_pkcs8),
            stamp: 0,
        };
        assert_eq!(
            alice_payload.fingerprint().unwrap(),
            format!("{alice_topic}|{alice_pub}")
        );
    }

    #[test]
    fn golden_profile_payload_json_matches_unsafe_relaxed_escaping() {
        let json_text = include_str!("../../../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
        let root: serde_json::Value = serde_json::from_str(json_text).unwrap();
        let expected = root["account"]["section_plaintext_utf8"].as_str().unwrap();

        let p = ProfilePayload {
            name: Some("Léna".to_string()),
            status: Some("🎧 in focus".to_string()),
            color: Some("#0A84FF".to_string()),
            picture: None,
            stamp: 1764280000,
        };
        let bytes = AccountJson::to_bytes(&p).unwrap();
        assert_eq!(std::str::from_utf8(&bytes).unwrap(), expected);
    }
}

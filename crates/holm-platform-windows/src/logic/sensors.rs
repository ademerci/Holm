//! CapabilityAccessManager ConsentStore parsing, stale filtering, live session matching,
//! and registry/MediaFoundation/audio-session merging (`SensorRecord.cs`, `MicrophoneActivity.cs`,
//! `WindowsSensorPlatform.cs`).

use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};

use holm_core::system::app_volume_list::AudioSessionInfo;
pub use holm_core::system::sensor_use::{Sensor, SensorEntry, SensorUse};
use holm_platform::SensorActivity;

/// Store app entries older than 12 hours with `LastUsedTimeStop == 0` are treated as crash-stale.
pub const STALE_AFTER: SignedDuration = SignedDuration::from_hours(12);

/// Seconds between Windows FILETIME epoch (`1601-01-01T00:00:00Z`) and Unix epoch (`1970-01-01T00:00:00Z`).
const FILETIME_UNIX_EPOCH_DIFF_SECS: i64 = 11_644_473_600;
const TICKS_PER_SEC: i64 = 10_000_000;

pub const KNOWN_NAMES: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("firefox", "Firefox"),
    ("brave", "Brave"),
    ("opera", "Opera"),
    ("librewolf", "LibreWolf"),
    ("Discord", "Discord"),
    ("Teams", "Teams"),
    ("ms-teams", "Teams"),
    ("Zoom", "Zoom"),
    ("slack", "Slack"),
    ("Telegram", "Telegram"),
    ("Signal", "Signal"),
    ("Skype", "Skype"),
    ("WhatsApp", "WhatsApp"),
    ("obs64", "OBS Studio"),
    ("obs32", "OBS Studio"),
    ("Resolve", "DaVinci Resolve"),
    ("CiscoCollabHost", "Webex"),
    ("webexmta", "Webex"),
    ("WhatsAppDesktop", "WhatsApp"),
    ("WindowsCamera", "Camera"),
    ("WindowsSoundRecorder", "Sound Recorder"),
    ("MSTeams", "Teams"),
    ("MicrosoftTeams", "Teams"),
];

pub fn filetime_to_timestamp(ft: i64) -> Option<Timestamp> {
    if ft <= 0 {
        return None;
    }
    let unix_ticks = ft.checked_sub(FILETIME_UNIX_EPOCH_DIFF_SECS * TICKS_PER_SEC)?;
    let secs = unix_ticks.div_euclid(TICKS_PER_SEC);
    let rem_ticks = unix_ticks.rem_euclid(TICKS_PER_SEC);
    let nanos = (rem_ticks as i32) * 100;
    Timestamp::new(secs, nanos).ok()
}

pub fn decode_non_packaged_path(key_name: &str) -> String {
    key_name.replace('#', "\\")
}

pub fn name_of_process(process: &str) -> String {
    for &(key, label) in KNOWN_NAMES {
        if process.eq_ignore_ascii_case(key) {
            return label.to_string();
        }
    }
    process.to_string()
}

/// `"5319275A.WhatsAppDesktop_cv1g1gvanyjgm"` -> `"WhatsApp"`;
/// `"Contoso.PhotoBooth_xyz"` -> `"Photo Booth"`.
pub fn name_of_package(package: &str) -> String {
    let prefix = package.split('_').next().unwrap_or(package);
    let tail = match prefix.rfind('.') {
        Some(dot) => &prefix[dot + 1..],
        None => prefix,
    };
    for &(key, label) in KNOWN_NAMES {
        if tail.eq_ignore_ascii_case(key) {
            return label.to_string();
        }
    }

    let mut spaced = String::with_capacity(tail.len() + 4);
    let mut prev_lower = false;
    for ch in tail.chars() {
        if prev_lower && ch.is_ascii_uppercase() {
            spaced.push(' ');
        }
        spaced.push(ch);
        prev_lower = ch.is_ascii_lowercase();
    }
    if spaced.is_empty() {
        package.to_string()
    } else {
        spaced
    }
}

pub fn matches_recording(
    recorded_path: &str,
    since: Timestamp,
    process_path: &str,
    process_started: Timestamp,
) -> bool {
    recorded_path.eq_ignore_ascii_case(process_path) && process_started <= since
}

pub fn file_stem(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match file.rfind('.') {
        Some(dot) => &file[..dot],
        None => file,
    }
}

/// Resolves the friendly name of a non-packaged executable from `KNOWN_NAMES`,
/// an optional PE `FileDescription` (trimmed, non-empty, `<= 30` chars), or `file_stem(path)`.
pub fn exe_name_from_desc(path: &str, file_desc: Option<&str>) -> String {
    let process = file_stem(path);
    for &(key, label) in KNOWN_NAMES {
        if process.eq_ignore_ascii_case(key) {
            return label.to_string();
        }
    }
    if let Some(desc) = file_desc.map(str::trim)
        && !desc.is_empty()
        && desc.chars().count() <= 30
    {
        return desc.to_string();
    }
    process.to_string()
}

/// Decodes a Windows registry `LastUsedTimeStart`/`LastUsedTimeStop` FILETIME value
/// (`REG_QWORD = 11`, `REG_DWORD = 4`, `REG_BINARY = 3` >= 8 bytes LE).
pub fn decode_reg_filetime(reg_type: u32, bytes: &[u8]) -> i64 {
    const REG_BINARY: u32 = 3;
    const REG_DWORD: u32 = 4;
    const REG_QWORD: u32 = 11;
    match reg_type {
        REG_QWORD if bytes.len() >= 8 => i64::from_le_bytes(bytes[..8].try_into().unwrap()),
        REG_DWORD if bytes.len() >= 4 => u32::from_le_bytes(bytes[..4].try_into().unwrap()) as i64,
        REG_BINARY if bytes.len() >= 8 => i64::from_le_bytes(bytes[..8].try_into().unwrap()),
        _ => 0,
    }
}

pub fn active_sensor_entries(
    sensor: Sensor,
    entries: &[SensorEntry],
    is_running: impl Fn(&str, Timestamp) -> bool,
    now: Timestamp,
    mut exe_name: impl FnMut(&str) -> String,
) -> Vec<SensorUse> {
    let mut out = Vec::new();
    for entry in entries {
        if entry.start <= 0 || entry.stop != 0 {
            continue;
        }
        let Some(since) = filetime_to_timestamp(entry.start) else {
            continue;
        };
        if entry.non_packaged {
            let path = decode_non_packaged_path(&entry.name);
            let process = file_stem(&path);
            if process.is_empty() || !is_running(&path, since) {
                continue;
            }
            out.push(SensorUse::new(sensor, exe_name(&path), process, since));
        } else {
            if since.duration_until(now) > STALE_AFTER {
                continue;
            }
            out.push(SensorUse::new(
                sensor,
                name_of_package(&entry.name),
                &entry.name,
                since,
            ));
        }
    }
    out
}

pub fn stable_live(current: Vec<SensorUse>, previous: &[SensorUse]) -> Vec<SensorUse> {
    current
        .into_iter()
        .map(|mut u| {
            if let Some(prev) = previous
                .iter()
                .find(|old| old.sensor == u.sensor && old.key.eq_ignore_ascii_case(&u.key))
            {
                u.since = prev.since;
            }
            u
        })
        .collect()
}

pub fn active_mic_from_sessions(sessions: &[AudioSessionInfo], now: Timestamp) -> Vec<SensorUse> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for s in sessions {
        if s.state != AudioSessionInfo::ACTIVE
            || s.is_system_sounds
            || s.process_id == 0
            || s.exe_path.is_empty()
        {
            continue;
        }
        let key = file_stem(&s.exe_path);
        if key.is_empty() {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        if seen.insert(lower) {
            out.push(SensorUse::new(
                Sensor::Microphone,
                name_of_process(key),
                key,
                now,
            ));
        }
    }
    out
}

pub fn merge_sensor_uses(
    mut registry: Vec<SensorUse>,
    live_mic: Option<&[SensorUse]>,
    live_cam: Option<&[SensorUse]>,
    observed_live_cam_keys: &HashSet<String>,
) -> Vec<SensorUse> {
    if let Some(mic) = live_mic {
        registry.retain(|u| u.sensor != Sensor::Microphone);
        registry.extend(mic.iter().cloned());
    }
    if let Some(cam) = live_cam {
        registry.retain(|u| {
            !(u.sensor == Sensor::Camera
                && observed_live_cam_keys.contains(&u.key.to_ascii_lowercase()))
        });
        registry.extend(cam.iter().cloned());
    }
    registry.sort_by(|a, b| {
        let a_cam = if a.sensor == Sensor::Camera { 0 } else { 1 };
        let b_cam = if b.sensor == Sensor::Camera { 0 } else { 1 };
        a_cam.cmp(&b_cam).then_with(|| a.since.cmp(&b.since))
    });
    registry
}

pub fn to_sensor_activities(uses: &[SensorUse]) -> Vec<SensorActivity> {
    uses.iter()
        .map(|u| SensorActivity {
            camera: u.sensor == Sensor::Camera,
            name: u.name.clone(),
            key: u.key.clone(),
            since: u.since,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts_to_filetime(ts: Timestamp) -> i64 {
        let secs = ts.as_second() + FILETIME_UNIX_EPOCH_DIFF_SECS;
        secs * TICKS_PER_SEC + (ts.subsec_nanosecond() as i64) / 100
    }

    #[test]
    fn known_names_filetime_and_package_naming() {
        assert_eq!(KNOWN_NAMES.len(), 25);
        assert_eq!(name_of_process("obs64"), "OBS Studio");
        assert_eq!(name_of_process("MS-TEAMS"), "Teams");
        assert_eq!(name_of_process("customapp"), "customapp");

        assert_eq!(filetime_to_timestamp(0), None);
        assert_eq!(filetime_to_timestamp(-42), None);
        assert_eq!(filetime_to_timestamp(i64::MAX), None);
        let unix_epoch_ft = FILETIME_UNIX_EPOCH_DIFF_SECS * TICKS_PER_SEC;
        assert_eq!(filetime_to_timestamp(unix_epoch_ft), Some(Timestamp::UNIX_EPOCH));

        assert_eq!(
            decode_non_packaged_path("C:#Apps#obs64.exe"),
            r"C:\Apps\obs64.exe"
        );
        assert_eq!(
            name_of_package("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
            "WhatsApp"
        );
        assert_eq!(
            name_of_package("Contoso.PhotoBooth_xyz"),
            "Photo Booth"
        );
    }

    #[test]
    fn active_entries_stale_cutoff_and_matches_recording() {
        let now: Timestamp = "2026-11-29T12:00:00Z".parse().unwrap();
        let fresh = now - SignedDuration::from_hours(12) + SignedDuration::from_secs(1);
        let stale = now - SignedDuration::from_hours(12) - SignedDuration::from_secs(1);

        let entries = vec![
            // Stopped -> ignored
            SensorEntry::new("Contoso.Cam_1", false, ts_to_filetime(fresh), ts_to_filetime(now)),
            // Store fresh -> kept
            SensorEntry::new("Contoso.PhotoBooth_1", false, ts_to_filetime(fresh), 0),
            // Store stale (>12h) -> dropped
            SensorEntry::new("Contoso.OldApp_1", false, ts_to_filetime(stale), 0),
            // NonPackaged running -> kept
            SensorEntry::new("C:#Apps#obs64.exe", true, ts_to_filetime(fresh), 0),
            // NonPackaged crashed (not running) -> dropped
            SensorEntry::new("C:#Apps#crashed.exe", true, ts_to_filetime(fresh), 0),
        ];

        let proc_started = fresh - SignedDuration::from_secs(60);
        let active = active_sensor_entries(
            Sensor::Camera,
            &entries,
            |path, since| matches_recording(path, since, r"c:\apps\obs64.exe", proc_started),
            now,
            |path| name_of_process(file_stem(path)),
        );
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].name, "Photo Booth");
        assert_eq!(active[1].name, "OBS Studio");

        // Process restarted AFTER recording timestamp -> crash-stale rejected
        assert!(!matches_recording(
            r"C:\Apps\obs64.exe",
            fresh,
            r"C:\Apps\obs64.exe",
            fresh + SignedDuration::from_secs(1),
        ));
    }

    #[test]
    fn stable_live_mic_sessions_and_directshow_merge() {
        let t0: Timestamp = "2026-11-29T10:00:00Z".parse().unwrap();
        let t1: Timestamp = "2026-11-29T10:05:00Z".parse().unwrap();
        let prev = vec![SensorUse::new(Sensor::Microphone, "Discord", "Discord", t0)];
        let curr = vec![SensorUse::new(Sensor::Microphone, "Discord", "discord", t1)];
        let stabilized = stable_live(curr, &prev);
        assert_eq!(stabilized[0].since, t0);

        let sessions = vec![
            AudioSessionInfo {
                process_id: 0,
                exe_path: r"C:\Apps\idle.exe".into(),
                name: "Idle".into(),
                state: AudioSessionInfo::ACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 5,
                exe_path: "".into(),
                name: "System".into(),
                state: AudioSessionInfo::ACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: true,
            },
            AudioSessionInfo {
                process_id: 10,
                exe_path: r"C:\Apps\Discord.exe".into(),
                name: "Discord".into(),
                state: AudioSessionInfo::ACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 11,
                exe_path: r"C:\Apps\discord.exe".into(),
                name: "Discord".into(),
                state: AudioSessionInfo::ACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: false,
            },
            AudioSessionInfo {
                process_id: 12,
                exe_path: r"C:\Apps\Zoom.exe".into(),
                name: "Zoom".into(),
                state: AudioSessionInfo::INACTIVE,
                volume: 1.0,
                muted: false,
                is_system_sounds: false,
            },
        ];
        let mic = active_mic_from_sessions(&sessions, t1);
        assert_eq!(mic.len(), 1);
        assert_eq!(mic[0].name, "Discord");

        let registry = vec![
            SensorUse::new(Sensor::Microphone, "OldMic", "oldmic", t0),
            SensorUse::new(Sensor::Camera, "OBS Studio", "obs64", t0),
            SensorUse::new(Sensor::Camera, "Zoom", "zoom", t0),
        ];
        let live_cam = vec![SensorUse::new(Sensor::Camera, "Zoom", "zoom", t1)];
        let observed: HashSet<String> = ["zoom".to_string()].into_iter().collect();
        let merged = merge_sensor_uses(registry, Some(&mic), Some(&live_cam), &observed);
        assert_eq!(merged.len(), 3);
        // Camera entries come before Microphone, sorted by since
        assert_eq!(merged[0].key, "obs64"); // preserved DirectShow virtual camera
        assert_eq!(merged[1].key, "zoom");
        assert_eq!(merged[2].key, "Discord");
    }

    #[test]
    fn exe_name_from_desc_and_reg_filetime_decoding() {
        // KNOWN_NAMES wins over FileDescription
        assert_eq!(
            exe_name_from_desc(r"C:\Program Files\OBS\obs64.exe", Some("Open Broadcaster")),
            "OBS Studio"
        );
        // Trimmed description <= 30 chars used when unknown
        assert_eq!(
            exe_name_from_desc(r"C:\Apps\recorder.exe", Some("  Screen Recorder  ")),
            "Screen Recorder"
        );
        // Empty or > 30 chars falls back to file_stem
        assert_eq!(
            exe_name_from_desc(r"C:\Apps\recorder.exe", Some("   ")),
            "recorder"
        );
        assert_eq!(
            exe_name_from_desc(
                r"C:\Apps\recorder.exe",
                Some("A very long application description exceeding thirty chars")
            ),
            "recorder"
        );
        assert_eq!(exe_name_from_desc(r"C:\Apps\recorder.exe", None), "recorder");

        let ft: i64 = 133_500_000_000_000_000;
        assert_eq!(decode_reg_filetime(11, &ft.to_le_bytes()), ft);
        assert_eq!(decode_reg_filetime(3, &ft.to_le_bytes()), ft);
        assert_eq!(decode_reg_filetime(4, &42u32.to_le_bytes()), 42);
        assert_eq!(decode_reg_filetime(11, &[0u8; 7]), 0);
        assert_eq!(decode_reg_filetime(4, &[0u8; 3]), 0);
        assert_eq!(decode_reg_filetime(1, &ft.to_le_bytes()), 0);
    }
}

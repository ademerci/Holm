//! Media player AUMID / executable naming and GSMTC session selection rules
//! (`WindowsMediaPlatform.cs`).

pub const KNOWN_APPS: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("firefox", "Firefox"),
    ("308046B0AF4A39CB", "Firefox"),
    ("spotify", "Spotify"),
    ("spotifymusic", "Spotify"),
    ("zunemusic", "Media Player"),
    ("vlc", "VLC"),
    ("opera", "Opera"),
    ("brave", "Brave"),
    ("discord", "Discord"),
    ("applemusicwin", "Apple Music"),
    ("tidal", "TIDAL"),
    ("deezer", "Deezer"),
    ("amazonmusic", "Amazon Music"),
];

/// Maps a Windows `SourceAppUserModelId` (`Publisher.Package_hash!AppId` or a desktop `.exe` path)
/// to a friendly display name matching `WindowsMediaPlatform.FriendlyAppName`.
pub fn friendly_app_name(aumid: Option<&str>) -> String {
    let Some(raw) = aumid else {
        return String::new();
    };
    if raw.trim().is_empty() {
        return String::new();
    }

    let name: String;
    if let Some(bang) = raw.find('!') {
        let app_id = &raw[bang + 1..];
        let mut package = &raw[..bang];
        if let Some(underscore) = package.find('_')
            && underscore > 0
        {
            package = &package[..underscore];
        }
        let chosen = if app_id.eq_ignore_ascii_case("App") {
            package
        } else {
            app_id
        };
        name = match chosen.rfind('.') {
            Some(dot) => chosen[dot + 1..].to_string(),
            None => chosen.to_string(),
        };
    } else {
        let file = raw.rsplit(['\\', '/']).next().unwrap_or(raw);
        let bytes = file.as_bytes();
        name = if bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
            file.get(..file.len() - 4).unwrap_or(file).to_string()
        } else {
            file.to_string()
        };
    }

    for &(key, label) in KNOWN_APPS {
        if name.eq_ignore_ascii_case(key) {
            return label.to_string();
        }
    }

    let mut chars = name.chars();
    match chars.next() {
        Some(first) => {
            let mut out: String = first.to_uppercase().collect();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Chooses the active GSMTC session index, preferring whatever is actually playing:
/// `current` if playing -> first playing session -> `current` -> first session.
pub fn select_session_index(current: Option<usize>, playing: &[bool]) -> Option<usize> {
    if playing.is_empty() {
        return None;
    }
    if let Some(cur) = current
        && playing.get(cur).copied() == Some(true)
    {
        return Some(cur);
    }
    if let Some(first_playing) = playing.iter().position(|&p| p) {
        return Some(first_playing);
    }
    if let Some(cur) = current
        && cur < playing.len()
    {
        return Some(cur);
    }
    Some(0)
}

/// Converts WinRT `MediaPlaybackAutoRepeatMode` (`0`=None, `1`=Track, `2`=List) to `MediaState.repeat`.
pub const fn repeat_mode_from_winrt(mode: i32) -> i32 {
    match mode {
        1 => 1,
        2 => 2,
        _ => 0,
    }
}

/// Converts `MediaState.repeat` (`0` off, `1` track, `2` list) to WinRT `MediaPlaybackAutoRepeatMode`.
pub const fn winrt_repeat_from_mode(mode: i32) -> i32 {
    match mode {
        1 => 1,
        2 => 2,
        _ => 0,
    }
}

const WINRT_TICKS_PER_SEC: i64 = 10_000_000;

/// Converts a WinRT `Windows.Foundation.TimeSpan` (`100ns` ticks) to `jiff::SignedDuration`.
pub fn winrt_timespan_to_duration(ticks: i64) -> jiff::SignedDuration {
    let secs = ticks / WINRT_TICKS_PER_SEC;
    let rem = ticks % WINRT_TICKS_PER_SEC;
    jiff::SignedDuration::new(secs, (rem * 100) as i32)
}

/// Converts a `jiff::SignedDuration` to WinRT `100ns` ticks, saturating on `i64` overflow.
pub fn duration_to_winrt_ticks(d: jiff::SignedDuration) -> i64 {
    (d.as_nanos() / 100).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Converts a WinRT `Windows.Foundation.DateTime.UniversalTime` (`100ns` ticks since `1601-01-01T00:00:00Z`)
/// to `jiff::Timestamp`.
pub fn winrt_datetime_to_timestamp(universal_time: i64) -> Option<jiff::Timestamp> {
    crate::logic::sensors::filetime_to_timestamp(universal_time)
}

/// Computes the target GSMTC `TryChangePlaybackPositionAsync` tick value from `session_start_ticks`
/// and a relative seek position.
pub fn compute_seek_ticks(session_start_ticks: i64, pos: jiff::SignedDuration) -> i64 {
    session_start_ticks.saturating_add(duration_to_winrt_ticks(pos))
}

pub const fn can_play_pause_from_flags(toggle: bool, play: bool, pause: bool) -> bool {
    toggle || play || pause
}

pub fn normalize_playback_rate(rate: Option<f64>) -> f64 {
    match rate {
        Some(r) if r.is_finite() && r > 0.0 => r,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_app_name_store_and_desktop_parity() {
        assert_eq!(friendly_app_name(None), "");
        assert_eq!(friendly_app_name(Some("")), "");
        assert_eq!(friendly_app_name(Some("   \t")), "");

        // All 15 KNOWN_APPS
        assert_eq!(friendly_app_name(Some("chrome.exe")), "Chrome");
        assert_eq!(friendly_app_name(Some(r"C:\Program Files\Edge\MSEDGE.EXE")), "Edge");
        assert_eq!(friendly_app_name(Some("firefox.exe")), "Firefox");
        assert_eq!(friendly_app_name(Some("308046B0AF4A39CB")), "Firefox");
        assert_eq!(friendly_app_name(Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")), "Spotify");
        assert_eq!(friendly_app_name(Some("Spotify.exe")), "Spotify");
        assert_eq!(friendly_app_name(Some("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic")), "Media Player");
        assert_eq!(friendly_app_name(Some("/usr/bin/vlc")), "VLC");
        assert_eq!(friendly_app_name(Some("opera.exe")), "Opera");
        assert_eq!(friendly_app_name(Some("BraveSoftware.Brave!brave")), "Brave");
        assert_eq!(friendly_app_name(Some("Discord.exe")), "Discord");
        assert_eq!(
            friendly_app_name(Some("com.squirrel.Discord.Discord")),
            "Com.squirrel.Discord.Discord"
        );
        assert_eq!(friendly_app_name(Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App")), "Apple Music");
        assert_eq!(friendly_app_name(Some("TIDAL.exe")), "TIDAL");
        assert_eq!(friendly_app_name(Some("Deezer.62021768415AF_q79m6f7q45g1a!App")), "62021768415AF");
        assert_eq!(friendly_app_name(Some("deezer.exe")), "Deezer");
        assert_eq!(friendly_app_name(Some("Amazon.AmazonMusic_abc!App")), "Amazon Music");

        // Store AUMID !App vs !CustomAppId
        assert_eq!(friendly_app_name(Some("Contoso.CoolPlayer_12345!App")), "CoolPlayer");
        assert_eq!(friendly_app_name(Some("Contoso.Pkg_12345!Vendor.myPlayer")), "MyPlayer");
        assert_eq!(friendly_app_name(Some("foobar.exe")), "Foobar");
    }

    #[test]
    fn friendly_app_name_handles_multibyte_utf8_without_panicking() {
        assert_eq!(friendly_app_name(Some("€€")), "€€");
        assert_eq!(friendly_app_name(Some("€€€")), "€€€");
        assert_eq!(friendly_app_name(Some("a€€€€")), "A€€€€");
        assert_eq!(friendly_app_name(Some("€€€€€.EXE")), "€€€€€");
        assert_eq!(friendly_app_name(Some(r"C:\€€\€€€\müsic.exe")), "Müsic");
    }

    #[test]
    fn select_session_index_prefers_playing() {
        assert_eq!(select_session_index(None, &[]), None);
        assert_eq!(select_session_index(Some(0), &[]), None);
        assert_eq!(select_session_index(Some(1), &[true, true]), Some(1));
        assert_eq!(select_session_index(Some(0), &[false, true]), Some(1));
        assert_eq!(select_session_index(Some(1), &[false, false]), Some(1));
        assert_eq!(select_session_index(Some(9), &[false, false]), Some(0));
        assert_eq!(select_session_index(None, &[false, true, true]), Some(1));
        assert_eq!(select_session_index(None, &[false, false]), Some(0));
    }

    #[test]
    fn winrt_timespan_datetime_seek_and_playback_flags() {
        let d = winrt_timespan_to_duration(125_500_000); // 12.55s
        assert_eq!(d, jiff::SignedDuration::new(12, 550_000_000));
        assert_eq!(duration_to_winrt_ticks(d), 125_500_000);

        let neg = winrt_timespan_to_duration(-15_000_000); // -1.5s
        assert_eq!(neg, jiff::SignedDuration::new(-1, -500_000_000));
        assert_eq!(duration_to_winrt_ticks(neg), -15_000_000);

        assert_eq!(
            duration_to_winrt_ticks(jiff::SignedDuration::MAX),
            i64::MAX
        );
        assert_eq!(
            duration_to_winrt_ticks(jiff::SignedDuration::MIN),
            i64::MIN
        );

        let unix_epoch_ticks = 11_644_473_600_i64 * 10_000_000_i64;
        assert_eq!(
            winrt_datetime_to_timestamp(unix_epoch_ticks),
            Some(jiff::Timestamp::UNIX_EPOCH)
        );
        assert_eq!(winrt_datetime_to_timestamp(0), None);
        assert_eq!(winrt_datetime_to_timestamp(-1), None);

        assert_eq!(
            compute_seek_ticks(1_000_000_000, jiff::SignedDuration::from_secs(30)),
            1_300_000_000
        );
        assert_eq!(
            compute_seek_ticks(i64::MAX - 5, jiff::SignedDuration::from_secs(1)),
            i64::MAX
        );

        assert!(!can_play_pause_from_flags(false, false, false));
        assert!(can_play_pause_from_flags(true, false, false));
        assert!(can_play_pause_from_flags(false, true, false));
        assert!(can_play_pause_from_flags(false, false, true));

        assert_eq!(normalize_playback_rate(None), 1.0);
        assert_eq!(normalize_playback_rate(Some(0.0)), 1.0);
        assert_eq!(normalize_playback_rate(Some(-1.5)), 1.0);
        assert_eq!(normalize_playback_rate(Some(f64::NAN)), 1.0);
        assert_eq!(normalize_playback_rate(Some(f64::INFINITY)), 1.0);
        assert_eq!(normalize_playback_rate(Some(1.5)), 1.5);
    }
}

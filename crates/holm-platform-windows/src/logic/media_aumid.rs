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
        name = if file.len() >= 4 && file[file.len() - 4..].eq_ignore_ascii_case(".exe") {
            file[..file.len() - 4].to_string()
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
}

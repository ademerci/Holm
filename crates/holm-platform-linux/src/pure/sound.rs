//! Sound rules of steps P.4 (volume), P.6 (output symbol), P.7 (mixer rows) and P.8 (recording programs).

/// `PA_VOLUME_NORM`: 100 % on one channel.
pub const NORM: u32 = 0x10000;

/// Level of a sink: the loudest channel ÷ `NORM`, at most 1 (P.4).
pub fn level(channels: &[u32]) -> f32 {
    let loudest = channels.iter().copied().max().unwrap_or(0);
    (loudest as f32 / NORM as f32).min(1.0)
}

/// The channel volumes after setting level `v` (P.4): balance kept; `v = 1.0` above 100 % changes nothing.
pub fn set_level(channels: &[u32], v: f32) -> Vec<u32> {
    let v = v.clamp(0.0, 1.0);
    let loudest = channels.iter().copied().max().unwrap_or(0);
    if v >= 1.0 && loudest > NORM {
        return channels.to_vec();
    }
    let target = (v * NORM as f32).round() as u64;
    if loudest == 0 {
        return vec![target as u32; channels.len()];
    }
    channels
        .iter()
        .map(|&c| ((c as u64 * target + loudest as u64 / 2) / loudest as u64) as u32)
        .collect()
}

/// `SetVolume(level > 0)` also unmutes (P.4).
pub fn unmutes(v: f32) -> bool {
    v > 0.0
}

/// A read change is Holm's own when mute matches and each channel is within 1 % of what Holm set (P.4).
pub fn is_own_change(expected: &[u32], expected_mute: bool, read: &[u32], read_mute: bool) -> bool {
    expected_mute == read_mute
        && expected.len() == read.len()
        && expected
            .iter()
            .zip(read)
            .all(|(&e, &r)| (e as i64 - r as i64).unsigned_abs() * 100 <= NORM as u64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputSymbol {
    Headphones,
    Headset,
    Display,
    Speakers,
}

/// The symbol of an output (P.6): form factor first, else the active port name.
pub fn output_symbol(form_factor: Option<&str>, active_port: Option<&str>) -> OutputSymbol {
    match form_factor.unwrap_or("") {
        "headphone" => return OutputSymbol::Headphones,
        "headset" | "handset" | "hands-free" => return OutputSymbol::Headset,
        "tv" | "display" => return OutputSymbol::Display,
        _ => {}
    }
    let port = active_port.unwrap_or("").to_ascii_lowercase();
    if port.contains("hdmi") || port.contains("displayport") {
        OutputSymbol::Display
    } else if port.contains("headphone") {
        OutputSymbol::Headphones
    } else {
        OutputSymbol::Speakers
    }
}

/// One sink input as the server reports it (P.7).
#[derive(Clone, Debug, Default)]
pub struct SinkInput {
    pub role: Option<String>,
    pub pid: Option<u32>,
    pub binary: Option<String>,
    pub app_name: Option<String>,
    pub icon_name: Option<String>,
    pub channels: Vec<u32>,
    pub muted: bool,
    pub corked: bool,
}

/// One mixer row before its icon is found; `app` is the grouping key, `icon` the icon name to look up (N.5).
#[derive(Clone, Debug, PartialEq)]
pub struct MixerRow {
    pub app: String,
    pub name: String,
    pub icon: String,
    pub level: f32,
    pub muted: bool,
    pub playing: bool,
}

/// The rows of `media.md` X2 (P.7): at most 6, playing first, then by name.
pub fn mixer_rows(inputs: &[SinkInput], own_pid: u32) -> Vec<MixerRow> {
    let mut rows: Vec<MixerRow> = Vec::new();
    for i in inputs {
        if i.role.as_deref() == Some("event") || i.pid.is_none_or(|p| p == own_pid) {
            continue;
        }
        let Some(binary) = i.binary.as_deref().filter(|b| !b.is_empty()) else {
            continue;
        };
        let key = binary.to_lowercase();
        let lvl = level(&i.channels);
        match rows.iter_mut().find(|r| r.app == key) {
            Some(r) => {
                r.level = r.level.max(lvl);
                r.muted &= i.muted;
                r.playing |= !i.corked;
            }
            None => rows.push(MixerRow {
                app: key,
                name: i
                    .app_name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| binary.to_string()),
                icon: i
                    .icon_name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| binary.to_string()),
                level: lvl,
                muted: i.muted,
                playing: !i.corked,
            }),
        }
    }
    rows.sort_by(|a, b| {
        b.playing
            .cmp(&a.playing)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows.truncate(6);
    rows
}

/// The `key` spelling of P.8.
pub fn program_key(binary: &str) -> String {
    match binary {
        "google-chrome" | "google-chrome-stable" | "chrome" => "chrome",
        "chromium" | "chromium-browser" | "chromium-browse" => "chromium",
        "brave" | "brave-browser" => "brave",
        "microsoft-edge" | "msedge" => "msedge",
        "firefox" | "firefox-bin" | "firefox-esr" => "firefox",
        "zoom" | "ZoomWebviewHost" => "Zoom",
        "teams" | "teams-for-linux" => "Teams",
        "discord" => "Discord",
        "telegram-desktop" => "Telegram",
        "signal-desktop" => "Signal",
        "skypeforlinux" => "Skype",
        "whatsapp-for-linux" => "WhatsApp",
        other => other,
    }
    .to_string()
}

/// The shown `name` of P.8, from `application.name` (else the binary).
pub fn program_name(app_name: &str) -> String {
    let k = program_key(app_name);
    let fixed = match k.as_str() {
        "chrome" => "Chrome",
        "chromium" => "Chromium",
        "brave" => "Brave",
        "msedge" => "Edge",
        "firefox" => "Firefox",
        "slack" => "Slack",
        "obs" => "OBS Studio",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    let mut c = k.chars();
    match c.next() {
        Some(f) if f.is_lowercase() && !k.contains(char::is_whitespace) => {
            f.to_uppercase().chain(c).collect()
        }
        _ => k,
    }
}

/// One source output (P.8).
#[derive(Clone, Debug, Default)]
pub struct SourceOutput {
    pub source_name: String,
    pub corked: bool,
    pub pid: Option<u32>,
    pub binary: Option<String>,
    pub app_name: Option<String>,
    pub media_name: Option<String>,
}

/// `(name, key)` of a recording program, or none when P.8 leaves the stream out. Unnamed holders give empty texts.
pub fn recorder(o: &SourceOutput, own_pid: u32) -> Option<(String, String)> {
    if o.source_name.ends_with(".monitor")
        || o.corked
        || o.pid == Some(own_pid)
        || o.binary.as_deref() == Some("pavucontrol")
        || o.media_name.as_deref() == Some("Peak detect")
    {
        return None;
    }
    let bin = o.binary.as_deref().filter(|b| !b.is_empty());
    if matches!(bin, Some("pipewire" | "wireplumber")) {
        return Some((String::new(), String::new()));
    }
    let app = o.app_name.as_deref().filter(|n| !n.is_empty());
    let key_src = bin.or(app)?;
    let name_src = app.or(bin)?;
    Some((program_name(name_src), program_key(key_src)))
}

/// P.5: the root mean square of one fragment of `s16le` samples, 0 to 1.
pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&x| (x as f64 / 32768.0).powi(2)).sum();
    ((sum / samples.len() as f64).sqrt() as f32).min(1.0)
}

/// P.3: the pause before connect try `n` (0 is the first retry): 2, 4, 8, 16, then 30 s for ever.
pub fn reconnect_pause(n: u32) -> u64 {
    [2, 4, 8, 16].get(n as usize).copied().unwrap_or(30)
}

/// P.9: a call stream that failed, by the `libpulse` error number: access denied, no device, busy, else failed.
pub fn call_failure(errno: i32) -> holm_platform::CallDeviceResult {
    use holm_platform::CallDeviceResult::*;
    match errno {
        1 => Blocked, // PA_ERR_ACCESS
        5 => Missing, // PA_ERR_NOENTITY
        26 => InUse,  // PA_ERR_BUSY
        _ => Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_math_keeps_balance() {
        let ch = [NORM / 2, NORM / 4];
        assert_eq!(level(&ch), 0.5);
        assert_eq!(set_level(&ch, 1.0), vec![NORM, NORM / 2]);
        assert_eq!(set_level(&[0, 0], 0.5), vec![NORM / 2, NORM / 2]);
        assert_eq!(level(&[NORM * 3 / 2]), 1.0);
    }

    #[test]
    fn full_volume_above_100_changes_nothing() {
        let ch = [NORM * 3 / 2, NORM];
        assert_eq!(set_level(&ch, 1.0), ch.to_vec());
        assert!(set_level(&ch, 0.5)[0] < NORM);
        assert!(unmutes(0.1) && !unmutes(0.0));
    }

    #[test]
    fn own_change_within_one_percent() {
        assert!(is_own_change(&[NORM], false, &[NORM - 600], false));
        assert!(!is_own_change(&[NORM], false, &[NORM - 700], false));
        assert!(!is_own_change(&[NORM], false, &[NORM], true));
    }

    #[test]
    fn form_factor_table() {
        assert_eq!(output_symbol(Some("headset"), None), OutputSymbol::Headset);
        assert_eq!(
            output_symbol(Some("hands-free"), None),
            OutputSymbol::Headset
        );
        assert_eq!(
            output_symbol(Some("headphone"), None),
            OutputSymbol::Headphones
        );
        assert_eq!(output_symbol(Some("tv"), None), OutputSymbol::Display);
        assert_eq!(
            output_symbol(None, Some("hdmi-output-0")),
            OutputSymbol::Display
        );
        assert_eq!(
            output_symbol(None, Some("analog-output-headphones")),
            OutputSymbol::Headphones
        );
        assert_eq!(
            output_symbol(Some("internal"), Some("analog-output-speaker")),
            OutputSymbol::Speakers
        );
    }

    fn input(bin: &str, name: &str, lvl: u32, corked: bool) -> SinkInput {
        SinkInput {
            pid: Some(7),
            binary: Some(bin.into()),
            app_name: Some(name.into()),
            channels: vec![lvl],
            corked,
            ..Default::default()
        }
    }

    #[test]
    fn two_streams_one_row_and_order() {
        let mut ev = input("x", "X", NORM, false);
        ev.role = Some("event".into());
        let mut own = input("holm", "Holm", NORM, false);
        own.pid = Some(1);
        let mut nopid = input("y", "Y", NORM, false);
        nopid.pid = None;
        let mut muted = input("Firefox", "Firefox B", NORM / 2, true);
        muted.muted = true;
        let rows = mixer_rows(
            &[
                input("firefox", "Firefox", NORM / 4, true),
                muted,
                input("zed", "zed", NORM, false),
                ev,
                own,
                nopid,
            ],
            1,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].app, "zed");
        assert_eq!(
            (
                rows[1].name.as_str(),
                rows[1].level,
                rows[1].muted,
                rows[1].playing
            ),
            ("Firefox", 0.5, false, false)
        );
        let many: Vec<_> = (0..9)
            .map(|i| input(&format!("a{i}"), &format!("a{i}"), NORM, false))
            .collect();
        assert_eq!(mixer_rows(&many, 1).len(), 6);
    }

    #[test]
    fn recorder_names() {
        let o = |bin: &str, app: &str| SourceOutput {
            source_name: "alsa_input.pci".into(),
            pid: Some(5),
            binary: Some(bin.into()),
            app_name: Some(app.into()),
            ..Default::default()
        };
        assert_eq!(
            recorder(&o("google-chrome-stable", "Google Chrome"), 1),
            Some(("Google Chrome".into(), "chrome".into()))
        );
        assert_eq!(
            recorder(&o("chromium-browser", "chromium-browser"), 1),
            Some(("Chromium".into(), "chromium".into()))
        );
        assert_eq!(
            recorder(&o("obs", "obs"), 1),
            Some(("OBS Studio".into(), "obs".into()))
        );
        assert_eq!(
            recorder(&o("teams-for-linux", "teams-for-linux"), 1),
            Some(("Teams".into(), "Teams".into()))
        );
        assert_eq!(
            recorder(&o("audacity", "audacity"), 1),
            Some(("Audacity".into(), "audacity".into()))
        );
        assert_eq!(
            recorder(&o("wireplumber", "x"), 1),
            Some((String::new(), String::new()))
        );
        assert_eq!(recorder(&o("pavucontrol", "x"), 1), None);
        let mut m = o("a", "a");
        m.source_name = "sink.monitor".into();
        assert_eq!(recorder(&m, 1), None);
        let mut p = o("a", "a");
        p.media_name = Some("Peak detect".into());
        assert_eq!(recorder(&p, 1), None);
        assert_eq!(recorder(&o("a", "a"), 5), None);
    }

    #[test]
    fn loudness_rms_and_pauses_and_call_failures() {
        assert_eq!(rms(&[]), 0.0);
        assert_eq!(rms(&[0; 80]), 0.0);
        assert!((rms(&[16384; 80]) - 0.5).abs() < 1e-6);
        assert!((rms(&[i16::MIN; 80]) - 1.0).abs() < 1e-6);
        let p: Vec<u64> = (0..7).map(reconnect_pause).collect();
        assert_eq!(p, [2, 4, 8, 16, 30, 30, 30]);
        use holm_platform::CallDeviceResult::*;
        assert_eq!(call_failure(1), Blocked);
        assert_eq!(call_failure(5), Missing);
        assert_eq!(call_failure(26), InUse);
        assert_eq!(call_failure(6), Failed);
    }
}

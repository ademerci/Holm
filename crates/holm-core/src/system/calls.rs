use super::sensor_use::{Sensor, SensorUse};

/// Tells a call from other recording: a call app (or a browser, for Meet and the like) using the microphone.
pub struct Calls;

impl Calls {
    const APPS: &[&'static str] = &[
        "Discord",
        "DiscordPTB",
        "DiscordCanary",
        "Teams",
        "ms-teams",
        "Zoom",
        "slack",
        "Telegram",
        "Signal",
        "Skype",
        "WhatsApp",
        "WhatsApp.Root",
        "CiscoCollabHost",
        "webexmta",
        "Webex",
    ];

    const BROWSERS: &[&'static str] = &[
        "chrome",
        "msedge",
        "firefox",
        "brave",
        "opera",
        "librewolf",
        "vivaldi",
    ];

    /// Parts of Store app package names.
    const PACKAGES: &[&'static str] = &[
        "WhatsAppDesktop",
        "MSTeams",
        "MicrosoftTeams",
        "SkypeApp",
        "TelegramDesktop",
        "Zoom",
    ];

    pub fn is_call_app(key: &str) -> bool {
        Self::APPS.iter().any(|a| a.eq_ignore_ascii_case(key))
            || Self::is_browser(key)
            || Self::PACKAGES
                .iter()
                .any(|p| contains_ascii_ignore_case(key, p))
    }

    pub fn is_browser(key: &str) -> bool {
        Self::BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(key))
    }

    /// The call going on: a call app before a browser, the longest running first.
    pub fn current(uses: &[SensorUse]) -> Option<&SensorUse> {
        uses.iter()
            .filter(|u| u.sensor == Sensor::Microphone && Self::is_call_app(&u.key))
            .min_by_key(|u| (if Self::is_browser(&u.key) { 1u8 } else { 0u8 }, u.since))
    }

    /// `"Discord call"`, `"Call in Chrome"`.
    pub fn title(call: &SensorUse) -> String {
        if Self::is_browser(&call.key) {
            format!("Call in {}", call.name)
        } else {
            format!("{} call", call.name)
        }
    }
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// Pauses music when a call starts and resumes it when the call ends, only if Holm paused it
/// and the user hasn't manually resumed or switched players.
#[derive(Debug, Default)]
pub struct CallPause {
    call: Option<String>,
    paused: Option<String>,
    saw_paused: bool,
}

impl CallPause {
    pub fn new() -> Self {
        Self::default()
    }

    /// True while Holm is holding the player paused for the current call.
    pub fn holding(&self) -> bool {
        self.paused.is_some()
    }

    /// Returns `(pause, resume)` indicating whether to pause now or resume now.
    pub fn update(&mut self, call: Option<&str>, playing: bool, player: &str) -> (bool, bool) {
        if let Some(c) = call
            && self.call.is_none()
        {
            self.call = Some(c.to_string());
            if playing && !player.is_empty() {
                self.paused = Some(player.to_string());
                self.saw_paused = false;
                return (true, false);
            }
            return (false, false);
        }
        if call.is_none() && self.call.is_some() {
            self.call = None;
            let resume = self
                .paused
                .as_deref()
                .is_some_and(|p| !playing && p.eq_ignore_ascii_case(player));
            self.paused = None;
            return (false, resume);
        }
        if let Some(c) = call {
            self.call = Some(c.to_string());
        }
        self.follow(playing, player);
        (false, false)
    }

    fn follow(&mut self, playing: bool, player: &str) {
        let Some(p) = self.paused.as_deref() else {
            return;
        };
        if !p.eq_ignore_ascii_case(player) && !player.is_empty() {
            self.paused = None;
            return;
        }
        if !playing {
            self.saw_paused = true;
        } else if self.saw_paused {
            self.paused = None;
        }
    }

    pub fn reset(&mut self) {
        self.call = None;
        self.paused = None;
        self.saw_paused = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::{SignedDuration, Timestamp};

    fn ts(offset_secs: i64) -> Timestamp {
        let base: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
        base + SignedDuration::from_secs(offset_secs)
    }

    #[test]
    fn calls_prefers_native_over_browser_and_oldest_first() {
        let uses = vec![
            SensorUse::new(Sensor::Microphone, "Edge", "msedge", ts(0)),
            SensorUse::new(Sensor::Camera, "Teams", "ms-teams", ts(-10)),
            SensorUse::new(Sensor::Microphone, "OBS", "obs64", ts(-20)),
            SensorUse::new(Sensor::Microphone, "Discord", "Discord", ts(5)),
            SensorUse::new(Sensor::Microphone, "Zoom", "Zoom", ts(10)),
        ];
        let cur = Calls::current(&uses).unwrap();
        assert_eq!(cur.key, "Discord");
        assert_eq!(Calls::title(cur), "Discord call");

        let browser_only = vec![SensorUse::new(Sensor::Microphone, "Edge", "msedge", ts(0))];
        let b = Calls::current(&browser_only).unwrap();
        assert_eq!(Calls::title(b), "Call in Edge");

        assert!(Calls::is_call_app("5319275A.WhatsAppDesktop_123!App"));
        assert!(!Calls::is_call_app("obs64"));
        assert!(!Calls::is_call_app("Resolve"));
        assert!(!Calls::is_call_app("Microsoft.WindowsSoundRecorder"));
        assert!(Calls::current(&[
            SensorUse::new(Sensor::Microphone, "OBS", "obs64", ts(0)),
            SensorUse::new(Sensor::Camera, "Teams", "ms-teams", ts(0)),
        ])
        .is_none());
    }

    #[test]
    fn call_pause_lifecycle_and_user_overrides() {
        let mut cp = CallPause::new();
        assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
        assert!(cp.holding());
        // Late playing=true before paused report still holds
        assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (false, false));
        assert!(cp.holding());
        // Player pauses
        assert_eq!(cp.update(Some("Discord"), false, "Spotify"), (false, false));
        assert!(cp.holding());
        // Call ends -> resume
        assert_eq!(cp.update(None, false, "Spotify"), (false, true));
        assert!(!cp.holding());

        // User resumes manually mid-call -> Holm stops holding
        assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
        assert_eq!(cp.update(Some("Discord"), false, "Spotify"), (false, false));
        assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (false, false));
        assert!(!cp.holding());
        assert_eq!(cp.update(None, false, "Spotify"), (false, false));

        // Player switch releases hold
        assert_eq!(cp.update(Some("Discord"), true, "Spotify"), (true, false));
        assert_eq!(cp.update(Some("Discord"), true, "Chrome"), (false, false));
        assert!(!cp.holding());
        assert_eq!(cp.update(None, false, "Chrome"), (false, false));

        // Reset clears state
        assert_eq!(cp.update(Some("Zoom"), true, "Spotify"), (true, false));
        cp.reset();
        assert!(!cp.holding());
    }
}

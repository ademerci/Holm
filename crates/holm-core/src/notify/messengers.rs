use jiff::Timestamp;

/// A chat or mail app whose notifications pop out of the notch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Messenger {
    pub key: &'static str,
    pub name: &'static str,
    pub app_ids: &'static [&'static str],
    pub processes: &'static [&'static str],
    pub web_hosts: &'static [&'static str],
    pub color: u32,
    pub glyph: &'static str,
    pub open_uri: Option<&'static str>,
}

/// One notification from a messenger, or (`count_only`) only the count from its badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub text: String,
    pub time: Timestamp,
    pub count_only: bool,
    pub count: i32,
    pub site: Option<String>,
}

pub struct Messengers;

impl Messengers {
    pub const CHAT_GLYPH: &'static str = "\u{E8BD}";
    pub const MAIL_GLYPH: &'static str = "\u{E715}";

    /// Exact 6 supported messengers (Microsoft Teams intentionally excluded).
    const ALL: &'static [Messenger] = &[
        Messenger {
            key: "whatsapp",
            name: "WhatsApp",
            app_ids: &["whatsapp"],
            processes: &["whatsapp", "whatsapp.root"],
            web_hosts: &["web.whatsapp.com"],
            color: 0xFF25_D366,
            glyph: Self::CHAT_GLYPH,
            open_uri: Some("whatsapp:"),
        },
        Messenger {
            key: "discord",
            name: "Discord",
            app_ids: &["discord"],
            processes: &["discord", "discordptb", "discordcanary"],
            web_hosts: &["discord.com"],
            color: 0xFF58_65F2,
            glyph: Self::CHAT_GLYPH,
            open_uri: Some("discord:"),
        },
        Messenger {
            key: "outlook",
            name: "Outlook",
            app_ids: &["outlook", "windowslive.mail"],
            processes: &["olk", "outlook", "hxoutlook"],
            web_hosts: &[
                "outlook.office.com",
                "outlook.office365.com",
                "outlook.live.com",
                "outlook.cloud.microsoft",
            ],
            color: 0xFF0F_6CBD,
            glyph: Self::MAIL_GLYPH,
            open_uri: None,
        },
        Messenger {
            key: "telegram",
            name: "Telegram",
            app_ids: &["telegram"],
            processes: &["telegram"],
            web_hosts: &["web.telegram.org"],
            color: 0xFF2A_ABEE,
            glyph: Self::CHAT_GLYPH,
            open_uri: Some("tg:"),
        },
        Messenger {
            key: "signal",
            name: "Signal",
            app_ids: &["whispersystems", "signal-desktop"],
            processes: &["signal"],
            web_hosts: &[],
            color: 0xFF3A_76F0,
            glyph: Self::CHAT_GLYPH,
            open_uri: None,
        },
        Messenger {
            key: "slack",
            name: "Slack",
            app_ids: &["slack"],
            processes: &["slack"],
            web_hosts: &["app.slack.com"],
            color: 0xFFE0_1E5A,
            glyph: Self::CHAT_GLYPH,
            open_uri: Some("slack:"),
        },
    ];

    pub fn all() -> &'static [Messenger] {
        Self::ALL
    }

    pub fn get(key: &str) -> Option<&'static Messenger> {
        Self::ALL.iter().find(|m| m.key == key)
    }

    /// Whether a notification's app (its app id or display name) is Microsoft Teams: the new
    /// Teams (`MSTeams_…`), classic (`com.squirrel.Teams.Teams`, `MicrosoftTeams`), or the name alone.
    pub fn is_teams(app: Option<&str>) -> bool {
        let Some(app) = app else {
            return false;
        };
        if app.trim().is_empty() {
            return false;
        }
        let trimmed = app.trim();
        contains_ascii_ignore_case(app, "MSTeams")
            || contains_ascii_ignore_case(app, "MicrosoftTeams")
            || contains_ascii_ignore_case(app, "squirrel.Teams")
            || trimmed.eq_ignore_ascii_case("Teams")
            || trimmed.eq_ignore_ascii_case("Microsoft Teams")
    }

    /// Whether a notification's app is Spotify (which posts a toast on track changes).
    pub fn is_spotify(app: Option<&str>) -> bool {
        let Some(app) = app else {
            return false;
        };
        if app.trim().is_empty() {
            return false;
        }
        contains_ascii_ignore_case(app, "Spotify")
    }

    /// Resolves by Windows/desktop app id substring, falling back to `display_name` when `app_id` is empty.
    pub fn for_app(app_id: Option<&str>, display_name: Option<&str>) -> Option<&'static Messenger> {
        if let Some(id) = app_id
            && !id.is_empty()
        {
            if !Self::is_safe_match_app_id(id) {
                return None;
            }
            return Self::ALL.iter().find(|m| {
                m.app_ids
                    .iter()
                    .any(|part| contains_ascii_ignore_case(id, part))
            });
        }
        let disp = display_name?;
        if disp.is_empty() {
            return None;
        }
        Self::ALL
            .iter()
            .find(|m| contains_ascii_ignore_case(disp, m.name))
    }

    fn is_safe_match_app_id(app_id: &str) -> bool {
        app_id.encode_utf16().count() <= 256
            && !app_id.starts_with('-')
            && !app_id.contains("..")
            && !app_id.chars().any(|c| {
                c.is_control() || matches!(c, '/' | '\\' | '=' | '"' | '\'' | ';' | '|' | '&' | '$' | '`')
            })
    }

    /// Resolves by process name (without `.exe`), exact ASCII case-insensitive match.
    pub fn for_process(process: Option<&str>) -> Option<&'static Messenger> {
        let proc_name = process?;
        if proc_name.is_empty() {
            return None;
        }
        Self::ALL.iter().find(|m| {
            m.processes
                .iter()
                .any(|p| p.eq_ignore_ascii_case(proc_name))
        })
    }

    /// Matches a browser notification's short trailing site line (`len <= 60`).
    pub fn for_site(line: &str) -> Option<(&'static Messenger, &'static str)> {
        if line.chars().count() > 60 {
            return None;
        }
        for app in Self::ALL {
            for &host in app.web_hosts {
                if contains_ascii_ignore_case(line, host) {
                    return Some((app, host));
                }
            }
        }
        None
    }

    pub fn parse<'a, I>(
        app_id: Option<&str>,
        display_name: Option<&str>,
        lines: I,
        id: u32,
        time: Timestamp,
    ) -> Option<ChatMessage>
    where
        I: IntoIterator<Item = Option<&'a str>>,
    {
        let mut text: Vec<String> = lines
            .into_iter()
            .map(|l| collapse_whitespace(l.unwrap_or("")))
            .filter(|l| !l.is_empty())
            .collect();

        let mut app = Self::for_app(app_id, display_name);
        let mut site: Option<String> = None;
        if app.is_none()
            && text.len() > 1
            && let Some((web_app, host)) = Self::for_site(text.last()?)
        {
            app = Some(web_app);
            site = Some(host.to_string());
            text.pop();
        }
        let app = app?;
        let title = text
            .first()
            .cloned()
            .unwrap_or_else(|| app.name.to_string());
        let body = text.get(1).cloned().unwrap_or_default();
        Some(ChatMessage {
            id,
            app: app.key.to_string(),
            title,
            text: body,
            time,
            count_only: false,
            count: 1,
            site,
        })
    }
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_6_messengers_and_excludes_teams() {
        assert_eq!(Messengers::all().len(), 6);
        assert_eq!(Messengers::get("whatsapp").unwrap().glyph, "\u{E8BD}");
        assert_eq!(Messengers::get("outlook").unwrap().glyph, "\u{E715}");

        for (app_id, key) in [
            ("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", "whatsapp"),
            ("com.squirrel.Discord.Discord", "discord"),
            ("Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows", "outlook"),
            ("Microsoft.Office.OUTLOOK.EXE.15", "outlook"),
            ("microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail", "outlook"),
            ("TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm!Telegram.TelegramDesktop.Store", "telegram"),
            ("org.whispersystems.signal-desktop", "signal"),
            ("com.squirrel.slack.slack", "slack"),
        ] {
            assert_eq!(Messengers::for_app(Some(app_id), None).map(|m| m.key), Some(key));
        }

        for ignored in [
            "Claude_pzs8sxrjxfjjc!Claude",
            "Chrome",
            "MSEdge",
            "MSTeams_8wekyb3d8bbwe!MSTeams",
            "MicrosoftTeams_8wekyb3d8bbwe!MicrosoftTeams",
            "com.squirrel.Teams.Teams",
        ] {
            assert!(Messengers::for_app(Some(ignored), None).is_none());
        }

        // Injection payloads never match, even when they name a messenger
        for bad in [
            "--gtk-module=discord",
            "-whatsapp",
            "discord=evil",
            "discord /select,calc",
            "..\\discord",
            "discord\nexec",
            "discord;calc",
            "discord|calc",
            "discord&calc",
            "$discord",
            "`discord`",
            "'discord'",
            "\"discord\"",
        ] {
            assert!(Messengers::for_app(Some(bad), Some("Discord")).is_none(), "{bad:?}");
        }
        assert!(Messengers::for_app(Some(&format!("discord{}", "a".repeat(250))), None).is_none());

        assert_eq!(
            Messengers::for_app(Some(""), Some("WhatsApp")).map(|m| m.key),
            Some("whatsapp")
        );
        assert!(Messengers::for_app(Some(""), Some("Microsoft Teams")).is_none());
        assert!(Messengers::for_app(Some(""), Some("Paint")).is_none());
    }

    #[test]
    fn process_and_message_parsing_and_browser_sites() {
        assert_eq!(Messengers::for_process(Some("ms-teams")), None);
        assert_eq!(Messengers::for_process(Some("olk")).map(|m| m.key), Some("outlook"));
        assert_eq!(Messengers::for_process(Some("OUTLOOK")).map(|m| m.key), Some("outlook"));
        assert_eq!(Messengers::for_process(Some("WhatsApp")).map(|m| m.key), Some("whatsapp"));
        assert_eq!(Messengers::for_process(Some("Discord")).map(|m| m.key), Some("discord"));
        assert_eq!(Messengers::for_process(Some("chrome")), None);
        assert_eq!(Messengers::for_process(Some("")), None);

        let now = Timestamp::now();
        let msg = Messengers::parse(
            Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"),
            None,
            [Some("Lena Hoffmann"), Some("  Can we\n  talk   before 3?  "), Some("")],
            42,
            now,
        )
        .unwrap();
        assert_eq!(msg.app, "whatsapp");
        assert_eq!(msg.title, "Lena Hoffmann");
        assert_eq!(msg.text, "Can we talk before 3?");
        assert_eq!(msg.id, 42);
        assert_eq!(msg.site, None);

        let empty_lines: [Option<&str>; 0] = [];
        let fallback = Messengers::parse(
            Some("com.squirrel.Discord.Discord"),
            None,
            empty_lines,
            1,
            now,
        )
        .unwrap();
        assert_eq!(fallback.title, "Discord");
        assert_eq!(fallback.text, "");

        for (site, key) in [
            ("web.whatsapp.com", "whatsapp"),
            ("discord.com", "discord"),
            ("outlook.office.com", "outlook"),
        ] {
            let web = Messengers::parse(
                Some("Chrome"),
                None,
                [Some("Jonas"), Some("Bist du da?"), Some(site)],
                7,
                now,
            )
            .unwrap();
            assert_eq!(web.app, key);
            assert_eq!(web.title, "Jonas");
            assert_eq!(web.text, "Bist du da?");
            assert_eq!(web.site.as_deref(), Some(site));
        }

        // >60 chars browser line mentioning discord.com rejected
        assert!(
            Messengers::parse(
                Some("MSEdge"),
                None,
                [
                    Some("News"),
                    Some("Read the whole story about the outage on discord.com and what the company said about it"),
                ],
                1,
                now,
            )
            .is_none()
        );
        assert!(
            Messengers::parse(
                Some("Chrome"),
                None,
                [Some("Jonas"), Some("Hi"), Some("teams.microsoft.com")],
                1,
                now,
            )
            .is_none()
        );
    }

    #[test]
    fn knows_teams_and_spotify_so_they_can_be_muted() {
        for (app, expected) in [
            (Some("MSTeams_8wekyb3d8bbwe!MSTeams"), true),
            (Some("com.squirrel.Teams.Teams"), true),
            (Some("MicrosoftTeams_8wekyb3d8bbwe!MicrosoftTeams"), true),
            (Some("Microsoft Teams"), true),
            (Some("Teams"), true),
            (Some("com.squirrel.slack.slack"), false),
            (Some("Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows"), false),
            (Some(""), false),
            (None, false),
        ] {
            assert_eq!(Messengers::is_teams(app), expected, "teams app={app:?}");
        }

        for (app, expected) in [
            (Some("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), true),
            (Some("Spotify"), true),
            (Some("spotify-client"), true),
            (Some("Discord"), false),
            (Some(""), false),
            (None, false),
        ] {
            assert_eq!(Messengers::is_spotify(app), expected, "spotify app={app:?}");
        }
    }
}

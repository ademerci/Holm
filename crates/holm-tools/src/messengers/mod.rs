//! The six messengers and how a notification or a program is matched to one (`notifications.md` N2, NTF-001).

/// The key of `MutedApps` and `ReadToasts`; the order is the table order of NTF-001.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MessengerKey {
    WhatsApp,
    Discord,
    Outlook,
    Telegram,
    Signal,
    Slack,
}

struct Row {
    key: &'static str,
    name: &'static str,
    ids: &'static [&'static str],
    programs: &'static [&'static str],
    sites: &'static [&'static str],
    colour: u32,
    scheme: Option<&'static str>,
}

const TABLE: [Row; 6] = [
    Row {
        key: "whatsapp",
        name: "WhatsApp",
        ids: &["whatsapp"],
        programs: &["whatsapp", "whatsapp.root"],
        sites: &["web.whatsapp.com"],
        colour: 0x25D366,
        scheme: Some("whatsapp:"),
    },
    Row {
        key: "discord",
        name: "Discord",
        ids: &["discord"],
        programs: &["discord", "discordptb", "discordcanary"],
        sites: &["discord.com"],
        colour: 0x5865F2,
        scheme: Some("discord:"),
    },
    Row {
        key: "outlook",
        name: "Outlook",
        ids: &["outlook", "windowslive.mail"],
        programs: &["olk", "outlook", "hxoutlook"],
        sites: &[
            "outlook.office.com",
            "outlook.office365.com",
            "outlook.live.com",
            "outlook.cloud.microsoft",
        ],
        colour: 0x0F6CBD,
        scheme: None,
    },
    Row {
        key: "telegram",
        name: "Telegram",
        ids: &["telegram"],
        programs: &["telegram"],
        sites: &["web.telegram.org"],
        colour: 0x2AABEE,
        scheme: Some("tg:"),
    },
    Row {
        key: "signal",
        name: "Signal",
        ids: &["whispersystems", "signal-desktop"],
        programs: &["signal"],
        sites: &[],
        colour: 0x3A76F0,
        scheme: None,
    },
    Row {
        key: "slack",
        name: "Slack",
        ids: &["slack"],
        programs: &["slack"],
        sites: &["app.slack.com"],
        colour: 0xE01E5A,
        scheme: Some("slack:"),
    },
];

impl MessengerKey {
    pub const ALL: [MessengerKey; 6] = [
        MessengerKey::WhatsApp,
        MessengerKey::Discord,
        MessengerKey::Outlook,
        MessengerKey::Telegram,
        MessengerKey::Signal,
        MessengerKey::Slack,
    ];
    fn row(self) -> &'static Row {
        &TABLE[self as usize]
    }
    /// The settings key (`whatsapp`, ...).
    pub fn key(self) -> &'static str {
        self.row().key
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }
    pub fn name(self) -> &'static str {
        self.row().name
    }
    /// Brand colour as `0xRRGGBB`.
    pub fn colour(self) -> u32 {
        self.row().colour
    }
    pub fn scheme(self) -> Option<&'static str> {
        self.row().scheme
    }
}

/// What `match_app` found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub key: MessengerKey,
    /// The web address of a browser notification; its line is gone from `lines`.
    pub site: Option<&'static str>,
    pub lines: Vec<String>,
}

/// An id that matches nothing (N2 step 1).
pub fn is_unsafe(id: &str) -> bool {
    id.chars().count() > 256
        || id.starts_with('-')
        || id.contains("..")
        || id
            .chars()
            .any(|c| c.is_control() || "/\\=\"';|&$`".contains(c))
}

fn teams_text(s: &str) -> bool {
    let l = s.to_lowercase();
    ["msteams", "microsoftteams", "squirrel.teams"]
        .iter()
        .any(|p| l.contains(p))
        || l == "teams"
        || l == "microsoft teams"
}

/// Teams, by its id or (only without an id) by its name (N2 step 4).
pub fn is_teams(app_id: &str, app_name: &str) -> bool {
    if app_id.is_empty() {
        teams_text(app_name)
    } else {
        teams_text(app_id)
    }
}

/// N2: the messenger of a notification. `lines` are already plain and cleaned.
pub fn match_app(
    app_id: &str,
    app_name: &str,
    lines: &[String],
    site_anywhere: bool,
) -> Option<Match> {
    if !app_id.is_empty() && is_unsafe(app_id) {
        return None;
    }
    if is_teams(app_id, app_name) {
        return None;
    }
    let found = if app_id.is_empty() {
        let n = app_name.to_lowercase();
        MessengerKey::ALL
            .into_iter()
            .find(|k| !n.is_empty() && n.contains(&k.name().to_lowercase()))
    } else {
        let id = app_id.to_lowercase();
        MessengerKey::ALL
            .into_iter()
            .find(|k| k.row().ids.iter().any(|p| id.contains(p)))
    };
    if let Some(key) = found {
        return Some(Match {
            key,
            site: None,
            lines: lines.to_vec(),
        });
    }
    if lines.len() < 2 {
        return None;
    }
    let site_in = |line: &str| -> Option<(MessengerKey, &'static str)> {
        if line.chars().count() > 60 {
            return None;
        }
        let l = line.to_lowercase();
        MessengerKey::ALL.into_iter().find_map(|k| {
            k.row()
                .sites
                .iter()
                .find(|s| l.contains(*s))
                .map(|s| (k, *s))
        })
    };
    let at = if site_anywhere {
        (1..lines.len()).find(|&i| site_in(&lines[i]).is_some())?
    } else {
        lines.len() - 1
    };
    let (key, site) = site_in(&lines[at])?;
    let mut rest = lines.to_vec();
    rest.remove(at);
    Some(Match {
        key,
        site: Some(site),
        lines: rest,
    })
}

/// N2: the messenger whose program is in front.
pub fn match_front(program: &str) -> Option<MessengerKey> {
    let p = program.to_lowercase();
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    if p.is_empty() {
        return None;
    }
    let by_name = MessengerKey::ALL.into_iter().find(|k| {
        k.row()
            .programs
            .iter()
            .any(|n| *n == p || (p.chars().count() == 15 && n.starts_with(p)))
    });
    by_name.or_else(|| {
        MessengerKey::ALL
            .into_iter()
            .find(|k| k.row().ids.iter().any(|i| p.contains(i)))
    })
}

/// Linux markup: drops every `<…>` of 1 to 200 characters, then decodes HTML character references.
pub fn plain(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<'
            && let Some(len) = chars[i + 1..].iter().take(201).position(|&c| c == '>')
            && (1..=200).contains(&len)
        {
            i += len + 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    decode_refs(&out)
}

fn decode_refs(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &tail[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => {
                    let n = name.strip_prefix('#')?;
                    let v = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(v)
                }
            }?;
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// N3 step 3: runs of blanks and line breaks become one blank; empty lines go.
pub fn clean_lines(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn match_app_table() {
        let k = |id: &str, name: &str| match_app(id, name, &v(&["a", "b"]), false).map(|m| m.key);
        assert_eq!(
            k("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", ""),
            Some(MessengerKey::WhatsApp)
        );
        assert_eq!(k("com.squirrel.slack.slack", ""), Some(MessengerKey::Slack));
        assert_eq!(
            k("microsoft.windowslive.mail", ""),
            Some(MessengerKey::Outlook)
        );
        assert_eq!(
            k("org.whispersystems.signal", ""),
            Some(MessengerKey::Signal)
        );
        assert_eq!(k("", "Telegram Desktop"), Some(MessengerKey::Telegram));
        assert_eq!(k("Microsoft.Office.Excel", ""), None);
        // Teams never counts, also not on the web.
        assert_eq!(k("MSTeams_8wekyb3d8bbwe!MSTeams", ""), None);
        assert_eq!(k("", "Microsoft Teams"), None);
        let teams_web = match_app(
            "MSEdge",
            "",
            &v(&["Ann", "hi", "teams.microsoft.com"]),
            false,
        );
        assert_eq!(teams_web, None);
        // Unsafe ids match nothing.
        for bad in [
            "-whatsapp",
            "whatsapp/..",
            "whats;app",
            "whatsapp$",
            "a`slack",
            "slack\u{1}",
        ] {
            assert_eq!(k(bad, ""), None, "{bad}");
        }
        assert_eq!(k(&format!("whatsapp{}", "x".repeat(250)), ""), None);
    }

    #[test]
    fn browser_last_line_names_the_web_app() {
        let m = match_app(
            "MSEdge",
            "Edge",
            &v(&["Ann", "hello", "web.whatsapp.com"]),
            false,
        )
        .unwrap();
        assert_eq!(m.key, MessengerKey::WhatsApp);
        assert_eq!(m.site, Some("web.whatsapp.com"));
        assert_eq!(m.lines, v(&["Ann", "hello"]));
        // Only the last line counts, only short ones, and only with a line before it.
        assert_eq!(
            match_app("MSEdge", "", &v(&["discord.com", "hi"]), false),
            None
        );
        let long = format!("discord.com {}", "x".repeat(60));
        assert_eq!(match_app("MSEdge", "", &v(&["a", &long]), false), None);
        assert_eq!(match_app("MSEdge", "", &v(&["discord.com"]), false), None);
        assert_eq!(
            match_app("MSEdge", "", &v(&["a", "example.com"]), false),
            None
        );
        // Linux: anywhere after the title.
        let m = match_app("firefox", "", &v(&["Bob", "app.slack.com", "text"]), true).unwrap();
        assert_eq!(m.key, MessengerKey::Slack);
        assert_eq!(m.lines, v(&["Bob", "text"]));
    }

    #[test]
    fn front_program() {
        assert_eq!(match_front("olk.exe"), Some(MessengerKey::Outlook));
        assert_eq!(match_front("folk"), None);
        assert_eq!(match_front("Discord.exe"), Some(MessengerKey::Discord));
        assert_eq!(
            match_front("WhatsApp.Root.exe"),
            Some(MessengerKey::WhatsApp)
        );
        assert_eq!(match_front("discordcanar"), Some(MessengerKey::Discord));
        assert_eq!(match_front("explorer.exe"), None);
        // Linux cuts names to 15 characters.
        assert_eq!(match_front("signal-desktop"), Some(MessengerKey::Signal));
    }

    #[test]
    fn linux_markup() {
        assert_eq!(
            plain("<b>Ann</b> &amp; Bob &#65;&#x42; &lt;3"),
            "Ann & Bob AB <3"
        );
        assert_eq!(plain("a < b and c > d"), "a  d");
        assert_eq!(plain("x <> y &bogus; z"), "x <> y &bogus; z");
        assert_eq!(clean_lines(&v(&["  a \n  b ", "", "  "])), v(&["a b"]));
    }

    #[test]
    fn keys_round_trip() {
        for k in MessengerKey::ALL {
            assert_eq!(MessengerKey::from_key(k.key()), Some(k));
        }
        assert_eq!(MessengerKey::Outlook.scheme(), None);
        assert_eq!(MessengerKey::Telegram.scheme(), Some("tg:"));
    }
}

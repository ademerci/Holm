//! Calls in other apps (`streams-and-calls.md` X.1, X.2): which recorder of `MicUse` is a call.

/// One app recording now, from the fact `MicUse`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorder {
    /// The shown name.
    pub name: String,
    /// The program or package name.
    pub key: String,
    /// Start time of the current recording (wall clock, seconds).
    pub since: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AppKind {
    CallApp,
    Browser,
}

const CALL_APPS: &[&str] = &[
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
const PACKAGE_PARTS: &[&str] = &[
    "WhatsAppDesktop",
    "MSTeams",
    "MicrosoftTeams",
    "SkypeApp",
    "TelegramDesktop",
    "Zoom",
];
const BROWSERS: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "librewolf",
    "vivaldi",
];

/// Linux binaries brought to the names of X.1 first.
pub fn linux_name(binary: &str) -> &str {
    match binary {
        "google-chrome" | "google-chrome-stable" => "chrome",
        "brave-browser" => "brave",
        "microsoft-edge" => "msedge",
        "firefox-bin" | "firefox-esr" => "firefox",
        "zoom" | "ZoomWebviewHost" => "Zoom",
        "teams" | "teams-for-linux" => "Teams",
        "discord" => "Discord",
        "telegram-desktop" => "Telegram",
        "signal-desktop" => "Signal",
        "skypeforlinux" => "Skype",
        "whatsapp-for-linux" => "WhatsApp",
        other => other,
    }
}

/// Call app, browser or none. Program names match in any case; Store package names (they hold `_`) by a part.
pub fn classify(key: &str) -> Option<AppKind> {
    let key = linux_name(key);
    let is = |list: &[&str]| list.iter().any(|n| n.eq_ignore_ascii_case(key));
    if is(CALL_APPS) {
        return Some(AppKind::CallApp);
    }
    if is(BROWSERS) {
        return Some(AppKind::Browser);
    }
    // shortcut: a Store package is told from a program by its `_` (family name); upgrade if `MicUse` marks packages.
    let lower = key.to_ascii_lowercase();
    (key.contains('_')
        && PACKAGE_PARTS
            .iter()
            .any(|p| lower.contains(&p.to_ascii_lowercase())))
    .then_some(AppKind::CallApp)
}

/// X.2: call apps before browsers, then the longest running. Holm itself never counts.
pub fn pick(recorders: &[Recorder]) -> Option<(&Recorder, AppKind)> {
    recorders
        .iter()
        .filter(|r| !r.key.eq_ignore_ascii_case("holm"))
        .filter_map(|r| classify(&r.key).map(|k| (r, k)))
        .min_by_key(|(r, k)| (*k, r.since))
}

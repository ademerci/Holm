//! The switch rows of the Holm window (`features/hub.md`, *Switches*; `hub.md` *State*, row id paragraph).

use crate::PageKey;

/// A row id: one switch row; its value is always a `bool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SettingName {
    Animations,
    Bounce,
    Jelly,
    ShowVerity,
    VerityInClosedNotch,
    ReactiveEqualizer,
    Lyrics,
    Draggable,
    MiniIdle,
    AiRings,
    Autostart,
    HotKey,
    HideNotch,
    HideOverBrowsers,
    /// One bit of `WinterFeatures`.
    Winter(u16),
    WinterSidebarHat,
    MutePopOuts,
    Downloads,
    Screenshots,
    ScreenshotText,
    CapsLock,
    AllNotifications,
    TeamsPopups,
    SpotifyPopups,
    ClosedNotchMessages,
    NotchOnlyPopups,
    DiskWarning,
    UsbDrives,
    Connectivity,
    Calls,
    PauseForCalls,
    Privacy,
    Dictation,
    Vpn,
    ClipboardHistory,
    ClearPasswords,
    Totp,
    Beam,
    BeamInToolBar,
    SendFolders,
    SendLater,
    BeamText,
    ShareActivity,
    ChatPopups,
    GifAutoLoad,
    Waves,
    AchievementPopups,
    WeatherAutoLocation,
    SkyColors,
    MediaControls,
    Focumon,
    AiUsage,
    CalculatorKeypad,
    CalculatorScientific,
    CheckForUpdatesAutomatically,
}

/// Where a row is stored (the core alone knows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// A `bool` member of `settings.json`.
    Member(&'static str),
    /// One bit of `WinterFeatures`.
    WinterBit(u16),
    /// `beam` not in `HomeHiddenTools`.
    BeamTool,
    /// `GifAutoLoad` in `holm3.json`.
    Holm3,
    /// The system's sign-in entry.
    SignIn,
}

impl SettingName {
    pub fn store(self) -> Store {
        use SettingName::*;
        match self {
            Winter(b) => Store::WinterBit(b),
            BeamInToolBar => Store::BeamTool,
            GifAutoLoad => Store::Holm3,
            Autostart => Store::SignIn,
            Beam => Store::Member("AirDrop"),
            other => Store::Member(row(other).map_or("", |r| r.member)),
        }
    }

    /// The name in `SettingsChanged` (`settings.json` name, plus `GifAutoLoad`); none for the sign-in row.
    pub fn member(self) -> Option<&'static str> {
        match self.store() {
            Store::Member(m) => Some(m),
            Store::WinterBit(_) => Some("WinterFeatures"),
            Store::BeamTool => Some("HomeHiddenTools"),
            Store::Holm3 => Some("GifAutoLoad"),
            Store::SignIn => None,
        }
    }
}

/// One row of the switch table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: SettingName,
    pub page: PageKey,
    pub member: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub default: bool,
    pub icon: u32,
}

#[cfg(windows)]
const SIGN_IN: &str = "Start with Windows";
#[cfg(not(windows))]
const SIGN_IN: &str = "Start at sign-in";
#[cfg(windows)]
const OCR: &str = "Uses Windows OCR.";
#[cfg(not(windows))]
const OCR: &str = "Requires Tesseract.";

macro_rules! rows {
    ($($page:ident { $($n:expr, $m:literal, $t:expr, $h:expr, $d:literal, $i:literal;)* })*) => {
        /// Every row in the order of the switch table (S5.5 step 1).
        pub const ROWS: &[Row] = &[$($(Row {
            name: $n, page: PageKey::$page, member: $m, title: $t, help: $h, default: $d, icon: $i,
        },)*)*];
    };
}

use SettingName as S;
rows! {
    General {
        S::Animations, "Animations", "Animations", "", true, 0xE945;
        S::Bounce, "Bounce", "Bouncy motion", "Adjust the bounce under Customize › Bounce.", true, 0xE945;
        S::Jelly, "Jelly", "shi lwk jelly", "Adds a jelly wobble.", false, 0xE76E;
        S::ShowVerity, "ShowVerity", "Verity", "Click to pet, drag to throw, right-click to feed.", false, 0xE76E;
        S::VerityInClosedNotch, "VerityInClosedNotch", "Verity in the closed notch", "", false, 0xE76E;
        S::ReactiveEqualizer, "ReactiveEqualizer", "Equalizer follows the music", "Reads volume without recording audio.", true, 0xE8D6;
        S::Lyrics, "Lyrics", "Synced lyrics", "Shows time-synced lyrics in the open player when available. Sends the current track title and artist to lrclib.net.", false, 0xEC4F;
        S::Draggable, "Draggable", "Drag notch position", "Drag the top edge left or right.", false, 0xE7C2;
        S::MiniIdle, "MiniIdle", "Minimize when idle", "", false, 0xE921;
        S::AiRings, "AiRings", "AI usage rings", "Requires AI usage on the Start page. Only hides the rings; reading goes on while AI usage is on.", true, 0;
        S::Autostart, "", SIGN_IN, "", false, 0xE7E8;
        S::HotKey, "HotKey", "Keyboard shortcut opens and closes the notch", "Press {0} anywhere to open or close the notch. Reserves {0} across all apps.", true, 0xE765;
        S::HideNotch, "HideNotch", "Hide the notch", "Hides the notch and its pop-outs until you press {0}.", false, 0xE8F8;
        S::HideOverBrowsers, "HideOverBrowsers", "Minimize over browser tabs", "Keeps tabs clickable in maximized browsers.", false, 0xE774;
    }
    Winter {
        S::Winter(1), "WinterFeatures", "Falling snow", "Snow drifts inside Settings and the expanded notch, including during playback.", true, 0xE708;
        S::Winter(2), "WinterFeatures", "Snow along the bottom", "A thin layer of snow along the bottom of Settings and the open notch.", true, 0xE708;
        S::Winter(4), "WinterFeatures", "Match local weather", "Adjust falling snow to the weather Holm already shows.", true, 0xE706;
        S::Winter(8), "WinterFeatures", "Warm string lights", "Steady amber lights along the top edges of Settings and the open notch.", true, 0xE734;
        S::WinterSidebarHat, "WinterSidebarHat", "Santa hat", "Put a red Santa hat on the Holm icon in the sidebar.", true, 0xE734;
        S::Winter(32), "WinterFeatures", "Verity's Santa hat", "Put a Santa hat on Verity when Verity is enabled.", true, 0xE734;
        S::Winter(64), "WinterFeatures", "Verity's paw prints", "Verity leaves little tracks when animations are enabled.", true, 0xE76E;
        S::Winter(128), "WinterFeatures", "Verity's snowball", "Pet Verity to toss a tiny snowball when animations are enabled.", true, 0xE76E;
        S::Winter(256), "WinterFeatures", "Winter village", "Light up a row of tiny houses below the clock.", true, 0xE734;
        S::Winter(512), "WinterFeatures", "New Year's countdown", "Count down to local midnight on December 31.", true, 0xE916;
        S::Winter(1024), "WinterFeatures", "Midnight sparkle", "Show a short sparkle at the start of January 1.", true, 0xE734;
        S::Winter(2048), "WinterFeatures", "Christmas Eve sleigh", "A sleigh crosses the first time you open the notch on December 24.", true, 0xE734;
        S::Winter(4096), "WinterFeatures", "Winter music colors", "Blend the album art's accent with an icy tint.", true, 0xE790;
        S::Winter(8192), "WinterFeatures", "Frosted progress bar", "Add a rim of frost to the expanded player's seek bar.", true, 0xE8D6;
        S::Winter(16384), "WinterFeatures", "Beam transfer ribbon", "Turn the Beam transfer progress bar into a festive ribbon.", true, 0xE724;
        S::Winter(32768), "WinterFeatures", "Timer candle", "Show a small candle on Holm timers and Focumon focus sessions.", true, 0xE916;
    }
    Popouts {
        S::MutePopOuts, "MutePopOuts", "Mute pop-outs", "Unread counts stay visible.", false, 0xE74F;
        S::Downloads, "Downloads", "Downloads", "", true, 0xE896;
        S::Screenshots, "Screenshots", "Screenshots", "", true, 0xE722;
        S::ScreenshotText, "ScreenshotText", "Copy text from screenshots", OCR, true, 0xE8D2;
        S::CapsLock, "CapsLock", "Caps Lock hint", "", true, 0xE765;
        S::AllNotifications, "AllNotifications", "All notifications in the notch", "Use Do Not Disturb to hide duplicate system banners.", false, 0xE7E7;
        S::TeamsPopups, "TeamsPopups", "Teams notifications", "Requires all notifications. Off mutes Microsoft Teams in the notch.", true, 0xE74F;
        S::SpotifyPopups, "SpotifyPopups", "Spotify notifications", "Requires all notifications. Off by default so track changes don't pop out.", false, 0xE8D6;
        S::ClosedNotchMessages, "ClosedNotchMessages", "Messages in closed notch", "Show unread messenger badges on the closed notch. Off shows them only when open.", true, 0xE8BD;
        S::NotchOnlyPopups, "NotchOnlyPopups", "Volume and media only in the notch", "Replaces the system volume and media pop-ups.", false, 0xE995;
        S::DiskWarning, "DiskWarning", "Low disk space warning", "", true, 0xEDA2;
        S::UsbDrives, "UsbDrives", "USB drives", "Open or eject a connected drive.", true, 0xE88E;
        S::Connectivity, "Connectivity", "Internet connection lost", "", true, 0xE701;
    }
    Privacy {
        S::Calls, "Calls", "Calls", "Shows call duration and a mute button.", true, 0xE717;
        S::PauseForCalls, "PauseForCalls", "Pause music during calls", "Resumes playback after the call.", true, 0xE769;
        S::Privacy, "Privacy", "Microphone and camera dot", "Lights up while either sensor is in use.", true, 0xE720;
        S::Dictation, "Dictation", "Dictation with Handy", "Shows when Handy listens. Works offline.", false, 0xE720;
        S::Vpn, "Vpn", "VPN indicator", "", true, 0xE72E;
        S::ClipboardHistory, "ClipboardHistory", "Record clipboard history", "Stores 20 recent items. Switching off clears them.", true, 0xE77F;
        S::ClearPasswords, "ClearPasswords", "Clear copied passwords after 30 s", "Private clipboard entries are skipped. Pictures stay in temp storage until cleared or Holm restarts.", true, 0xE8D7;
        S::Totp, "Totp", "Authenticator (2FA)", "2FA codes in the open notch and clipboard offer for copied 2FA keys. Stored encrypted on this computer.", true, 0xE8D7;
    }
    Beam {
        S::Beam, "AirDrop", "Beam (drop files on the notch)", "Enables friends and chat. Checks the clipboard for codes only, without saving or sending its contents.", true, 0xE724;
        S::BeamInToolBar, "HomeHiddenTools", "Beam in the tool bar", "", true, 0xE724;
        S::SendFolders, "SendFolders", "Send folders as ZIP", "", true, 0xE8B7;
        S::SendLater, "SendLater", "Send later when a friend is offline", "", true, 0xE823;
        S::BeamText, "BeamText", "Beamed text goes to the clipboard", "Off, received text is saved as a file in Downloads.", true, 0xE724;
    }
    Friends {
        S::ShareActivity, "ShareActivity", "Share my activity", "Shares music, games, calls and timers with friends.", true, 0xE716;
        S::ChatPopups, "ChatPopups", "Chat pop-outs", "", true, 0xE8BD;
        S::GifAutoLoad, "GifAutoLoad", "Load GIFs by themselves", "Loading a friend's GIF shows your internet address to GIPHY or Tenor. Off, it loads when you click it.", true, 0xE8BD;
        S::Waves, "Waves", "Waves from friends", "", true, 0xE716;
        S::AchievementPopups, "AchievementPopups", "Achievement pop-outs", "", true, 0xE734;
    }
    Weather {
        S::WeatherAutoLocation, "WeatherAutoLocation", "Set up weather using approximate location", "If no city is set, sends rounded coordinates to Open-Meteo once.", true, 0xE81D;
        S::SkyColors, "SkyColors", "Sky colours", "Matches the time and weather when music is idle.", true, 0xE790;
    }
    Start {
        S::MediaControls, "MediaControls", "Media controls", "", true, 0xE8D6;
        S::Focumon, "Focumon", "Show Focumon", "Requires the Focumon browser extension.", true, 0xE7FC;
        S::AiUsage, "AiUsage", "AI usage", "Reads Claude Code, Codex, Gemini CLI, Antigravity, GitHub Copilot, Pi and Cursor on this computer and asks Anthropic, GitHub, Cursor and the Antigravity app for your limits; may start agy", true, 0;
        S::CalculatorKeypad, "CalculatorKeypad", "Calculator keypad", "The calculator as a keypad, as on a phone: a big number over round keys, × before +, and = again repeats the last step. Off, you type the sum.", false, 0xE8EF;
        S::CalculatorScientific, "CalculatorScientific", "Scientific calculator", "More keys in the calculator: √, x², xʸ, 1/x, π, brackets, sin, cos, tan (in radians), ln, log and n!.", false, 0xE8EF;
    }
    Updates {
        S::CheckForUpdatesAutomatically, "CheckForUpdatesAutomatically", "Check for updates automatically", "Checks at startup and every two hours. You choose when to install.", true, 0xE896;
    }
}

pub fn row(name: SettingName) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.name == name)
}

/// The seven draft pages (S1).
pub const DRAFT_PAGES: [PageKey; 7] = [
    PageKey::General,
    PageKey::Winter,
    PageKey::Popouts,
    PageKey::Privacy,
    PageKey::Beam,
    PageKey::Friends,
    PageKey::Weather,
];

pub fn is_draft_page(p: PageKey) -> bool {
    DRAFT_PAGES.contains(&p)
}

/// The place of a row in the switch table (S5.5 step 1).
pub fn order(name: SettingName) -> usize {
    ROWS.iter()
        .position(|r| r.name == name)
        .unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page counts of S6: General 14, Winter 16, Pop-outs 13, Calls and privacy 8, Beam 5, Friends 5, Weather 2.
    #[test]
    fn page_counts() {
        let n = |p| ROWS.iter().filter(|r| r.page == p).count();
        let counts: Vec<_> = DRAFT_PAGES.iter().map(|p| n(*p)).collect();
        assert_eq!(counts, vec![14, 16, 13, 8, 5, 5, 2]);
        assert_eq!(n(PageKey::Start), 5);
        assert_eq!(SettingName::Beam.member(), Some("AirDrop"));
        assert_eq!(SettingName::Autostart.member(), None);
    }

    /// H24 part: no help text of a row shown on Linux names Windows (English; the other five with the catalogue).
    #[cfg(not(windows))]
    #[test]
    fn h24_no_windows_on_linux() {
        for r in ROWS {
            assert!(
                !r.help.contains("Windows") && !r.title.contains("Windows"),
                "{:?}",
                r.name
            );
        }
    }
}

//! All 6 `SettingsGroups` (`general`, `popouts`, `privacy`, `beam`, `friends`, `weather`)
//! + 3 `StartPageSwitches` + `ToggleSwitch` draft state (`NotchWindow.Settings.cs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::system::ai_usage::AiTool;
use holm_core::winter::WinterFeature;
use holm_platform::PlatformServices;
use holm_ui::display_list::{Brush, Color32, Rect};
use holm_ui::text::TextStyle;
use holm_ui::{
    AiMarks, BorderStyle, CursorKind, CustomControl, HubTheme, NodeId, NodeKind, Scene,
    TextNodeData, ToggleSwitch,
};
use taffy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingKey {
    // General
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
    // Winter
    WinterSidebarHat,
    WinterFeature(WinterFeature),
    // Pop-outs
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
    // Calls and privacy
    Calls,
    PauseForCalls,
    Privacy,
    Dictation,
    Vpn,
    ClipboardHistory,
    ClearPasswords,
    Totp,
    // Beam
    Beam,
    BeamInToolbar,
    SendFolders,
    SendLater,
    // Friends
    ShareActivity,
    ChatPopups,
    Waves,
    AchievementPopups,
    // Weather
    WeatherAutoLocation,
    SkyColors,
    // Start page switches (immediate save)
    MediaControls,
    Focumon,
    AiUsage,
    CalculatorKeypad,
    CalculatorScientific,
}

impl SettingKey {
    pub fn get(self, settings: &AppSettings, autostart_enabled: bool) -> bool {
        match self {
            Self::Animations => settings.animations,
            Self::Bounce => settings.bounce,
            Self::Jelly => settings.jelly,
            Self::ShowVerity => settings.show_verity,
            Self::VerityInClosedNotch => settings.verity_in_closed_notch,
            Self::ReactiveEqualizer => settings.reactive_equalizer,
            Self::Lyrics => settings.lyrics,
            Self::Draggable => settings.draggable,
            Self::MiniIdle => settings.mini_idle,
            Self::AiRings => settings.ai_rings,
            Self::Autostart => autostart_enabled,
            Self::HotKey => settings.hot_key,
            Self::HideNotch => settings.hide_notch,
            Self::HideOverBrowsers => settings.hide_over_browsers,
            Self::WinterSidebarHat => settings.winter_sidebar_hat,
            Self::WinterFeature(bit) => {
                WinterFeature::from_bits_truncate(settings.winter_features).contains(bit)
            }
            Self::MutePopOuts => settings.mute_pop_outs,
            Self::Downloads => settings.downloads,
            Self::Screenshots => settings.screenshots,
            Self::ScreenshotText => settings.screenshot_text,
            Self::CapsLock => settings.caps_lock,
            Self::AllNotifications => settings.all_notifications,
            Self::TeamsPopups => settings.teams_popups,
            Self::SpotifyPopups => settings.spotify_popups,
            Self::ClosedNotchMessages => settings.closed_notch_messages,
            Self::NotchOnlyPopups => settings.notch_only_popups,
            Self::DiskWarning => settings.disk_warning,
            Self::UsbDrives => settings.usb_drives,
            Self::Connectivity => settings.connectivity,
            Self::Calls => settings.calls,
            Self::PauseForCalls => settings.pause_for_calls,
            Self::Privacy => settings.privacy,
            Self::Dictation => settings.dictation,
            Self::Vpn => settings.vpn,
            Self::ClipboardHistory => settings.clipboard_history,
            Self::ClearPasswords => settings.clear_passwords,
            Self::Totp => settings.totp,
            Self::Beam => settings.beam,
            Self::BeamInToolbar => !HomeLayout::read(settings).is_tool_hidden(HomeLayout::BEAM),
            Self::SendFolders => settings.send_folders,
            Self::SendLater => settings.send_later,
            Self::ShareActivity => settings.share_activity,
            Self::ChatPopups => settings.chat_popups,
            Self::Waves => settings.waves,
            Self::AchievementPopups => settings.achievement_popups,
            Self::WeatherAutoLocation => settings.weather_auto_location,
            Self::SkyColors => settings.sky_colors,
            Self::MediaControls => settings.media_controls,
            Self::Focumon => settings.focumon,
            Self::AiUsage => settings.ai_usage,
            Self::CalculatorKeypad => settings.calculator_keypad,
            Self::CalculatorScientific => settings.calculator_scientific,
        }
    }

    pub fn set(self, settings: &mut AppSettings, value: bool, platform: &PlatformServices) {
        match self {
            Self::Animations => settings.animations = value,
            Self::Bounce => settings.bounce = value,
            Self::Jelly => settings.jelly = value,
            Self::ShowVerity => settings.show_verity = value,
            Self::VerityInClosedNotch => settings.verity_in_closed_notch = value,
            Self::ReactiveEqualizer => settings.reactive_equalizer = value,
            Self::Lyrics => settings.lyrics = value,
            Self::Draggable => settings.draggable = value,
            Self::MiniIdle => settings.mini_idle = value,
            Self::AiRings => settings.ai_rings = value,
            Self::Autostart => {
                platform.autostart.set(value);
            }
            Self::HotKey => settings.hot_key = value,
            Self::HideNotch => settings.hide_notch = value,
            Self::HideOverBrowsers => settings.hide_over_browsers = value,
            Self::WinterSidebarHat => settings.winter_sidebar_hat = value,
            Self::WinterFeature(bit) => {
                let mut cur = WinterFeature::from_bits_truncate(settings.winter_features);
                if value {
                    cur.0 |= bit.0;
                } else {
                    cur.0 &= !bit.0;
                }
                settings.winter_features = cur.bits();
            }
            Self::MutePopOuts => settings.mute_pop_outs = value,
            Self::Downloads => settings.downloads = value,
            Self::Screenshots => settings.screenshots = value,
            Self::ScreenshotText => settings.screenshot_text = value,
            Self::CapsLock => settings.caps_lock = value,
            Self::AllNotifications => settings.all_notifications = value,
            Self::TeamsPopups => settings.teams_popups = value,
            Self::SpotifyPopups => settings.spotify_popups = value,
            Self::ClosedNotchMessages => settings.closed_notch_messages = value,
            Self::NotchOnlyPopups => settings.notch_only_popups = value,
            Self::DiskWarning => settings.disk_warning = value,
            Self::UsbDrives => settings.usb_drives = value,
            Self::Connectivity => settings.connectivity = value,
            Self::Calls => settings.calls = value,
            Self::PauseForCalls => settings.pause_for_calls = value,
            Self::Privacy => settings.privacy = value,
            Self::Dictation => settings.dictation = value,
            Self::Vpn => settings.vpn = value,
            Self::ClipboardHistory => settings.clipboard_history = value,
            Self::ClearPasswords => settings.clear_passwords = value,
            Self::Totp => settings.totp = value,
            Self::Beam => settings.beam = value,
            Self::BeamInToolbar => {
                let layout = HomeLayout::read(settings).hide_tool(HomeLayout::BEAM, !value);
                layout.write(settings);
            }
            Self::SendFolders => settings.send_folders = value,
            Self::SendLater => settings.send_later = value,
            Self::ShareActivity => settings.share_activity = value,
            Self::ChatPopups => settings.chat_popups = value,
            Self::Waves => settings.waves = value,
            Self::AchievementPopups => settings.achievement_popups = value,
            Self::WeatherAutoLocation => settings.weather_auto_location = value,
            Self::SkyColors => settings.sky_colors = value,
            Self::MediaControls => settings.media_controls = value,
            Self::Focumon => settings.focumon = value,
            Self::AiUsage => settings.ai_usage = value,
            Self::CalculatorKeypad => settings.calculator_keypad = value,
            Self::CalculatorScientific => settings.calculator_scientific = value,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsSwitchDef {
    pub key: SettingKey,
    pub header: &'static str,
    pub glyph: Option<char>,
    pub use_ai_icon: bool,
    pub help: Option<&'static str>,
    pub secret: Option<&'static str>,
    pub action_label: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct SettingsGroupDef {
    pub id: &'static str,
    pub title: &'static str,
    pub glyph: char,
    pub color: Color32,
    pub subtitle: &'static str,
    pub switches: Vec<SettingsSwitchDef>,
}

pub fn build_start_page_switches() -> Vec<SettingsSwitchDef> {
    vec![
        SettingsSwitchDef {
            key: SettingKey::MediaControls,
            header: "Media controls",
            glyph: Some('\u{E8D6}'),
            use_ai_icon: false,
            help: Some("Show music and video controls, artwork and track details."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::Focumon,
            header: "Show Focumon",
            glyph: Some('\u{E7FC}'),
            use_ai_icon: false,
            help: Some("Show your monster and timer in the open toolbar and the closed notch. Requires the Focumon for Holm browser extension."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::AiUsage,
            header: "AI usage",
            glyph: None,
            use_ai_icon: true,
            help: Some("Show Claude and Codex limits and active sessions in the notch."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::CalculatorKeypad,
            header: "Calculator keypad",
            glyph: Some('\u{E8EF}'),
            use_ai_icon: false,
            help: Some("The calculator as a keypad, as on a phone: a big number over round keys, × before +, and = again repeats the last step. Off, you type the sum."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::CalculatorScientific,
            header: "Scientific calculator",
            glyph: Some('\u{E8EF}'),
            use_ai_icon: false,
            help: Some("More keys in the calculator: √, x², xʸ, 1/x, π, brackets, sin, cos, tan (in radians), ln, log and n!."),
            secret: None,
            action_label: None,
        },
    ]
}

fn winter_switches() -> Vec<SettingsSwitchDef> {
    use crate::windows::notch::winter::{
        WINTER_FEATURE_SWITCHES_AFTER_HAT, WINTER_FEATURE_SWITCHES_BEFORE_HAT,
    };
    let mut out = Vec::with_capacity(
        WINTER_FEATURE_SWITCHES_BEFORE_HAT.len() + 1 + WINTER_FEATURE_SWITCHES_AFTER_HAT.len(),
    );
    for w in WINTER_FEATURE_SWITCHES_BEFORE_HAT {
        out.push(SettingsSwitchDef {
            key: SettingKey::WinterFeature(w.feature),
            header: w.title,
            glyph: Some(w.glyph),
            use_ai_icon: false,
            help: Some(w.help),
            secret: None,
            action_label: None,
        });
    }
    out.push(SettingsSwitchDef {
        key: SettingKey::WinterSidebarHat,
        header: "Sidebar Santa hat",
        glyph: Some('\u{E734}'),
        use_ai_icon: false,
        help: Some("Show the Santa hat on Holm's sidebar brand icon during December."),
        secret: None,
        action_label: None,
    });
    for w in WINTER_FEATURE_SWITCHES_AFTER_HAT {
        out.push(SettingsSwitchDef {
            key: SettingKey::WinterFeature(w.feature),
            header: w.title,
            glyph: Some(w.glyph),
            use_ai_icon: false,
            help: Some(w.help),
            secret: None,
            action_label: None,
        });
    }
    out
}

pub fn build_settings_groups(platform: &PlatformServices) -> Vec<SettingsGroupDef> {
    build_settings_groups_with_caps(
        cfg!(target_os = "windows"),
        platform.media_keys.is_supported(),
        platform.location.is_supported(),
    )
}

pub fn build_settings_groups_with_caps(
    is_windows: bool,
    media_keys_supported: bool,
    location_supported: bool,
) -> Vec<SettingsGroupDef> {
    let mut popouts = vec![
        SettingsSwitchDef {
            key: SettingKey::MutePopOuts,
            header: "Mute pop-outs",
            glyph: Some('\u{E74F}'),
            use_ai_icon: false,
            help: Some("Hide message and notification pop-outs. Unread counts still appear."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::Downloads,
            header: "Downloads",
            glyph: Some('\u{E896}'),
            use_ai_icon: false,
            help: Some("A finished download pops out with Open and Show."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::Screenshots,
            header: "Screenshots",
            glyph: Some('\u{E722}'),
            use_ai_icon: false,
            help: Some("A new screenshot pops out with Send and Shelf."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::ScreenshotText,
            header: "Copy text from screenshots",
            glyph: Some('\u{E8D2}'),
            use_ai_icon: false,
            help: Some(if is_windows {
                "Read the text in a screenshot with Windows' own OCR."
            } else {
                "Read the text in a screenshot with tesseract, on this computer."
            }),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::CapsLock,
            header: "Caps Lock hint",
            glyph: Some('\u{E765}'),
            use_ai_icon: false,
            help: Some("The notch says when Caps Lock goes on or off."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::AllNotifications,
            header: "All notifications in the notch",
            glyph: Some('\u{E7E7}'),
            use_ai_icon: false,
            help: Some(if is_windows {
                "Every app's notification pops out at the top in the notch, not only messages. Turn on Do not disturb in Windows to keep its own banners away; they still reach Holm."
            } else {
                "Every app's notification pops out at the top in the notch, not only messages. Turn on Do not disturb in your desktop to keep its own banners away; they still reach Holm."
            }),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::TeamsPopups,
            header: "Teams notifications",
            glyph: Some('\u{E74F}'),
            use_ai_icon: false,
            help: Some("Requires all notifications. Off mutes Microsoft Teams in the notch."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::SpotifyPopups,
            header: "Spotify notifications",
            glyph: Some('\u{E8D6}'),
            use_ai_icon: false,
            help: Some("Requires all notifications. Off by default so track changes don't pop out."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::ClosedNotchMessages,
            header: "Messages in closed notch",
            glyph: Some('\u{E8BD}'),
            use_ai_icon: false,
            help: Some("Show unread messenger badges on the closed notch. Off shows them only when open."),
            secret: None,
            action_label: None,
        },
    ];
    if media_keys_supported {
        popouts.push(SettingsSwitchDef {
            key: SettingKey::NotchOnlyPopups,
            header: "Volume and media only in the notch",
            glyph: Some('\u{E995}'),
            use_ai_icon: false,
            help: Some("Holm takes the volume and media keys and changes the volume or track itself, so Windows' own pop-up doesn't show and the notch does. Brightness keys stay with Windows."),
            secret: None,
            action_label: None,
        });
    }
    popouts.extend([
        SettingsSwitchDef {
            key: SettingKey::DiskWarning,
            header: "Low disk space warning",
            glyph: Some('\u{EDA2}'),
            use_ai_icon: false,
            help: Some("One warning when the system drive runs low."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::UsbDrives,
            header: "USB drives",
            glyph: Some('\u{E88E}'),
            use_ai_icon: false,
            help: Some("USB sticks pop out with Open and Eject."),
            secret: None,
            action_label: None,
        },
        SettingsSwitchDef {
            key: SettingKey::Connectivity,
            header: "Internet connection lost",
            glyph: Some('\u{E701}'),
            use_ai_icon: false,
            help: Some("Says when the internet drops and when it's back."),
            secret: None,
            action_label: None,
        },
    ]);

    let mut weather = Vec::new();
    if location_supported {
        weather.push(SettingsSwitchDef {
            key: SettingKey::WeatherAutoLocation,
            header: "Set up weather using approximate location",
            glyph: Some('\u{E81D}'),
            use_ai_icon: false,
            help: Some("Uses Windows location once if no city is set. Coordinates are rounded and sent only to Open-Meteo for the forecast; no IP lookup."),
            secret: None,
            action_label: None,
        });
    }
    weather.push(SettingsSwitchDef {
        key: SettingKey::SkyColors,
        header: "Sky colours",
        glyph: Some('\u{E790}'),
        use_ai_icon: false,
        help: Some("With nothing playing, the open notch glows in the colours of the time of day and the weather. Off, it stays plain black."),
        secret: None,
        action_label: None,
    });

    vec![
        SettingsGroupDef {
            id: "general",
            title: "General",
            glyph: '\u{E713}',
            color: Color32(0xFF63_6366),
            subtitle: "How the notch looks and starts",
            switches: vec![
                SettingsSwitchDef {
                    key: SettingKey::Animations,
                    header: "Animations",
                    glyph: Some('\u{E945}'),
                    use_ai_icon: false,
                    help: Some("Smooth transitions, the moving equalizer, GIFs and the animated sky."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Bounce,
                    header: "Bouncy motion",
                    glyph: Some('\u{E945}'),
                    use_ai_icon: false,
                    help: Some("The notch springs open with a little bounce. Off, it glides in without overshooting. How much it bounces: right-click the notch › Customize › Bounce."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Jelly,
                    header: "shi lwk jelly",
                    glyph: Some('\u{E76E}'),
                    use_ai_icon: false,
                    help: Some("Everything wobbles like jelly. Way too much. Just for fun."),
                    secret: Some("jelly"),
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::ShowVerity,
                    header: "Verity",
                    glyph: Some('\u{E76E}'),
                    use_ai_icon: false,
                    help: Some("Verity lives in your notch, at the top of the open notch. Click her to pet her, drag to throw her, right-click to feed her. She dances to music, sleeps at night and gets hungry without treats."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::VerityInClosedNotch,
                    header: "Verity in the closed notch",
                    glyph: Some('\u{E76E}'),
                    use_ai_icon: false,
                    help: Some("Verity also sits small beside the closed notch, while it rests or plays music."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::ReactiveEqualizer,
                    header: "Equalizer follows the music",
                    glyph: Some('\u{E8D6}'),
                    use_ai_icon: false,
                    help: Some("The equalizer bars move with the music that plays. Only the loudness is read, nothing is recorded."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Lyrics,
                    header: "Synced lyrics",
                    glyph: Some('\u{EC4F}'),
                    use_ai_icon: false,
                    help: Some("Shows time-synced lyrics in the open player when available. Sends the current track title and artist to lrclib.net."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Draggable,
                    header: "Drag notch position",
                    glyph: Some('\u{E7C2}'),
                    use_ai_icon: false,
                    help: Some("Drag the notch by its top edge to move it left or right. Its position is remembered, even with dragging off."),
                    secret: None,
                    action_label: Some("Reset Position"),
                },
                SettingsSwitchDef {
                    key: SettingKey::MiniIdle,
                    header: "Minimize when idle",
                    glyph: Some('\u{E921}'),
                    use_ai_icon: false,
                    help: Some("The notch shrinks to a small pill while nothing is going on."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::AiRings,
                    header: "AI usage rings",
                    glyph: None,
                    use_ai_icon: true,
                    help: Some("A ring at each end of the closed notch shows the usage at a glance. Hover a ring to open the AI page. Requires AI usage under Settings › Start page."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Autostart,
                    header: if is_windows {
                        "Start with Windows"
                    } else {
                        "Start at sign-in"
                    },
                    glyph: Some('\u{E7E8}'),
                    use_ai_icon: false,
                    help: Some(if is_windows {
                        "Holm starts when you sign in to Windows."
                    } else {
                        "Holm starts when you sign in."
                    }),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::HotKey,
                    header: "Keyboard shortcut opens and closes the notch",
                    glyph: Some('\u{E765}'),
                    use_ai_icon: false,
                    help: Some("Press {shortcut} anywhere to open or close the notch. Reserves {shortcut} across all apps."),
                    secret: None,
                    action_label: Some("Change…"),
                },
                SettingsSwitchDef {
                    key: SettingKey::HideNotch,
                    header: "Hide the notch",
                    glyph: Some('\u{E8F8}'),
                    use_ai_icon: false,
                    help: Some("Hides the notch and its pop-outs until you press {shortcut}."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::HideOverBrowsers,
                    header: "Minimize over browser tabs",
                    glyph: Some('\u{E774}'),
                    use_ai_icon: false,
                    help: Some("While a maximized browser is in front on the notch's screen, the notch shrinks to a small pill so the tabs under it can be clicked. Hover over or click the pill to open Holm. Off by default."),
                    secret: None,
                    action_label: None,
                },
            ],
        },
        SettingsGroupDef {
            id: "winter",
            title: "Winter",
            glyph: '\u{E708}',
            color: Color32(0xFF5A_C8FA),
            subtitle: "Seasonal snow, lights and festive touches in December and New Year",
            switches: winter_switches(),
        },
        SettingsGroupDef {
            id: "popouts",
            title: "Pop-outs",
            glyph: '\u{EA8F}',
            color: Color32(0xFFFF_9F0A),
            subtitle: "What pops out of the notch when it happens",
            switches: popouts,
        },
        SettingsGroupDef {
            id: "privacy",
            title: "Calls and privacy",
            glyph: '\u{E72E}',
            color: Color32(0xFF34_C759),
            subtitle: "Calls, the microphone and camera, and your clipboard",
            switches: vec![
                SettingsSwitchDef {
                    key: SettingKey::Calls,
                    header: "Calls",
                    glyph: Some('\u{E717}'),
                    use_ai_icon: false,
                    help: Some("Shows a call with its time and a mute button."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::PauseForCalls,
                    header: "Pause music during calls",
                    glyph: Some('\u{E769}'),
                    use_ai_icon: false,
                    help: Some("Music pauses when a call starts and plays on after."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Privacy,
                    header: "Microphone and camera dot",
                    glyph: Some('\u{E720}'),
                    use_ai_icon: false,
                    help: Some("A dot beside the notch while an app uses the microphone or camera."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Dictation,
                    header: "Dictation with Handy",
                    glyph: Some('\u{E720}'),
                    use_ai_icon: false,
                    help: Some(if is_windows {
                        "Dictate with Handy, free and offline: the notch shows when it listens, and Handy's own overlay stays out of sight. Holm finds Handy or offers to install it."
                    } else {
                        "Dictate with Handy, free and offline: the notch shows when it listens. Holm finds Handy or offers to install it."
                    }),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Vpn,
                    header: "VPN indicator",
                    glyph: Some('\u{E72E}'),
                    use_ai_icon: false,
                    help: Some("A small lock while a VPN is connected."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::ClipboardHistory,
                    header: "Record clipboard history",
                    glyph: Some('\u{E77F}'),
                    use_ai_icon: false,
                    help: Some("Keep up to 20 copied texts and pictures for this session. Turning this off clears the history."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::ClearPasswords,
                    header: "Clear copied passwords after 30 s",
                    glyph: Some('\u{E8D7}'),
                    use_ai_icon: false,
                    help: Some("Copied passwords leave the clipboard after 30 seconds. Copied texts stay in memory; copied pictures wait in your temp folder until the list is cleared or Holm restarts. Passwords marked private by password managers are never read."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Totp,
                    header: "Authenticator (2FA)",
                    glyph: Some('\u{E8D7}'),
                    use_ai_icon: false,
                    help: Some("2FA codes in the open notch and clipboard offer for copied 2FA keys. Stored encrypted on this computer."),
                    secret: None,
                    action_label: None,
                },
            ],
        },
        SettingsGroupDef {
            id: "beam",
            title: "Beam",
            glyph: '\u{E724}',
            color: Color32(0xFF0A_84FF),
            subtitle: "Sending files to friends, people nearby and your phone",
            switches: vec![
                SettingsSwitchDef {
                    key: SettingKey::Beam,
                    header: "Beam (drop files on the notch)",
                    glyph: Some('\u{E724}'),
                    use_ai_icon: false,
                    help: Some("Drop files on the notch to send them. Also needed for friends and chat. Holm looks at copied text for friend and file codes; nothing of it is kept or sent."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::BeamInToolbar,
                    header: "Beam in the tool bar",
                    glyph: Some('\u{E724}'),
                    use_ai_icon: false,
                    help: Some("A Beam button in the open notch's tool bar: drag files in to send them, or receive from your phone or with a code. Also under Settings › Start page."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::SendFolders,
                    header: "Send folders as ZIP",
                    glyph: Some('\u{E8B7}'),
                    use_ai_icon: false,
                    help: Some("Folders are packed as a ZIP before they're sent."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::SendLater,
                    header: "Send later when a friend is offline",
                    glyph: Some('\u{E823}'),
                    use_ai_icon: false,
                    help: Some("Files for an offline friend wait and go once they're back."),
                    secret: None,
                    action_label: None,
                },
            ],
        },
        SettingsGroupDef {
            id: "friends",
            title: "Friends",
            glyph: '\u{E716}',
            color: Color32(0xFFFF_375F),
            subtitle: "Chat and what your friends see",
            switches: vec![
                SettingsSwitchDef {
                    key: SettingKey::ShareActivity,
                    header: "Share my activity",
                    glyph: Some('\u{E716}'),
                    use_ai_icon: false,
                    help: Some("Friends see what you're doing: the song, a call, the game you play, a timer. Only friends, sealed like every note."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::ChatPopups,
                    header: "Chat pop-outs",
                    glyph: Some('\u{E8BD}'),
                    use_ai_icon: false,
                    help: Some("A friend's message pops out of the notch with Reply. It's in Chat either way."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::Waves,
                    header: "Waves from friends",
                    glyph: Some('\u{E716}'),
                    use_ai_icon: false,
                    help: Some("Show a pop-out when a friend waves at you."),
                    secret: None,
                    action_label: None,
                },
                SettingsSwitchDef {
                    key: SettingKey::AchievementPopups,
                    header: "Achievement pop-outs",
                    glyph: Some('\u{E734}'),
                    use_ai_icon: false,
                    help: Some("A trophy pops out of the notch when you unlock an achievement."),
                    secret: None,
                    action_label: None,
                },
            ],
        },
        SettingsGroupDef {
            id: "weather",
            title: "Weather",
            glyph: '\u{E706}',
            color: Color32(0xFF32_ADE6),
            subtitle: "The weather in the notch",
            switches: weather,
        },
    ]
}

#[derive(Debug, Clone)]
pub enum SwitchEvent {
    Toggled(SettingKey),
    ResetPosition,
    ChangeShortcut,
}

#[derive(Clone)]
pub struct SwitchRow {
    pub key: SettingKey,
    pub group_id: &'static str,
    pub secret: Option<&'static str>,
    pub row_node: NodeId,
    pub divider_node: Option<NodeId>,
    pub toggle: ToggleSwitch,
    pub toggle_node: NodeId,
}

pub struct SwitchesState {
    pub rows: Vec<SwitchRow>,
    pub values: HashMap<SettingKey, bool>,
    pub events: Arc<Mutex<Vec<SwitchEvent>>>,
}

impl SwitchesState {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            values: HashMap::new(),
            events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn drain_events(&self) -> Vec<SwitchEvent> {
        let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }

    pub fn get_draft(&self, key: SettingKey) -> Option<bool> {
        self.values.get(&key).copied()
    }

    pub fn set_draft(&mut self, key: SettingKey, on: bool, animate: bool, now_s: f64) {
        self.values.insert(key, on);
        for row in &self.rows {
            if row.key == key {
                row.toggle.set(on, animate, now_s);
            }
        }
    }

    pub fn toggle_key(&mut self, key: SettingKey, animate: bool, now_s: f64) {
        let next = !self.values.get(&key).copied().unwrap_or(false);
        self.set_draft(key, next, animate, now_s);
    }

    pub fn has_changes(&self, settings: &AppSettings, autostart_enabled: bool) -> bool {
        self.rows
            .iter()
            .any(|r| r.toggle.is_on() != r.key.get(settings, autostart_enabled))
    }

    pub fn apply_to(&self, settings: &mut AppSettings, platform: &PlatformServices) -> bool {
        let autostart = platform.autostart.is_enabled();
        let mut any = false;
        for row in &self.rows {
            let on = row.toggle.is_on();
            if on != row.key.get(settings, autostart) {
                row.key.set(settings, on, platform);
                any = true;
            }
        }
        any
    }

    pub fn refresh_from_settings(
        &mut self,
        settings: &AppSettings,
        autostart_enabled: bool,
        now_s: f64,
    ) {
        for row in &self.rows {
            let v = row.key.get(settings, autostart_enabled);
            self.values.insert(row.key, v);
            row.toggle.set(v, false, now_s);
        }
    }

    pub fn reset_defaults(&mut self, animate: bool, now_s: f64) {
        let defaults = AppSettings::default();
        for row in &self.rows {
            let v = row.key.get(&defaults, false);
            self.values.insert(row.key, v);
            row.toggle.set(v, animate, now_s);
        }
    }

    pub fn has_hidden_secret(&self, scene: &Scene, page_id: &str) -> bool {
        self.rows.iter().any(|r| {
            r.group_id == page_id
                && r.secret.is_some()
                && scene.nodes.get(r.row_node).is_some_and(|n| !n.visible)
        })
    }

    pub fn reveal_secret(&self, scene: &mut Scene, page_id: &str, keyword: &str) -> bool {
        let mut revealed = false;
        for r in &self.rows {
            if r.group_id == page_id && r.secret == Some(keyword) {
                if let Some(div) = r.divider_node {
                    scene.set_visible(div, true);
                }
                scene.set_visible(r.row_node, true);
                revealed = true;
            }
        }
        revealed
    }

    pub fn step_animations(&self, scene: &mut Scene, now_s: f64) -> bool {
        let mut any = false;
        for row in &self.rows {
            if row.toggle.step(now_s) {
                scene.mark_dirty(row.toggle_node, holm_ui::DirtyFlags::PAINT);
                any = true;
            }
        }
        any
    }
}

impl Default for SwitchesState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
struct AiSmallIcon {
    color: Color32,
}

impl CustomControl for AiSmallIcon {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut holm_ui::TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(14.0),
            height: known.height.unwrap_or(14.0),
        }
    }

    fn paint(
        &self,
        bounds: Rect,
        list: &mut holm_ui::DisplayList,
        _text: &mut holm_ui::TextEngine,
    ) {
        AiMarks::paint(AiTool::ClaudeCode, bounds, Some(self.color), list);
    }
}

/// Builds a `GroupPage` card containing all rows for one `SettingsGroupDef`.
pub fn build_group_page(
    scene: &mut Scene,
    parent: NodeId,
    group: &SettingsGroupDef,
    theme: &HubTheme,
    settings: &AppSettings,
    autostart_enabled: bool,
    state: &mut SwitchesState,
) -> NodeId {
    let look = &theme.look;
    let card = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            ..Default::default()
        },
        if look.instrument {
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            }
        } else {
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: if look.aero {
                    Some(BorderStyle {
                        brush: Brush::Solid(theme.line),
                        width: 1.0,
                    })
                } else {
                    None
                },
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            }
        },
    );

    for (i, sw) in group.switches.iter().enumerate() {
        let initial = state
            .values
            .get(&sw.key)
            .copied()
            .unwrap_or_else(|| sw.key.get(settings, autostart_enabled));
        state.values.insert(sw.key, initial);
        let hidden_secret = sw.secret.is_some() && !initial;

        let divider_node = if look.instrument || i > 0 {
            let d = scene.add_node(
                card,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: length(1.0),
                    },
                    margin: taffy::Rect {
                        left: length(look.pick(0.0, 58.0)),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    display: if hidden_secret {
                        Display::None
                    } else {
                        Display::Flex
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.line)),
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            Some(d)
        } else {
            None
        };

        let row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                min_size: Size {
                    width: auto(),
                    height: length(56.0),
                },
                padding: taffy::Rect {
                    left: length(look.pick(2.0, 14.0)),
                    top: length(look.pick(11.0, 10.0)),
                    right: length(look.pick(4.0, 16.0)),
                    bottom: length(look.pick(11.0, 10.0)),
                },
                display: if hidden_secret {
                    Display::None
                } else {
                    Display::Flex
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(row) {
            n.cursor = CursorKind::Pointer;
        }

        if !look.instrument {
            let tok = theme.icon_tile_tokens(group.color, 30.0);
            let tile = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(tok.size),
                        height: length(tok.size),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(14.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: tok.bg,
                    border: tok.border.map(|b| BorderStyle {
                        brush: Brush::Solid(b),
                        width: tok.border_thickness,
                    }),
                    radii: [tok.radius; 4],
                    shadow: None,
                },
            );
            if sw.use_ai_icon {
                let icon_node = scene.add_node(
                    tile,
                    Style {
                        size: Size {
                            width: length(tok.glyph_size),
                            height: length(tok.glyph_size),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(AiSmallIcon {
                        color: tok.glyph_color,
                    })),
                );
                if let Some(n) = scene.nodes.get_mut(icon_node) {
                    n.handlers.transparent_to_hit = true;
                }
            } else if let Some(ch) = sw.glyph {
                let icon_node = scene.add_node(
                    tile,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: ch,
                        size: tok.glyph_size,
                        color: tok.glyph_color,
                    },
                );
                if let Some(n) = scene.nodes.get_mut(icon_node) {
                    n.handlers.transparent_to_hit = true;
                }
            }
        }

        let words = scene.add_node(
            row,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let hdr = scene.add_node(
            words,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                sw.header,
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 14.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(hdr) {
            n.handlers.transparent_to_hit = true;
        }
        if let Some(help) = sw.help {
            let formatted_help = if help.contains("{shortcut}") {
                let sc = crate::windows::notch::hot_key::HotKeyController::shortcut(settings)
                    .to_string();
                help.replace("{shortcut}", &sc)
            } else {
                help.to_string()
            };
            let h_node = scene.add_node(
                words,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(2.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    formatted_help,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(h_node) {
                n.handlers.transparent_to_hit = true;
            }
        }

        if let Some(action_label) = sw.action_label {
            let act_tok = theme.action_tokens(false);
            let act_btn = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: auto(),
                        height: length(28.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(3.0),
                        right: length(10.0),
                        bottom: length(3.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(12.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(act_tok.bg),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(act_tok.border),
                        width: act_tok.border_thickness,
                    }),
                    radii: [act_tok.radius; 4],
                    shadow: None,
                },
            );
            let lbl = scene.add_node(
                act_btn,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    action_label,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: act_tok.font_size,
                        weight: act_tok.font_weight,
                        color: act_tok.fg,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(lbl) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_q = Arc::clone(&state.events);
            let act_ev = if sw.key == SettingKey::HotKey {
                SwitchEvent::ChangeShortcut
            } else {
                SwitchEvent::ResetPosition
            };
            if let Some(n) = scene.nodes.get_mut(act_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                    ev.handled = true;
                }));
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_q.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(act_ev.clone());
                }));
            }
        }

        let toggle = ToggleSwitch::new(look, initial);
        let (tw, th) = toggle.logical_size();
        let toggle_node = scene.add_node(
            row,
            Style {
                size: Size {
                    width: length(tw),
                    height: length(th),
                },
                margin: taffy::Rect {
                    left: length(16.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(toggle.clone())),
        );
        if let Some(n) = scene.nodes.get_mut(toggle_node) {
            n.handlers.transparent_to_hit = true;
        }

        let key = sw.key;
        let ev_q = Arc::clone(&state.events);
        if let Some(n) = scene.nodes.get_mut(row) {
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_q.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(SwitchEvent::Toggled(key));
            }));
        }

        state.rows.push(SwitchRow {
            key: sw.key,
            group_id: group.id,
            secret: sw.secret,
            row_node: row,
            divider_node,
            toggle,
            toggle_node,
        });
    }

    card
}

//! Notch right-click context menu & Customize submenus (`Holm.App/NotchWindow*.cs`).
//!
//! Calls `HostSession::show_context_menu` first (Win32 / Headless) and falls back
//! to an in-scene `holm-ui` popup overlay (`root_overlay`) when `show_context_menu`
//! returns `false` (Linux X11 / Wayland).

use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_ui::display_list::{BoxShadow, Brush, Rect};
use holm_ui::{
    BorderStyle, Color32, HubTheme, Look, NodeId, NodeKind, NotchButton, Scene, SurfaceRole,
};
use taffy::prelude::*;

use crate::host::{HostSession, MenuItemSpec, ScreenMonitorInfo};
use crate::windows::notch::ai_wings::wire_notch_button;
use crate::windows::notch::home::clear_children;

/// Menu action commands emitted by either native `MenuSelected` or the in-scene fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuCommand {
    ToggleTimer,
    OpenSleepTimer,
    SetSleepMinutes(u32),
    CancelSleep,
    ToggleSleepMoon,
    Timer(super::timer::TimerMenuPick),
    Ai(super::ai_launcher::AiMenuPick),
    VerityFeed,
    VerityPet,
    BeamClipboardText,
    ToggleBeamTextReceive,
    BeamReceiveCopiedCode,
    BeamReceivePhone,
    ToggleMutePopups,
    OpenHubPage(String),
    ToggleAiButton,
    SetCollapsedSize(String),
    SetExpandedSize(String),
    SetExpandedWidth(u32),
    ToggleBounce,
    SelectDisplay(String),
    SetBounceLevel(String),
    ToggleMessages,
    ToggleMessengerApp(String),
    OpenNotificationAccess,
    ToggleQuietHours,
    SetQuietFrom(String),
    SetQuietUntil(String),
    ToggleQuietVip(String),
    ToggleWeather,
    ChooseWeatherPlace,
    UseApproximateLocation,
    /// The Bluetooth button's menu: the switch, a paired device, the settings (`Output.cs`).
    BluetoothRadio(bool),
    BluetoothDevice(String),
    BluetoothSettings,
    /// The output button's menu: the output to play on.
    SelectOutput(String),
    Quit,
}

/// `Sizes` in C#: the same four for the closed and the open notch.
pub const SIZES: &[(&str, f64)] = &[
    ("Small", 0.85),
    ("Normal", 1.0),
    ("Large", 1.15),
    ("Extra large", 1.3),
];

/// `BounceLevels` in C#.
pub const BOUNCE_LEVELS: &[(&str, f64)] = &[
    ("Subtle", 0.5),
    ("Normal", 1.0),
    ("Lively", holm_core::spring::Spring::MAX_BOUNCE),
];

const QUIET_STARTS: &[&str] = &["20:00", "21:00", "22:00", "23:00", "00:00"];
const QUIET_ENDS: &[&str] = &["05:00", "06:00", "07:00", "08:00", "09:00"];

/// The scale a size name stands for; an unknown name is Normal.
pub fn size_scale(name: &str) -> f64 {
    SIZES
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(1.0, |(_, scale)| *scale)
}

fn action(id: String, label: impl Into<String>, enabled: bool, checked: Option<bool>) -> MenuItemSpec {
    MenuItemSpec::Action {
        id,
        label: label.into(),
        enabled,
        checked,
    }
}

fn size_items(prefix: &str, selected: f64) -> Vec<MenuItemSpec> {
    SIZES
        .iter()
        .map(|(name, scale)| {
            let id = format!("{prefix}_size:{name}");
            action(id, *name, true, Some((selected - scale).abs() < 0.01))
        })
        .collect()
}

/// Messages › Show messages, then one switch per app, and what's missing for full messages
/// (`FillMessagesMenu`): the access hint opens the system's settings once access was refused.
fn messages_items(settings: &AppSettings, access_hint: Option<&(String, bool)>) -> Vec<MenuItemSpec> {
    let mut items = vec![
        action("msg_all".into(), "Show messages", true, Some(settings.messages)),
        MenuItemSpec::Separator,
    ];
    items.extend(holm_core::notify::Messengers::all().iter().map(|app| {
        let shown = !settings.muted_apps.iter().any(|k| k == app.key);
        action(format!("msg_app:{}", app.key), app.name, settings.messages, Some(shown))
    }));
    if settings.messages
        && let Some((hint, denied)) = access_hint
    {
        items.push(MenuItemSpec::Separator);
        items.push(action("msg_access".into(), hint.clone(), *denied, None));
    }
    items
}

/// Quiet hours: the switch, from and until, and the apps and people that still pop out
/// (`FillQuietMenu`). The times are listed here, not one level deeper: the in-notch menu shows
/// three levels.
fn quiet_items(settings: &AppSettings, people: &[String]) -> Vec<MenuItemSpec> {
    use holm_core::system::QuietHours;
    let mut items = vec![action(
        "quiet_on".into(),
        "Quiet hours",
        true,
        Some(settings.quiet_hours),
    )];
    for (label, id, times, current) in [
        ("From", "quiet_from", QUIET_STARTS, &settings.quiet_from),
        ("Until", "quiet_until", QUIET_ENDS, &settings.quiet_until),
    ] {
        items.push(MenuItemSpec::Separator);
        items.push(action(String::new(), label, false, None));
        items.extend(
            times
                .iter()
                .map(|t| action(format!("{id}:{t}"), *t, true, Some(current == t))),
        );
    }
    items.push(MenuItemSpec::Separator);
    items.push(action(String::new(), "Still pop out:", false, None));
    let vip_item = |label: &str, vip: String| {
        let on = settings.quiet_vips.iter().any(|v| v.eq_ignore_ascii_case(&vip));
        action(format!("quiet_vip:{vip}"), label, true, Some(on))
    };
    items.extend(
        holm_core::notify::Messengers::all()
            .iter()
            .map(|app| vip_item(app.name, format!("{}{}", QuietHours::APP_PREFIX, app.key))),
    );
    if !people.is_empty() {
        items.push(MenuItemSpec::Separator);
        items.extend(
            people
                .iter()
                .map(|name| vip_item(name, format!("{}{name}", QuietHours::PERSON_PREFIX))),
        );
    }
    items
}

/// Who wrote lately, and whoever was let through before, so they can be taken off again
/// (`FillQuietMenu`).
pub fn quiet_people(messages: &[holm_core::notify::ChatMessage], vips: &[String]) -> Vec<String> {
    use holm_core::system::QuietHours;
    let recent: Vec<(String, jiff::Timestamp)> = messages
        .iter()
        .filter(|m| !m.count_only)
        .map(|m| (m.title.clone(), m.time))
        .collect();
    let mut people = QuietHours::recent_people(&recent, 8);
    for name in vips.iter().filter_map(|v| v.strip_prefix(QuietHours::PERSON_PREFIX)) {
        if !people.iter().any(|p| p.eq_ignore_ascii_case(name)) {
            people.push(name.to_string());
        }
    }
    people
}

/// Weather: the switch, the place, approximate location (`FillWeatherMenu`).
fn weather_items(settings: &AppSettings, location_supported: bool) -> Vec<MenuItemSpec> {
    let place = match settings.weather_place.as_deref() {
        Some(name) if !name.is_empty() => format!("Place: {}…", name.split(',').next().unwrap_or(name)),
        _ => "Choose the place…".into(),
    };
    let mut items = vec![
        action("weather_on".into(), "Show the weather", true, Some(settings.weather)),
        action("weather_place".into(), place, settings.weather, None),
    ];
    if location_supported {
        items.push(action(
            "weather_auto".into(),
            "Use approximate location",
            settings.weather,
            None,
        ));
    }
    items.push(action(String::new(), "From Open-Meteo, every 30 minutes", false, None));
    items
}

/// One entry per display, left to right, when there are two or more (`ListScreens`).
pub fn screen_entries(monitors: &[ScreenMonitorInfo], chosen: Option<&str>) -> Vec<MenuItemSpec> {
    if monitors.len() < 2 {
        return Vec::new();
    }
    let mut screens: Vec<&ScreenMonitorInfo> = monitors.iter().collect();
    screens.sort_by_key(|m| (m.bounds_px.x, m.bounds_px.y));
    let places: &[&str] = match screens.len() {
        2 => &["Left", "Right"],
        3 => &["Left", "Middle", "Right"],
        _ => &[],
    };
    let key = |m: &ScreenMonitorInfo| if m.name.is_empty() { m.id.clone() } else { m.name.clone() };
    let chosen_key = chosen
        .filter(|c| !c.is_empty())
        .and_then(|c| {
            screens
                .iter()
                .find(|m| m.name.eq_ignore_ascii_case(c) || m.id == c)
                .map(|m| key(m))
        })
        .or_else(|| screens.iter().find(|m| m.is_primary).map(|m| key(m)))
        .or_else(|| screens.first().map(|m| key(m)));
    screens
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let name = match places.get(i) {
                Some(place) => format!("{place} screen"),
                None => format!("Screen {}", i + 1),
            };
            let label = if m.is_primary { format!("{name} (main display)") } else { name };
            let k = key(m);
            let checked = chosen_key.as_deref() == Some(k.as_str());
            action(format!("display:{k}"), label, true, Some(checked))
        })
        .collect()
}

pub const EXPANDED_WIDTH_PRESETS: &[(&str, u32)] = &[
    ("Compact (460 px)", 460),
    ("Normal (520 px)", 520),
    ("Wide (620 px)", 620),
    ("Extra wide (720 px)", 720),
    ("Ultra wide (820 px)", 820),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingPopupPick {
    Action(usize),
    Submenu(usize),
    SubAction(usize, usize),
    Sub2Menu(usize, usize),
    Sub2Action(usize, usize, usize),
}

/// What the menu shows from the notch's state rather than the settings.
#[derive(Debug, Clone, Default)]
pub struct MenuExtras {
    /// The people offered as quiet-hours VIPs.
    pub quiet_people: Vec<String>,
    /// What notification access lacks, and whether it was refused (then it opens the settings).
    pub access_hint: Option<(String, bool)>,
}

/// Manages the notch context menu (native + in-scene fallback overlay).
pub struct NotchContextMenu {
    pub is_open: bool,
    /// Whether Weather offers "Use approximate location".
    pub location_supported: bool,
    /// Filled before `open`: what the menu shows from the notch's state.
    pub extras: MenuExtras,
    pub anchor_x: f64,
    pub anchor_y: f64,
    items: Vec<MenuItemSpec>,
    open_submenu_idx: Option<usize>,
    open_sub2_idx: Option<usize>,
    root_overlay: Option<NodeId>,
    main_panel: Option<NodeId>,
    sub_panel: Option<NodeId>,
    sub2_panel: Option<NodeId>,
    main_rect: Rect,
    sub_rect: Option<Rect>,
    sub2_rect: Option<Rect>,
    pending_picks: Arc<Mutex<Vec<PendingPopupPick>>>,
    pending_commands: Vec<MenuCommand>,
    /// Filled by the tools before `open`: each replaces the action of that id (Timer, AI button).
    pub replacements: Vec<(&'static str, MenuItemSpec)>,
}

impl Default for NotchContextMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl NotchContextMenu {
    pub fn new() -> Self {
        Self {
            is_open: false,
            location_supported: false,
            extras: MenuExtras::default(),
            anchor_x: 0.0,
            anchor_y: 0.0,
            items: Vec::new(),
            open_submenu_idx: None,
            open_sub2_idx: None,
            root_overlay: None,
            main_panel: None,
            sub_panel: None,
            sub2_panel: None,
            main_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            sub_rect: None,
            sub2_rect: None,
            pending_picks: Arc::new(Mutex::new(Vec::new())),
            pending_commands: Vec::new(),
            replacements: Vec::new(),
        }
    }

    pub fn take_commands(&mut self) -> Vec<MenuCommand> {
        std::mem::take(&mut self.pending_commands)
    }

    pub fn panel_nodes(&self) -> (Option<NodeId>, Option<NodeId>, Option<NodeId>) {
        (self.main_panel, self.sub_panel, self.sub2_panel)
    }

    /// Builds the full notch `MenuItemSpec` tree matching `NotchWindow*.cs`.
    pub fn build_items(
        settings: &AppSettings,
        monitors: &[ScreenMonitorInfo],
        popups_muted: bool,
        timer_running: bool,
        location_supported: bool,
    ) -> Vec<MenuItemSpec> {
        Self::build_items_with(
            settings,
            monitors,
            popups_muted,
            timer_running,
            location_supported,
            &MenuExtras::default(),
        )
    }

    /// [`Self::build_items`] with what the notch knows: VIP people and the access hint.
    pub fn build_items_with(
        settings: &AppSettings,
        monitors: &[ScreenMonitorInfo],
        popups_muted: bool,
        timer_running: bool,
        location_supported: bool,
        extras: &MenuExtras,
    ) -> Vec<MenuItemSpec> {
        let mut items = vec![
            MenuItemSpec::Action {
                id: "timer".into(),
                label: if timer_running {
                    "Pause timer".into()
                } else {
                    "Start timer".into()
                },
                enabled: true,
                checked: None,
            },
            MenuItemSpec::Action {
                id: "sleep_timer".into(),
                label: "Sleep timer…".into(),
                enabled: true,
                checked: None,
            },
            MenuItemSpec::Separator,
            // Beam text › Beam copied text…, and whether beamed text goes to the clipboard (`FillBeamTextMenu`).
            MenuItemSpec::Submenu {
                label: "Beam text".into(),
                enabled: settings.beam,
                items: vec![
                    action("beam_text".into(), "Beam copied text…", settings.beam_text, None),
                    action(
                        "beam_text_receive".into(),
                        "Beamed text goes to the clipboard",
                        true,
                        Some(settings.beam_text),
                    ),
                ],
            },
            MenuItemSpec::Action {
                id: "beam_receive_code".into(),
                label: "Receive with copied code".into(),
                enabled: settings.beam,
                checked: None,
            },
            MenuItemSpec::Action {
                id: "beam_receive_phone".into(),
                label: "Receive from phone…".into(),
                enabled: settings.beam,
                checked: None,
            },
            MenuItemSpec::Separator,
            MenuItemSpec::Action {
                id: "mute_popups".into(),
                label: "Mute pop-outs".into(),
                enabled: true,
                checked: Some(popups_muted),
            },
            MenuItemSpec::Separator,
            MenuItemSpec::Action {
                id: "hub_friends".into(),
                label: "Friends and chat…".into(),
                enabled: true,
                checked: None,
            },
            MenuItemSpec::Action {
                id: "hub_network".into(),
                label: "Wi-Fi and speed test…".into(),
                enabled: true,
                checked: None,
            },
            MenuItemSpec::Action {
                id: "hub_settings".into(),
                label: "Settings…".into(),
                enabled: true,
                checked: None,
            },
            MenuItemSpec::Submenu {
                label: "Customize".into(),
                enabled: true,
                items: vec![
                    MenuItemSpec::Action {
                        id: "custom_start".into(),
                        label: "Start page…".into(),
                        enabled: true,
                        checked: None,
                    },
                    MenuItemSpec::Separator,
                    MenuItemSpec::Submenu {
                        label: "Messages".into(),
                        enabled: true,
                        items: messages_items(settings, extras.access_hint.as_ref()),
                    },
                    MenuItemSpec::Submenu {
                        label: "Quiet hours".into(),
                        enabled: true,
                        items: quiet_items(settings, &extras.quiet_people),
                    },
                    MenuItemSpec::Submenu {
                        label: "Weather".into(),
                        enabled: true,
                        items: weather_items(settings, location_supported),
                    },
                    // Presets, the chosen app, Choose app… and Off (`FillAiMenu`).
                    super::ai_launcher::ai_menu(settings),
                    MenuItemSpec::Submenu {
                        label: "Collapsed size".into(),
                        enabled: true,
                        items: size_items("collapsed", settings.collapsed_scale),
                    },
                    MenuItemSpec::Submenu {
                        label: "Expanded size".into(),
                        enabled: true,
                        items: size_items("expanded", settings.expanded_scale),
                    },
                    MenuItemSpec::Submenu {
                        label: "Expanded width".into(),
                        enabled: true,
                        items: {
                            let cur_w = AppSettings::clamp_expanded_width(settings.expanded_width);
                            EXPANDED_WIDTH_PRESETS
                                .iter()
                                .map(|(label, w)| MenuItemSpec::Action {
                                    id: format!("expanded_width_{w}"),
                                    label: (*label).into(),
                                    enabled: true,
                                    checked: Some((cur_w - *w as f64).abs() < 5.0),
                                })
                                .collect()
                        },
                    },
                    // The levels, while Bouncy motion (a switch in Settings) is on.
                    MenuItemSpec::Submenu {
                        label: "Bounce".into(),
                        enabled: settings.bounce,
                        items: BOUNCE_LEVELS
                            .iter()
                            .map(|(name, level)| MenuItemSpec::Action {
                                id: format!("bounce:{name}"),
                                label: (*name).into(),
                                enabled: true,
                                checked: Some((settings.bounce_level - level).abs() < 0.01),
                            })
                            .collect(),
                    },
                ],
            },
        ];

        // With more than one display, one entry each to move the notch there.
        let screens = screen_entries(monitors, settings.monitor.as_deref());
        if !screens.is_empty() {
            items.push(MenuItemSpec::Separator);
            items.extend(screens);
        }

        items.push(MenuItemSpec::Separator);
        items.push(MenuItemSpec::Action {
            id: "quit".into(),
            label: "Quit Holm".into(),
            enabled: true,
            checked: None,
        });
        items
    }

    pub fn parse_command(id: &str) -> Option<MenuCommand> {
        match id {
            "timer" => Some(MenuCommand::ToggleTimer),
            "sleep_timer" => Some(MenuCommand::OpenSleepTimer),
            "sleep_15" => Some(MenuCommand::SetSleepMinutes(15)),
            "sleep_30" => Some(MenuCommand::SetSleepMinutes(30)),
            "sleep_60" => Some(MenuCommand::SetSleepMinutes(60)),
            "sleep_off" => Some(MenuCommand::CancelSleep),
            "sleep_moon" => Some(MenuCommand::ToggleSleepMoon),
            "verity_feed" => Some(MenuCommand::VerityFeed),
            "verity_pet" => Some(MenuCommand::VerityPet),
            "beam_text" => Some(MenuCommand::BeamClipboardText),
            "beam_text_receive" => Some(MenuCommand::ToggleBeamTextReceive),
            "beam_receive_code" => Some(MenuCommand::BeamReceiveCopiedCode),
            "beam_receive_phone" => Some(MenuCommand::BeamReceivePhone),
            "mute_popups" => Some(MenuCommand::ToggleMutePopups),
            "hub_friends" => Some(MenuCommand::OpenHubPage("friends".into())),
            "hub_network" => Some(MenuCommand::OpenHubPage("network".into())),
            "hub_settings" => Some(MenuCommand::OpenHubPage("settings".into())),
            "custom_start" => Some(MenuCommand::OpenHubPage("start".into())),
            "custom_messages" => Some(MenuCommand::OpenHubPage("messages".into())),
            "custom_quiet" => Some(MenuCommand::OpenHubPage("quiet".into())),
            "custom_weather" => Some(MenuCommand::OpenHubPage("weather".into())),
            "custom_ai" => Some(MenuCommand::ToggleAiButton),
            "collapsed_small" => Some(MenuCommand::SetCollapsedSize("Small".into())),
            "collapsed_medium" => Some(MenuCommand::SetCollapsedSize("Medium".into())),
            "collapsed_large" => Some(MenuCommand::SetCollapsedSize("Large".into())),
            "expanded_compact" => Some(MenuCommand::SetExpandedSize("Compact".into())),
            "expanded_standard" => Some(MenuCommand::SetExpandedSize("Standard".into())),
            "expanded_wide" => Some(MenuCommand::SetExpandedSize("Wide".into())),
            "expanded_width_460" => Some(MenuCommand::SetExpandedWidth(460)),
            "expanded_width_520" => Some(MenuCommand::SetExpandedWidth(520)),
            "expanded_width_620" => Some(MenuCommand::SetExpandedWidth(620)),
            "expanded_width_720" => Some(MenuCommand::SetExpandedWidth(720)),
            "expanded_width_820" => Some(MenuCommand::SetExpandedWidth(820)),
            "custom_bounce" => Some(MenuCommand::ToggleBounce),
            "quit" => Some(MenuCommand::Quit),
            "msg_all" => Some(MenuCommand::ToggleMessages),
            "msg_access" => Some(MenuCommand::OpenNotificationAccess),
            "quiet_on" => Some(MenuCommand::ToggleQuietHours),
            "weather_on" => Some(MenuCommand::ToggleWeather),
            "weather_place" => Some(MenuCommand::ChooseWeatherPlace),
            "weather_auto" => Some(MenuCommand::UseApproximateLocation),
            "bt_settings" => Some(MenuCommand::BluetoothSettings),
            other => {
                if let Some(pick) = super::timer::TimerMenuPick::parse(other) {
                    return Some(MenuCommand::Timer(pick));
                }
                if let Some(pick) = super::ai_launcher::AiMenuPick::parse(other) {
                    return Some(MenuCommand::Ai(pick));
                }
                let (kind, value) = other.split_once(':')?;
                let value = value.to_string();
                match kind {
                    "display" => Some(MenuCommand::SelectDisplay(value)),
                    "collapsed_size" => Some(MenuCommand::SetCollapsedSize(value)),
                    "expanded_size" => Some(MenuCommand::SetExpandedSize(value)),
                    "bounce" => Some(MenuCommand::SetBounceLevel(value)),
                    "msg_app" => Some(MenuCommand::ToggleMessengerApp(value)),
                    "quiet_from" => Some(MenuCommand::SetQuietFrom(value)),
                    "quiet_until" => Some(MenuCommand::SetQuietUntil(value)),
                    "quiet_vip" => Some(MenuCommand::ToggleQuietVip(value)),
                    "bt_radio" => Some(MenuCommand::BluetoothRadio(value == "on")),
                    "bt_device" => Some(MenuCommand::BluetoothDevice(value)),
                    "output" => Some(MenuCommand::SelectOutput(value)),
                    _ => None,
                }
            }
        }
    }

    /// Opens the context menu at `(x, y)` inside the overlay surface.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        scene: &mut Scene,
        session: &mut Option<&mut dyn HostSession>,
        overlay_root: NodeId,
        look: &Look,
        x: f64,
        y: f64,
        window_w: f64,
        settings: &AppSettings,
        monitors: &[ScreenMonitorInfo],
        popups_muted: bool,
        timer_running: bool,
    ) {
        let mut items = Self::build_items_with(
            settings,
            monitors,
            popups_muted,
            timer_running,
            self.location_supported,
            &std::mem::take(&mut self.extras),
        );
        for (id, with) in std::mem::take(&mut self.replacements) {
            replace_action(&mut items, id, with);
        }
        self.open_custom_items(scene, session, overlay_root, look, x, y, window_w, items);
    }

    /// Opens the Sleep timer duration choices (`15 min`, `30 min`, `1 hour`, and `Off` if running).
    #[allow(clippy::too_many_arguments)]
    pub fn open_sleep_menu(
        &mut self,
        scene: &mut Scene,
        session: &mut Option<&mut dyn HostSession>,
        overlay_root: NodeId,
        look: &Look,
        x: f64,
        y: f64,
        window_w: f64,
        sleep_running: bool,
        active_minutes: Option<u32>,
        remaining_short: Option<&str>,
        moon_button: bool,
    ) {
        let mut items = vec![
            MenuItemSpec::Action {
                id: "sleep_15".into(),
                label: "15 minutes".into(),
                enabled: true,
                checked: Some(sleep_running && active_minutes == Some(15)),
            },
            MenuItemSpec::Action {
                id: "sleep_30".into(),
                label: "30 minutes".into(),
                enabled: true,
                checked: Some(sleep_running && active_minutes == Some(30)),
            },
            MenuItemSpec::Action {
                id: "sleep_60".into(),
                label: "1 hour".into(),
                enabled: true,
                checked: Some(sleep_running && active_minutes == Some(60)),
            },
        ];
        if sleep_running {
            let label = match remaining_short {
                Some(rem) if !rem.is_empty() => format!("Off ({rem} left)"),
                _ => "Off".to_string(),
            };
            items.push(MenuItemSpec::Action {
                id: "sleep_off".into(),
                label,
                enabled: true,
                checked: None,
            });
        }
        items.push(MenuItemSpec::Separator);
        items.push(MenuItemSpec::Action {
            id: "sleep_moon".into(),
            label: "Moon button in the player".into(),
            enabled: true,
            checked: Some(moon_button),
        });
        self.open_custom_items(scene, session, overlay_root, look, x, y, window_w, items);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_custom_items(
        &mut self,
        scene: &mut Scene,
        session: &mut Option<&mut dyn HostSession>,
        overlay_root: NodeId,
        look: &Look,
        x: f64,
        y: f64,
        window_w: f64,
        items: Vec<MenuItemSpec>,
    ) {
        self.items = items;
        self.anchor_x = x;
        self.anchor_y = y;
        self.open_submenu_idx = None;
        self.open_sub2_idx = None;

        let native_shown = session
            .as_deref_mut()
            .map(|s| s.show_context_menu(SurfaceRole::OverlayNotch, x, y, &self.items))
            .unwrap_or(false);

        if native_shown {
            self.is_open = false;
            self.hide_in_scene(scene);
            return;
        }

        self.is_open = true;
        self.rebuild_in_scene(scene, overlay_root, look, window_w);
    }

    pub fn close(&mut self, scene: &mut Scene) {
        self.is_open = false;
        self.open_submenu_idx = None;
        self.open_sub2_idx = None;
        self.hide_in_scene(scene);
    }

    /// Returns popup rects in logical overlay space for `NotchShape::update_hit_region`.
    pub fn popup_rects(&self) -> Vec<Rect> {
        if !self.is_open {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.main_rect.width > 0.0 && self.main_rect.height > 0.0 {
            out.push(self.main_rect);
        }
        if let Some(sub) = self.sub_rect
            && sub.width > 0.0
            && sub.height > 0.0
        {
            out.push(sub);
        }
        if let Some(sub2) = self.sub2_rect
            && sub2.width > 0.0
            && sub2.height > 0.0
        {
            out.push(sub2);
        }
        out
    }

    /// Bottom Y coordinate of any open in-scene popup menu for `NeededWindowHeight`.
    pub fn popup_bottom(&self) -> Option<f64> {
        if !self.is_open {
            return None;
        }
        let main_b = (self.main_rect.y + self.main_rect.height) as f64;
        let sub_b = self
            .sub_rect
            .map(|r| (r.y + r.height) as f64)
            .unwrap_or(0.0);
        let sub2_b = self
            .sub2_rect
            .map(|r| (r.y + r.height) as f64)
            .unwrap_or(0.0);
        Some(main_b.max(sub_b).max(sub2_b))
    }

    pub fn drain_in_scene_picks(
        &mut self,
        scene: &mut Scene,
        overlay_root: NodeId,
        look: &Look,
        window_w: f64,
    ) -> bool {
        let picks: Vec<PendingPopupPick> = {
            let mut guard = self.pending_picks.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *guard)
        };
        if picks.is_empty() {
            return false;
        }
        let mut changed = false;
        for pick in picks {
            match pick {
                PendingPopupPick::Action(idx) => {
                    if let Some(MenuItemSpec::Action { id, .. }) = self.items.get(idx)
                        && let Some(cmd) = Self::parse_command(id)
                    {
                        self.pending_commands.push(cmd);
                    }
                    self.close(scene);
                    changed = true;
                }
                PendingPopupPick::Submenu(idx) => {
                    if self.open_submenu_idx == Some(idx) {
                        self.open_submenu_idx = None;
                    } else {
                        self.open_submenu_idx = Some(idx);
                    }
                    self.open_sub2_idx = None;
                    self.rebuild_in_scene(scene, overlay_root, look, window_w);
                    changed = true;
                }
                PendingPopupPick::SubAction(parent_idx, child_idx) => {
                    if let Some(MenuItemSpec::Submenu { items, .. }) = self.items.get(parent_idx)
                        && let Some(MenuItemSpec::Action { id, .. }) = items.get(child_idx)
                        && let Some(cmd) = Self::parse_command(id)
                    {
                        self.pending_commands.push(cmd);
                    }
                    self.close(scene);
                    changed = true;
                }
                PendingPopupPick::Sub2Menu(parent_idx, child_idx) => {
                    self.open_submenu_idx = Some(parent_idx);
                    if self.open_sub2_idx == Some(child_idx) {
                        self.open_sub2_idx = None;
                    } else {
                        self.open_sub2_idx = Some(child_idx);
                    }
                    self.rebuild_in_scene(scene, overlay_root, look, window_w);
                    changed = true;
                }
                PendingPopupPick::Sub2Action(parent_idx, child_idx, grandchild_idx) => {
                    if let Some(MenuItemSpec::Submenu { items, .. }) = self.items.get(parent_idx)
                        && let Some(MenuItemSpec::Submenu { items: sub2, .. }) = items.get(child_idx)
                        && let Some(MenuItemSpec::Action { id, .. }) = sub2.get(grandchild_idx)
                        && let Some(cmd) = Self::parse_command(id)
                    {
                        self.pending_commands.push(cmd);
                    }
                    self.close(scene);
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn on_native_selected(&mut self, id: &str) {
        if let Some(cmd) = Self::parse_command(id) {
            self.pending_commands.push(cmd);
        }
        self.is_open = false;
    }

    pub fn contains_point(&self, x: f32, y: f32) -> bool {
        if !self.is_open {
            return false;
        }
        self.popup_rects().iter().any(|r| {
            x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
        })
    }

    fn hide_in_scene(&mut self, scene: &mut Scene) {
        if let Some(root) = self.root_overlay {
            scene.set_visible(root, false);
        }
        self.main_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
        self.sub_rect = None;
        self.sub2_rect = None;
    }

    fn ensure_overlay_nodes(
        &mut self,
        scene: &mut Scene,
        overlay_root: NodeId,
        look: &Look,
    ) -> (NodeId, NodeId, NodeId, NodeId) {
        if let (Some(r), Some(m), Some(s), Some(s2)) = (
            self.root_overlay,
            self.main_panel,
            self.sub_panel,
            self.sub2_panel,
        ) {
            return (r, m, s, s2);
        }
        let hub = HubTheme::from_look(look.clone());

        let root = scene.add_node(
            overlay_root,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        let panel_kind = |hub: &HubTheme| NodeKind::Container {
            bg: Some(hub.card.clone()),
            border: Some(BorderStyle {
                brush: Brush::Solid(hub.edge),
                width: 1.0,
            }),
            radii: [10.0; 4],
            shadow: Some(BoxShadow {
                offset: [0.0, 6.0],
                blur_radius: 16.0,
                spread: 0.0,
                color: Color32(0x4400_0000),
            }),
        };

        let main = scene.add_node(
            root,
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(2.0),
                },
                ..Default::default()
            },
            panel_kind(&hub),
        );

        let sub = scene.add_node(
            root,
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(2.0),
                },
                display: Display::None,
                ..Default::default()
            },
            panel_kind(&hub),
        );

        let sub2 = scene.add_node(
            root,
            Style {
                position: Position::Absolute,
                flex_direction: FlexDirection::Column,
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(2.0),
                },
                display: Display::None,
                ..Default::default()
            },
            panel_kind(&hub),
        );

        self.root_overlay = Some(root);
        self.main_panel = Some(main);
        self.sub_panel = Some(sub);
        self.sub2_panel = Some(sub2);
        (root, main, sub, sub2)
    }

    fn rebuild_in_scene(
        &mut self,
        scene: &mut Scene,
        overlay_root: NodeId,
        look: &Look,
        window_w: f64,
    ) {
        let (root, main, sub, sub2) = self.ensure_overlay_nodes(scene, overlay_root, look);
        let hub = HubTheme::from_look(look.clone());

        scene.set_visible(root, true);
        clear_children(scene, main);
        clear_children(scene, sub);
        clear_children(scene, sub2);

        let panel_w = 216.0_f32;
        let est_h = Self::estimate_panel_height(&self.items);
        let left = (self.anchor_x as f32).clamp(6.0, (window_w as f32 - panel_w - 6.0).max(6.0));
        let top = (self.anchor_y as f32).max(6.0);
        self.main_rect = Rect::new(left, top, panel_w, est_h);

        scene.set_style(
            main,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(left),
                    top: length(top),
                    right: auto(),
                    bottom: auto(),
                },
                size: Size {
                    width: length(panel_w),
                    height: auto(),
                },
                flex_direction: FlexDirection::Column,
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(6.0),
                    bottom: length(6.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(2.0),
                },
                ..Default::default()
            },
        );

        let add_row = |scene: &mut Scene,
                       parent: NodeId,
                       w: f32,
                       label: String,
                       on_click: Option<Arc<dyn Fn() + Send + Sync>>| {
            let btn = NotchButton::pill(look, label, None);
            btn.set_on_click(on_click);
            let id = scene.add_node(
                parent,
                Style {
                    size: Size {
                        width: length(w - 12.0),
                        height: length(24.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(btn.clone())),
            );
            wire_notch_button(scene, id, &btn);
        };

        for (idx, item) in self.items.iter().enumerate() {
            match item {
                MenuItemSpec::Separator => {
                    let _ = scene.add_node(
                        main,
                        Style {
                            size: Size {
                                width: length(panel_w - 16.0),
                                height: length(1.0),
                            },
                            margin: taffy::Rect {
                                left: length(2.0),
                                right: length(2.0),
                                top: length(2.0),
                                bottom: length(2.0),
                            },
                            ..Default::default()
                        },
                        NodeKind::Container {
                            bg: Some(Brush::Solid(hub.line)),
                            border: None,
                            radii: [0.0; 4],
                            shadow: None,
                        },
                    );
                }
                MenuItemSpec::Action {
                    label,
                    enabled,
                    checked,
                    ..
                } => {
                    let display = if checked == &Some(true) {
                        format!("\u{E73E}  {label}")
                    } else {
                        format!("    {label}")
                    };
                    let picks = Arc::clone(&self.pending_picks);
                    let cb = if *enabled {
                        Some(Arc::new(move || {
                            picks
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .push(PendingPopupPick::Action(idx));
                        }) as Arc<dyn Fn() + Send + Sync>)
                    } else {
                        None
                    };
                    add_row(scene, main, panel_w, display, cb);
                }
                MenuItemSpec::Submenu { label, enabled, .. } => {
                    let picks = Arc::clone(&self.pending_picks);
                    let cb = if *enabled {
                        Some(Arc::new(move || {
                            picks
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .push(PendingPopupPick::Submenu(idx));
                        }) as Arc<dyn Fn() + Send + Sync>)
                    } else {
                        None
                    };
                    add_row(scene, main, panel_w, format!("    {label}  \u{E76C}"), cb);
                }
            }
        }

        if let Some(sub_idx) = self.open_submenu_idx
            && let Some(MenuItemSpec::Submenu { items, .. }) = self.items.get(sub_idx)
        {
            let sub_w = 188.0_f32;
            let sub_h = Self::estimate_panel_height(items);
            let sub_left = if left + panel_w + sub_w + 8.0 <= window_w as f32 {
                left + panel_w + 4.0
            } else {
                (left - sub_w - 4.0).max(6.0)
            };
            let sub_top = top + (sub_idx as f32 * 22.0);
            self.sub_rect = Some(Rect::new(sub_left, sub_top, sub_w, sub_h));
            scene.set_visible(sub, true);
            scene.set_style(
                sub,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(sub_left),
                        top: length(sub_top),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(sub_w),
                        height: auto(),
                    },
                    flex_direction: FlexDirection::Column,
                    padding: taffy::Rect {
                        left: length(6.0),
                        right: length(6.0),
                        top: length(6.0),
                        bottom: length(6.0),
                    },
                    gap: Size {
                        width: length(0.0),
                        height: length(2.0),
                    },
                    ..Default::default()
                },
            );

            for (c_idx, item) in items.iter().enumerate() {
                match item {
                    MenuItemSpec::Separator => {
                        let _ = scene.add_node(
                            sub,
                            Style {
                                size: Size {
                                    width: length(sub_w - 16.0),
                                    height: length(1.0),
                                },
                                ..Default::default()
                            },
                            NodeKind::Container {
                                bg: Some(Brush::Solid(hub.line)),
                                border: None,
                                radii: [0.0; 4],
                                shadow: None,
                            },
                        );
                    }
                    MenuItemSpec::Action {
                        label,
                        enabled,
                        checked,
                        ..
                    } => {
                        let display = if checked == &Some(true) {
                            format!("\u{E73E}  {label}")
                        } else {
                            format!("    {label}")
                        };
                        let picks = Arc::clone(&self.pending_picks);
                        let cb = if *enabled {
                            Some(Arc::new(move || {
                                picks
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .push(PendingPopupPick::SubAction(sub_idx, c_idx));
                            }) as Arc<dyn Fn() + Send + Sync>)
                        } else {
                            None
                        };
                        add_row(scene, sub, sub_w, display, cb);
                    }
                    MenuItemSpec::Submenu { label, enabled, .. } => {
                        let picks = Arc::clone(&self.pending_picks);
                        let cb = if *enabled {
                            Some(Arc::new(move || {
                                picks
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .push(PendingPopupPick::Sub2Menu(sub_idx, c_idx));
                            }) as Arc<dyn Fn() + Send + Sync>)
                        } else {
                            None
                        };
                        add_row(scene, sub, sub_w, format!("    {label}  \u{E76C}"), cb);
                    }
                }
            }

            if let Some(c2_idx) = self.open_sub2_idx
                && let Some(MenuItemSpec::Submenu {
                    items: sub2_items, ..
                }) = items.get(c2_idx)
            {
                let sub2_w = 156.0_f32;
                let sub2_h = Self::estimate_panel_height(sub2_items);
                let sub2_left = if sub_left + sub_w + sub2_w + 8.0 <= window_w as f32 {
                    sub_left + sub_w + 4.0
                } else {
                    (sub_left - sub2_w - 4.0).max(6.0)
                };
                let sub2_top = sub_top + (c2_idx as f32 * 22.0);
                self.sub2_rect = Some(Rect::new(sub2_left, sub2_top, sub2_w, sub2_h));
                scene.set_visible(sub2, true);
                scene.set_style(
                    sub2,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(sub2_left),
                            top: length(sub2_top),
                            right: auto(),
                            bottom: auto(),
                        },
                        size: Size {
                            width: length(sub2_w),
                            height: auto(),
                        },
                        flex_direction: FlexDirection::Column,
                        padding: taffy::Rect {
                            left: length(6.0),
                            right: length(6.0),
                            top: length(6.0),
                            bottom: length(6.0),
                        },
                        gap: Size {
                            width: length(0.0),
                            height: length(2.0),
                        },
                        ..Default::default()
                    },
                );

                for (gc_idx, gc_item) in sub2_items.iter().enumerate() {
                    match gc_item {
                        MenuItemSpec::Separator => {
                            let _ = scene.add_node(
                                sub2,
                                Style {
                                    size: Size {
                                        width: length(sub2_w - 16.0),
                                        height: length(1.0),
                                    },
                                    ..Default::default()
                                },
                                NodeKind::Container {
                                    bg: Some(Brush::Solid(hub.line)),
                                    border: None,
                                    radii: [0.0; 4],
                                    shadow: None,
                                },
                            );
                        }
                        MenuItemSpec::Action {
                            label,
                            enabled,
                            checked,
                            ..
                        } => {
                            let display = if checked == &Some(true) {
                                format!("\u{E73E}  {label}")
                            } else {
                                format!("    {label}")
                            };
                            let picks = Arc::clone(&self.pending_picks);
                            let cb = if *enabled {
                                Some(Arc::new(move || {
                                    picks.lock().unwrap_or_else(|p| p.into_inner()).push(
                                        PendingPopupPick::Sub2Action(sub_idx, c2_idx, gc_idx),
                                    );
                                }) as Arc<dyn Fn() + Send + Sync>)
                            } else {
                                None
                            };
                            add_row(scene, sub2, sub2_w, display, cb);
                        }
                        MenuItemSpec::Submenu { label, .. } => {
                            add_row(scene, sub2, sub2_w, format!("    {label}"), None);
                        }
                    }
                }
            } else {
                scene.set_visible(sub2, false);
                self.sub2_rect = None;
            }
        } else {
            scene.set_visible(sub, false);
            scene.set_visible(sub2, false);
            self.sub_rect = None;
            self.sub2_rect = None;
        }
    }

    fn estimate_panel_height(items: &[MenuItemSpec]) -> f32 {
        let rows: f32 = items
            .iter()
            .map(|it| match it {
                MenuItemSpec::Separator => 5.0,
                _ => 26.0,
            })
            .sum();
        rows + 14.0
    }
}

/// Puts `with` in place of the action `id`, wherever it is in the tree.
fn replace_action(items: &mut [MenuItemSpec], id: &str, with: MenuItemSpec) -> bool {
    for item in items.iter_mut() {
        match item {
            MenuItemSpec::Action { id: own, .. } if own == id => {
                *item = with;
                return true;
            }
            MenuItemSpec::Submenu { items, .. } => {
                if replace_action(items, id, with.clone()) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::headless::HeadlessHostDriver;
    use crate::host::HostEventLoopDriver;
    use holm_platform::HitRect;

    #[test]
    fn quiet_menu_offers_recent_people_and_messages_menu_the_access_hint() {
        let now = jiff::Timestamp::now();
        let msg = |title: &str, secs: i64, count_only: bool| holm_core::notify::ChatMessage {
            id: 1,
            app: "slack".into(),
            title: title.into(),
            text: String::new(),
            time: now - jiff::SignedDuration::from_secs(secs),
            count_only,
            count: 1,
            site: None,
        };
        let messages = [msg("Bob", 5, false), msg("Slack", 1, true), msg("Alice", 1, false)];
        let vips = vec!["who:Carol".to_string(), "app:slack".to_string()];
        let people = quiet_people(&messages, &vips);
        assert_eq!(people, ["Alice", "Bob", "Carol"]);

        let settings = AppSettings { quiet_vips: vips, ..Default::default() };
        let items = quiet_items(&settings, &people);
        let checked = |id: &str| {
            items.iter().find_map(|i| match i {
                MenuItemSpec::Action { id: got, checked, .. } if got == id => *checked,
                _ => None,
            })
        };
        assert_eq!(checked("quiet_vip:who:Carol"), Some(true));
        assert_eq!(checked("quiet_vip:who:Alice"), Some(false));
        assert_eq!(checked("quiet_vip:app:slack"), Some(true));

        let hint = ("Turn on notification access".to_string(), true);
        let items = messages_items(&AppSettings::default(), Some(&hint));
        assert!(matches!(items.last(), Some(MenuItemSpec::Action { id, enabled: true, .. }) if id == "msg_access"));
        assert_eq!(NotchContextMenu::parse_command("msg_access"), Some(MenuCommand::OpenNotificationAccess));
        let off = AppSettings { messages: false, ..Default::default() };
        assert!(!messages_items(&off, Some(&hint)).iter().any(|i| matches!(i, MenuItemSpec::Action { id, .. } if id == "msg_access")));
    }

    #[test]
    fn context_menu_builds_customize_and_display_submenu_and_handles_linux_fallback() {
        let settings = AppSettings {
            ai_usage: true,
            collapsed_scale: 1.15,
            ..Default::default()
        };
        let look = Look::from_settings(&settings);
        let monitors = vec![
            ScreenMonitorInfo {
                id: "m1".into(),
                name: "Primary".into(),
                bounds_px: HitRect::new(0, 0, 1920, 1080),
                work_area_px: HitRect::new(0, 0, 1920, 1040),
                scale: 1.0,
                is_primary: true,
            },
            ScreenMonitorInfo {
                id: "m2".into(),
                name: "Side".into(),
                bounds_px: HitRect::new(1920, 0, 1920, 1080),
                work_area_px: HitRect::new(1920, 0, 1920, 1080),
                scale: 1.0,
                is_primary: false,
            },
        ];

        let items = NotchContextMenu::build_items(&settings, &monitors, true, false, false);
        assert!(items
            .iter()
            .any(|i| matches!(i, MenuItemSpec::Submenu { label, .. } if label == "Customize")));
        // The displays, left to right, each an entry of its own (`ListScreens`).
        let screens: Vec<(&str, &str, Option<bool>)> = items
            .iter()
            .filter_map(|i| match i {
                MenuItemSpec::Action { id, label, checked, .. } if id.starts_with("display:") => {
                    Some((id.as_str(), label.as_str(), *checked))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            screens,
            [
                ("display:Primary", "Left screen (main display)", Some(true)),
                ("display:Side", "Right screen", Some(false)),
            ]
        );
        let one = NotchContextMenu::build_items(&settings, &monitors[..1], true, false, false);
        assert!(!one.iter().any(
            |i| matches!(i, MenuItemSpec::Action { id, .. } if id.starts_with("display:"))
        ));

        // Native session returns true on HeadlessSession by default
        let mut driver = HeadlessHostDriver::default();
        let mut scene = Scene::new();
        let root = scene.add_node(
            scene.root,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let mut menu = NotchContextMenu::new();
        let mut sess_opt: Option<&mut dyn HostSession> = Some(driver.session_mut());
        menu.open(
            &mut scene,
            &mut sess_opt,
            root,
            &look,
            100.0,
            24.0,
            560.0,
            &settings,
            &monitors,
            false,
            false,
        );
        assert!(!menu.is_open);
        assert!(driver.session_concrete_mut().last_menu().is_some());

        // Passing None simulates Wayland/X11 returning false -> in-scene overlay opens
        let mut no_sess: Option<&mut dyn HostSession> = None;
        menu.open(
            &mut scene,
            &mut no_sess,
            root,
            &look,
            100.0,
            24.0,
            560.0,
            &settings,
            &monitors,
            false,
            false,
        );
        assert!(menu.is_open);
        assert_eq!(menu.popup_rects().len(), 1);
        assert!(menu.popup_bottom().unwrap() > 100.0);
        assert_eq!(
            NotchContextMenu::parse_command("custom_bounce"),
            Some(MenuCommand::ToggleBounce)
        );
        assert_eq!(
            NotchContextMenu::parse_command("display:Side"),
            Some(MenuCommand::SelectDisplay("Side".into()))
        );
    }

    #[test]
    fn customize_choices_name_what_they_change() {
        let parse = NotchContextMenu::parse_command;
        assert_eq!(
            parse("expanded_size:Extra large"),
            Some(MenuCommand::SetExpandedSize("Extra large".into()))
        );
        assert!((size_scale("Extra large") - 1.3).abs() < 1e-9);
        assert!((size_scale("Small") - 0.85).abs() < 1e-9);
        assert!((size_scale("?") - 1.0).abs() < 1e-9);
        assert_eq!(parse("bounce:Lively"), Some(MenuCommand::SetBounceLevel("Lively".into())));
        assert_eq!(
            parse("quiet_vip:app:slack"),
            Some(MenuCommand::ToggleQuietVip("app:slack".into()))
        );
        assert!(matches!(parse("ai_off"), Some(MenuCommand::Ai(_))));
        assert_eq!(parse(""), None);

        let settings = AppSettings {
            beam: false,
            bounce: false,
            ..AppSettings::default()
        };
        let items = NotchContextMenu::build_items(&settings, &[], false, false, true);
        let receive = items.iter().find_map(|i| match i {
            MenuItemSpec::Action { id, enabled, .. } if id == "beam_receive_code" => Some(*enabled),
            _ => None,
        });
        assert_eq!(receive, Some(false));
        let MenuItemSpec::Submenu { items: custom, .. } = items
            .iter()
            .find(|i| matches!(i, MenuItemSpec::Submenu { label, .. } if label == "Customize"))
            .unwrap()
        else {
            unreachable!()
        };
        let bounce = custom.iter().find_map(|i| match i {
            MenuItemSpec::Submenu { label, enabled, .. } if label == "Bounce" => Some(*enabled),
            _ => None,
        });
        assert_eq!(bounce, Some(false));
    }

}

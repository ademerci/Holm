//! Hub shells for `ProfilePage` (`ProfileEditor` + `AccountHooks::build_account_page`),
//! `ActivityPage`, `ChatPage`, `AchievementsPage`, `AddFriendPage` (routed through
//! `SharingHooks::build_hub_social_page`), and real `NetworkPage` (`SpeedTest` + `NetworkInfo`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::system::network_info::{NetworkDetails, NetworkInfo};
use holm_core::system::speed_test::{NetworkLink, SpeedPhase, SpeedProgress, SpeedTest};
use holm_platform::{PlatformServices, UiDispatcher};
use holm_ui::display_list::{Brush, Color32};
use holm_ui::text::TextStyle;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, HubTheme, Look, NodeId, NodeKind, Scene, TextInputState,
    TextNodeData,
};
use taffy::prelude::*;

use crate::host::HostClipboard;
use crate::state::{AccountHooks, SharingHooks};
use crate::windows::notch::home::clear_children;
use crate::windows::settings::start_page::{add_caption, make_action_button};

pub const AVATAR_COLORS: &[u32] = &[
    0xFF0A_84FF,
    0xFF30_D158,
    0xFFFF_9F0A,
    0xFFFF_375F,
    0xFFBF_5AF2,
    0xFF5A_C8FA,
];

#[derive(Debug, Clone)]
pub enum ProfileEvent {
    NameChanged(String),
    StatusChanged(String),
    PickColor(String),
    RemovePicture,
    Submit,
}

pub struct ProfilePageController {
    pub root: NodeId,
    pub draft_name: String,
    pub draft_status: String,
    pub draft_color: String,
    pub draft_picture: Option<String>,
    pub orig_name: String,
    pub orig_status: String,
    pub orig_color: String,
    pub orig_picture: Option<String>,
    avatar_node: NodeId,
    avatar_text: NodeId,
    swatches_node: NodeId,
    remove_pic_btn: NodeId,
    events: Arc<Mutex<Vec<ProfileEvent>>>,
}

impl ProfilePageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
        account: &mut dyn AccountHooks,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;
        let orig_name = settings.profile_name.clone().unwrap_or_default();
        let orig_status = settings.profile_status.clone().unwrap_or_default();
        let orig_color = settings
            .profile_color
            .clone()
            .unwrap_or_else(|| "#0A84FF".to_string());
        let orig_picture = settings.profile_picture.clone();

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(14.0),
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

        let card = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(18.0),
                    top: length(18.0),
                    right: length(18.0),
                    bottom: length(18.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(14.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(10.0) as f32; 4],
                shadow: None,
            },
        );

        let top_row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(14.0),
                    height: length(0.0),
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

        let fill_color = holm_core::design::Designs::try_color(&orig_color).unwrap_or(0xFF0A_84FF);
        let initials = initials_of(if orig_name.is_empty() {
            "You"
        } else {
            &orig_name
        });
        let avatar_node = scene.add_node(
            top_row,
            Style {
                size: Size {
                    width: length(64.0),
                    height: length(64.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(fill_color))),
                border: None,
                radii: [32.0; 4],
                shadow: None,
            },
        );
        let avatar_text = scene.add_node(
            avatar_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                initials,
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 24.0,
                    weight: 600,
                    color: Look::ink_on_color(Color32(fill_color)),
                    ..TextStyle::default()
                },
            ))),
        );

        let fields = scene.add_node(
            top_row,
            Style {
                flex_direction: FlexDirection::Row,
                flex_grow: 1.0,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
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

        let ft = theme.field_tokens();
        let add_labeled_field = |sc: &mut Scene,
                                 label: &str,
                                 initial: &str,
                                 hint: &str,
                                 max_len: usize,
                                 on_change: Arc<dyn Fn(&str) + Send + Sync>,
                                 on_submit: Arc<dyn Fn() + Send + Sync>| {
            let col = sc.add_node(
                fields,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    gap: Size {
                        width: length(0.0),
                        height: length(4.0),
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
            sc.add_node(
                col,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            let box_n = sc.add_node(
                col,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: length(32.0),
                    },
                    padding: taffy::Rect {
                        left: length(ft.pad[0]),
                        top: length(ft.pad[1]),
                        right: length(ft.pad[0]),
                        bottom: length(ft.pad[1]),
                    },
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(ft.fill)),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(ft.border),
                        width: 1.0,
                    }),
                    radii: [ft.radius; 4],
                    shadow: None,
                },
            );
            let inp = sc.add_node(
                box_n,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::TextInput(TextInputState {
                    text: initial.to_string(),
                    placeholder: hint.to_string(),
                    multiline: false,
                    submit_on_enter: true,
                    max_length: Some(max_len),
                    style: TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: ft.font_size,
                        color: ft.fg,
                        ..TextStyle::default()
                    },
                    caret_color: Some(theme.accent),
                    selection_color: Some(ft.selection),
                    ..Default::default()
                }),
            );
            if let Some(n) = sc.nodes.get_mut(inp) {
                n.handlers.on_change = Some(Arc::new(move |_, txt| on_change(txt)));
                n.handlers.on_submit = Some(Arc::new(move |_, _| on_submit()));
            }
        };

        let ev_n = Arc::clone(&events);
        let ev_ns = Arc::clone(&events);
        add_labeled_field(
            scene,
            "Name",
            &orig_name,
            "Your name",
            32,
            Arc::new(move |t| {
                ev_n.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::NameChanged(t.to_string()));
            }),
            Arc::new(move || {
                ev_ns
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::Submit);
            }),
        );
        let ev_s = Arc::clone(&events);
        let ev_ss = Arc::clone(&events);
        add_labeled_field(
            scene,
            "Status",
            &orig_status,
            "e.g. 🎧 in focus, back at 3",
            120,
            Arc::new(move |t| {
                ev_s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::StatusChanged(t.to_string()));
            }),
            Arc::new(move || {
                ev_ss
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::Submit);
            }),
        );

        let swatch_row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let swatches_node = scene.add_node(
            swatch_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let ev_rm = Arc::clone(&events);
        let remove_pic_btn = make_action_button(
            scene,
            swatch_row,
            theme,
            "Remove picture",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_rm
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ProfileEvent::RemovePicture);
            }),
        );
        scene.set_visible(remove_pic_btn, orig_picture.is_some());

        // Account section below profile (M5b hook + clean fallback shell)
        let account_host = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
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
        account.build_account_page(scene, account_host);
        let hook_populated = scene
            .nodes
            .get(account_host)
            .is_some_and(|n| !n.children.is_empty());
        if !hook_populated {
            build_account_fallback_shell(scene, account_host, theme, settings, account.account_email());
        }

        let ctrl = Self {
            root,
            draft_name: orig_name.clone(),
            draft_status: orig_status.clone(),
            draft_color: orig_color.clone(),
            draft_picture: orig_picture.clone(),
            orig_name,
            orig_status,
            orig_color,
            orig_picture,
            avatar_node,
            avatar_text,
            swatches_node,
            remove_pic_btn,
            events,
        };
        ctrl.fill_swatches(scene, theme);
        ctrl
    }

    pub fn has_changes(&self) -> bool {
        self.draft_name.trim() != self.orig_name.trim()
            || self.draft_status.trim() != self.orig_status.trim()
            || !self.draft_color.eq_ignore_ascii_case(&self.orig_color)
            || self.draft_picture != self.orig_picture
    }

    pub fn apply_to(&mut self, settings: &mut AppSettings) {
        let name = self.draft_name.trim().to_string();
        let status = self.draft_status.trim().to_string();
        settings.profile_name = (!name.is_empty()).then_some(name.clone());
        settings.profile_status = (!status.is_empty()).then_some(status.clone());
        settings.profile_color = Some(self.draft_color.clone());
        settings.profile_picture = self.draft_picture.clone();
        self.orig_name = name;
        self.orig_status = status;
        self.orig_color = self.draft_color.clone();
        self.orig_picture = self.draft_picture.clone();
    }

    fn fill_swatches(&self, scene: &mut Scene, theme: &HubTheme) {
        clear_children(scene, self.swatches_node);
        for &c in AVATAR_COLORS {
            let hex = format!("#{:06X}", c & 0x00FF_FFFF);
            let on = self.draft_color.eq_ignore_ascii_case(&hex);
            let sw = scene.add_node(
                self.swatches_node,
                Style {
                    size: Size {
                        width: length(22.0),
                        height: length(22.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(c))),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(if on {
                            theme.look.ink
                        } else {
                            Color32::TRANSPARENT
                        }),
                        width: 2.0,
                    }),
                    radii: [11.0; 4],
                    shadow: None,
                },
            );
            let ev_c = Arc::clone(&self.events);
            if let Some(n) = scene.nodes.get_mut(sw) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_c.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ProfileEvent::PickColor(hex.clone()));
                }));
            }
        }
    }

    fn refresh_avatar(&self, scene: &mut Scene) {
        let c = holm_core::design::Designs::try_color(&self.draft_color).unwrap_or(0xFF0A_84FF);
        if let Some(n) = scene.nodes.get_mut(self.avatar_node)
            && let NodeKind::Container { ref mut bg, .. } = n.kind
        {
            *bg = Some(Brush::Solid(Color32(c)));
            scene.mark_dirty(self.avatar_node, DirtyFlags::PAINT);
        }
        let ini = initials_of(if self.draft_name.trim().is_empty() {
            "You"
        } else {
            &self.draft_name
        });
        scene.set_text(self.avatar_text, ini);
        scene.set_visible(self.remove_pic_btn, self.draft_picture.is_some());
    }

    /// Drains events; returns `(changed, submit_requested)`.
    pub fn drain_events(&mut self, scene: &mut Scene, theme: &HubTheme) -> (bool, bool) {
        let evs: Vec<ProfileEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        if evs.is_empty() {
            return (false, false);
        }
        let mut changed = false;
        let mut submit = false;
        for ev in evs {
            match ev {
                ProfileEvent::NameChanged(s) => {
                    self.draft_name = s;
                    self.refresh_avatar(scene);
                    changed = true;
                }
                ProfileEvent::StatusChanged(s) => {
                    self.draft_status = s;
                    changed = true;
                }
                ProfileEvent::PickColor(c) => {
                    self.draft_color = c;
                    self.refresh_avatar(scene);
                    self.fill_swatches(scene, theme);
                    changed = true;
                }
                ProfileEvent::RemovePicture => {
                    self.draft_picture = None;
                    self.refresh_avatar(scene);
                    changed = true;
                }
                ProfileEvent::Submit => {
                    submit = true;
                }
            }
        }
        (changed, submit)
    }
}

fn build_account_fallback_shell(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    settings: &AppSettings,
    email: Option<String>,
) {
    let look = &theme.look;
    let card_bg = if look.current.glass && look.current.is_dark() {
        Brush::Solid(theme.raised)
    } else {
        theme.card.clone()
    };
    let card = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            padding: taffy::Rect {
                left: length(18.0),
                top: length(18.0),
                right: length(18.0),
                bottom: length(18.0),
            },
            gap: Size {
                width: length(0.0),
                height: length(8.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(card_bg),
            border: None,
            radii: [theme.round(12.0) as f32; 4],
            shadow: None,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            "Holm Account",
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 15.0,
                weight: 600,
                color: look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    let msg = match email {
        Some(em) => format!("Signed in as {em}"),
        None if settings.account_hidden => "Sync your friends, chat keys and achievements across computers.".to_string(),
        None => "Sign in or create an account to back up friends, achievements and encrypted profile keys.".to_string(),
    };
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            msg,
            TextStyle {
                font_family: look.font_key().to_string(),
                font_size: 13.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

/// Builds one of the 4 social Hub pages (`activity`, `chat`, `achievements`, `add`),
/// delegating to `SharingHooks::build_hub_social_page` first and rendering a clean
/// `HubTheme` shell if `SharingHooks` returns `false`.
pub fn build_social_page(
    key: &str,
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    sharing: &mut dyn SharingHooks,
) {
    let host = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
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
    if sharing.build_hub_social_page(key, scene, host) {
        return;
    }

    let (glyph, title, desc) = match key {
        "activity" => (
            '\u{E716}',
            "No friends yet",
            "Add a friend with an invite code to see what they are listening to or working on.",
        ),
        "chat" => (
            '\u{E8BD}',
            "Sealed friend chat",
            "End-to-end encrypted messages, reactions, and GIFs with your friends live here.",
        ),
        "achievements" => (
            '\u{E734}',
            "Achievements",
            "Unlock milestones as you use timers, notes, color picker, and Beam.",
        ),
        "add" => (
            '\u{E8FA}',
            "Add a friend",
            "Share your HOLM-XXXX invite code or enter a friend's code to connect.",
        ),
        _ => ('\u{E716}', "Friends", ""),
    };

    let card = scene.add_node(
        host,
        Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            padding: taffy::Rect {
                left: length(28.0),
                top: length(36.0),
                right: length(28.0),
                bottom: length(36.0),
            },
            gap: Size {
                width: length(0.0),
                height: length(10.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(theme.card.clone()),
            border: None,
            radii: [theme.round(14.0) as f32; 4],
            shadow: None,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Icon {
            codepoint: glyph,
            size: 28.0,
            color: theme.dim,
        },
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            title,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 16.0,
                weight: 600,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    scene.add_node(
        card,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            desc,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 13.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
}

#[derive(Debug, Clone)]
enum NetworkEvent {
    ToggleSpeedTest,
    CopyRow(NodeId, String, String),
}

#[derive(Debug, Clone)]
enum SpeedTestMsg {
    Progress(SpeedProgress),
    Finished(Result<SpeedProgress, String>),
}

pub struct NetworkPageController {
    pub root: NodeId,
    pub running: bool,
    pub last_progress: Option<SpeedProgress>,
    pub copied_rows: Vec<(NodeId, String, f64)>,
    big_node: NodeId,
    phase_node: NodeId,
    ping_node: NodeId,
    down_node: NodeId,
    up_node: NodeId,
    via_node: NodeId,
    go_btn_label: NodeId,
    rows_node: NodeId,
    events: Arc<Mutex<Vec<NetworkEvent>>>,
    speed_msgs: Arc<Mutex<Vec<SpeedTestMsg>>>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl NetworkPageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        platform: &PlatformServices,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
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

        let test_card = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(18.0),
                    top: length(18.0),
                    right: length(18.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        let top = scene.add_node(
            test_card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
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
        let words = scene.add_node(
            top,
            Style {
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let num_row = scene.add_node(
            words,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FLEX_END,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
        let big_node = scene.add_node(
            num_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "–",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 40.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            num_row,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(7.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Mbps",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 14.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let phase_node = scene.add_node(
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
                "Measures ping, download and upload in about 15 seconds.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 12.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let ev_go = Arc::clone(&events);
        let go_btn = make_action_button(
            scene,
            top,
            theme,
            "Start",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_go
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(NetworkEvent::ToggleSpeedTest);
            }),
        );
        let go_btn_label = scene
            .nodes
            .get(go_btn)
            .and_then(|n| n.children.first().copied())
            .unwrap_or(go_btn);

        let stats = scene.add_node(
            test_card,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(18.0),
                    right: length(0.0),
                    bottom: length(0.0),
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
        let ping_node = add_stat(scene, stats, theme, "Ping");
        let down_node = add_stat(scene, stats, theme, "Download");
        let up_node = add_stat(scene, stats, theme, "Upload");

        let via_node = scene.add_node(
            test_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(14.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Runs against Cloudflare's public speed test. Uses up to ~600 MB on a very fast line.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );

        scene.add_node(
            root,
            Style {
                size: Size {
                    width: length(1.0),
                    height: length(22.0),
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
        add_caption(scene, root, theme, "Connection");
        let rows_card = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(18.0),
                    top: length(6.0),
                    right: length(18.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );
        let rows_node = scene.add_node(
            rows_card,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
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
        scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Read from this computer. Click a value to copy it.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.0,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );

        let ctrl = Self {
            root,
            running: false,
            last_progress: None,
            copied_rows: Vec::new(),
            big_node,
            phase_node,
            ping_node,
            down_node,
            up_node,
            via_node,
            go_btn_label,
            rows_node,
            events,
            speed_msgs: Arc::new(Mutex::new(Vec::new())),
            cancel_flag: None,
        };
        let link = platform.connectivity.current_link().map(|l| NetworkLink {
            is_wifi: l.is_wifi,
            ssid: l.ssid,
            signal_bars: l.signal_bars,
            link_bits_per_second: l.link_bits_per_second,
            adapter_id: l.adapter_id,
        });
        ctrl.populate_details(scene, theme, link.as_ref(), None);
        ctrl
    }

    pub fn detach(&mut self) {
        if let Some(ref flag) = self.cancel_flag {
            flag.store(true, Ordering::Release);
        }
        self.running = false;
    }

    pub fn populate_details(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        link: Option<&NetworkLink>,
        details: Option<&NetworkDetails>,
    ) {
        let rows = NetworkInfo::rows(link, details);
        self.set_connection_rows(scene, theme, &rows);
    }

    pub fn set_connection_rows(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        rows: &[(String, String)],
    ) {
        clear_children(scene, self.rows_node);
        let look = &theme.look;
        if rows.is_empty() {
            scene.add_node(
                self.rows_node,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(10.0),
                        right: length(0.0),
                        bottom: length(10.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Not connected to a network.",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }
        for (i, (label, value)) in rows.iter().enumerate() {
            if i > 0 {
                scene.add_node(
                    self.rows_node,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(1.0),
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
            }
            let row = scene.add_node(
                self.rows_node,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(0.0),
                        top: length(9.0),
                        right: length(0.0),
                        bottom: length(9.0),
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
            let name_node = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(150.0),
                        height: auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    label.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            let val_node = scene.add_node(
                row,
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    value.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(name_node) {
                n.handlers.transparent_to_hit = true;
            }
            if let Some(n) = scene.nodes.get_mut(val_node) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_cp = Arc::clone(&self.events);
            let lbl = label.clone();
            let val = value.clone();
            if let Some(n) = scene.nodes.get_mut(row) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_cp
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(NetworkEvent::CopyRow(name_node, lbl.clone(), val.clone()));
                }));
            }
        }
    }

    pub fn show_progress(&self, scene: &mut Scene, p: Option<&SpeedProgress>, note: Option<&str>) {
        let ping_s = p
            .and_then(|x| x.ping_ms)
            .map(|v| format!("{} ms", SpeedTest::format_ping(v)))
            .unwrap_or_else(|| "–".to_string());
        let down_s = p
            .and_then(|x| {
                if x.phase != SpeedPhase::Download {
                    x.down_mbps
                } else {
                    None
                }
            })
            .map(|v| format!("{} Mbps", SpeedTest::format_mbps(v)))
            .unwrap_or_else(|| "–".to_string());
        let up_s = p
            .and_then(|x| {
                if x.phase == SpeedPhase::Done {
                    x.up_mbps
                } else {
                    None
                }
            })
            .map(|v| format!("{} Mbps", SpeedTest::format_mbps(v)))
            .unwrap_or_else(|| "–".to_string());
        scene.set_text(self.ping_node, ping_s);
        scene.set_text(self.down_node, down_s);
        scene.set_text(self.up_node, up_s);

        let big = p.and_then(|x| match x.phase {
            SpeedPhase::Download | SpeedPhase::Done => x.down_mbps,
            SpeedPhase::Upload => x.up_mbps,
            SpeedPhase::Ping => None,
        });
        scene.set_text(
            self.big_node,
            big.map(SpeedTest::format_mbps)
                .unwrap_or_else(|| "–".to_string()),
        );
        let phase_txt = match note {
            Some(n) => n,
            None => match p.map(|x| x.phase) {
                Some(SpeedPhase::Ping) => "Measuring ping…",
                Some(SpeedPhase::Download) => "Measuring download…",
                Some(SpeedPhase::Upload) => "Measuring upload…",
                Some(SpeedPhase::Done) => "Download",
                None => "",
            },
        };
        scene.set_text(self.phase_node, phase_txt);
        let via_txt = match p {
            Some(x) if x.public_ip.is_some() || x.server.is_some() => {
                let mut s = "Via Cloudflare".to_string();
                if let Some(ref srv) = x.server {
                    s.push_str(&format!(" ({srv})"));
                }
                if let Some(ref ip) = x.public_ip {
                    s.push_str(&format!(" · public IP {ip}"));
                }
                s
            }
            _ => "Runs against Cloudflare's public speed test. Uses up to ~600 MB on a very fast line.".to_string(),
        };
        scene.set_text(self.via_node, via_txt);
    }

    pub fn drain_and_step(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        clipboard: Option<&dyn HostClipboard>,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
        now_s: f64,
    ) -> bool {
        let mut dirty = false;

        // Restore expired "Copied" row labels after 1.5s
        let mut i = 0;
        while i < self.copied_rows.len() {
            if now_s >= self.copied_rows[i].2 {
                let (nid, orig, _) = self.copied_rows.remove(i);
                scene.set_text(nid, orig);
                if let Some(n) = scene.nodes.get_mut(nid)
                    && let NodeKind::Text(ref mut td) = n.kind
                {
                    td.style.color = theme.dim;
                    td.cached_layout = None;
                    scene.mark_dirty(nid, DirtyFlags::PAINT);
                }
                dirty = true;
            } else {
                i += 1;
            }
        }

        let evs: Vec<NetworkEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            dirty = true;
            match ev {
                NetworkEvent::CopyRow(nid, label, value) => {
                    if clipboard.is_some_and(|c| c.set_text(&value)) {
                        scene.set_text(nid, "Copied");
                        if let Some(n) = scene.nodes.get_mut(nid)
                            && let NodeKind::Text(ref mut td) = n.kind
                        {
                            td.style.color = theme.green;
                            td.cached_layout = None;
                            scene.mark_dirty(nid, DirtyFlags::PAINT);
                        }
                        self.copied_rows.retain(|x| x.0 != nid);
                        self.copied_rows.push((nid, label, now_s + 1.5));
                    }
                }
                NetworkEvent::ToggleSpeedTest => {
                    if self.running {
                        if let Some(ref flag) = self.cancel_flag {
                            flag.store(true, Ordering::Release);
                        }
                        self.running = false;
                        scene.set_text(
                            self.go_btn_label,
                            if self.last_progress.is_some() {
                                "Again"
                            } else {
                                "Start"
                            },
                        );
                        self.show_progress(scene, self.last_progress.as_ref(), Some("Stopped."));
                    } else {
                        self.running = true;
                        scene.set_text(self.go_btn_label, "Stop");
                        let cancel = Arc::new(AtomicBool::new(false));
                        self.cancel_flag = Some(Arc::clone(&cancel));
                        if let Some(handle) = rt {
                            let msgs = Arc::clone(&self.speed_msgs);
                            let disp = Arc::clone(&dispatcher);
                            handle.spawn(async move {
                                let msgs_p = Arc::clone(&msgs);
                                let disp_p = Arc::clone(&disp);
                                let c_p = Arc::clone(&cancel);
                                let mut cb = move |p: &SpeedProgress| {
                                    if !c_p.load(Ordering::Acquire) {
                                        msgs_p
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .push(SpeedTestMsg::Progress(p.clone()));
                                        disp_p.post(Box::new(|| {}));
                                    }
                                };
                                let res = SpeedTest::run_async(Some(&mut cb))
                                    .await
                                    .map_err(|e| e.to_string());
                                if !cancel.load(Ordering::Acquire) {
                                    msgs.lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .push(SpeedTestMsg::Finished(res));
                                    disp.post(Box::new(|| {}));
                                }
                            });
                        }
                    }
                }
            }
        }

        let msgs: Vec<SpeedTestMsg> = {
            let mut g = self.speed_msgs.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for m in msgs {
            dirty = true;
            match m {
                SpeedTestMsg::Progress(p) => {
                    if self.running {
                        self.last_progress = Some(p.clone());
                        self.show_progress(scene, Some(&p), None);
                    }
                }
                SpeedTestMsg::Finished(res) => {
                    self.running = false;
                    match res {
                        Ok(p) => {
                            self.last_progress = Some(p.clone());
                            self.show_progress(scene, Some(&p), None);
                        }
                        Err(_) => {
                            self.show_progress(
                                scene,
                                self.last_progress.as_ref(),
                                Some("The test server couldn't be reached. Check the connection and try again."),
                            );
                        }
                    }
                    scene.set_text(
                        self.go_btn_label,
                        if self.last_progress.is_some() {
                            "Again"
                        } else {
                            "Start"
                        },
                    );
                }
            }
        }
        dirty
    }
}

fn add_stat(scene: &mut Scene, parent: NodeId, theme: &HubTheme, label: &str) -> NodeId {
    let col = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_shrink: 1.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.add_node(
        col,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 12.0,
                color: theme.dim,
                ..TextStyle::default()
            },
        ))),
    );
    scene.add_node(
        col,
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
            "–",
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 17.0,
                weight: 600,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    )
}

pub fn initials_of(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().filter(|s| !s.is_empty()).collect();
    match parts.len() {
        0 => "?".to_string(),
        1 => parts[0]
            .chars()
            .take(2)
            .collect::<String>()
            .to_uppercase(),
        _ => {
            let a = parts[0].chars().next().unwrap_or('?');
            let b = parts[parts.len() - 1].chars().next().unwrap_or('?');
            format!("{a}{b}").to_uppercase()
        }
    }
}

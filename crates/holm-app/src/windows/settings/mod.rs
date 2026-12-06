//! `SettingsWindow` Hub (`Holm.App/SettingsWindow.cs`, `NotchWindow.Settings.cs`,
//! `NotchWindow.Hub.cs`): 232px sidebar, custom glass/prism/aero frame, nav badges,
//! staged `Apply`/`Reset to defaults`, modal `ShowDialog`, `"jelly"` secret reveal & wobble.

pub mod design_page;
pub mod jelly;
pub mod social_shell;
pub mod start_page;
pub mod switches;
pub mod updates_page;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::updates::update_service::UpdateRelease;
use holm_platform::{PlatformServices, UiDispatcher};
use holm_ui::display_list::{BoxShadow, Brush, Color32};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    AeroScenery, BorderStyle, CursorKind, DesignDetail, DirtyFlags, DotMatrix, DotTextBlock,
    HubTheme, KeyCode, Look, Modifiers, NodeId, NodeKind, PointerButton, PrismGlass, Scene,
    ScrollData, SurfaceRole, TextNodeData, UiEngine,
};
use taffy::prelude::*;

use crate::assets;
use crate::host::HostClipboard;
use crate::state::{AccountHooks, SharingHooks};
use crate::windows::notch::home::clear_children;
use crate::windows::settings::design_page::{DesignPageAction, DesignPageController};
use crate::windows::settings::jelly::JellyController;
use crate::windows::settings::social_shell::{
    NetworkPageController, ProfilePageController, build_social_page, initials_of,
};
use crate::windows::settings::start_page::{
    StartPageController, add_caption, make_action_button, set_button_enabled,
};
use crate::windows::settings::switches::{
    SettingKey, SettingsGroupDef, SwitchEvent, SwitchesState, build_group_page,
    build_settings_groups,
};
use crate::windows::settings::updates_page::UpdatesPageController;

pub fn normalize_hub_page(key: &str) -> String {
    match key.trim().to_ascii_lowercase().as_str() {
        "settings" => "general".to_string(),
        "friends" => "chat".to_string(),
        "account" => "profile".to_string(),
        "messages" => "popouts".to_string(),
        "quiet" => "privacy".to_string(),
        "big_clock" => "start".to_string(),
        "activity" | "chat" | "achievements" | "add" | "network" | "profile" | "general"
        | "popouts" | "privacy" | "beam" | "weather" | "start" | "design" | "updates" => {
            key.trim().to_ascii_lowercase()
        }
        _ => "general".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HubAction {
    Close,
    BeginMoveDrag,
    SettingsApplied,
    ResetNotchPosition,
    OpenColorPickerForDesign,
    PickDesignFile,
    PickProfilePicture,
    DesignSettingsSaved,
    RestartApp,
    AutoUpdatesToggled(bool),
    AvailableUpdateChanged(Option<UpdateRelease>),
    AccountSignOut,
    AccountDelete,
    ChooseIdentity { use_account: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    ResetDefaults,
    UnappliedClose,
    SignOut,
    DeleteAccount,
    WhichFriendCode,
    InfoOnly,
}

#[derive(Debug, Clone)]
pub struct HubDialogSpec {
    pub kind: DialogKind,
    pub title: String,
    pub message: String,
    pub buttons: Vec<(String, usize)>,
}

#[derive(Debug, Clone)]
enum HubInternalEvent {
    NavClick(String),
    CloseClick,
    ApplyClick,
    ResetClick,
    DialogChoice(DialogKind, usize),
    HeaderDrag,
}

#[derive(Clone)]
struct NavItemWidget {
    key: String,
    title: String,
    subtitle: String,
    is_settings: bool,
    border_node: NodeId,
    icon_node: NodeId,
    badge_node: NodeId,
    badge_text: NodeId,
}

pub struct SettingsWindow {
    pub current_page: String,
    pub surface_node: NodeId,
    pub jelly: JellyController,
    pub switches: SwitchesState,
    pub start_page: Option<StartPageController>,
    pub design_page: Option<DesignPageController>,
    pub updates_page: Option<UpdatesPageController>,
    pub profile_page: Option<ProfilePageController>,
    pub network_page: Option<NetworkPageController>,
    pub dialog_open: Option<DialogKind>,
    pub active: bool,
    pub visible: bool,
    pub typed_secret: String,
    pub theme: HubTheme,

    groups: Vec<SettingsGroupDef>,
    nav_items: Vec<NavItemWidget>,
    group_pages: HashMap<String, NodeId>,
    page_title_host: NodeId,
    page_subtitle_node: NodeId,
    page_host: NodeId,
    footer_node: NodeId,
    apply_btn: NodeId,
    dialog_scrim: NodeId,
    dialog_card: NodeId,
    me_face_node: NodeId,
    me_face_text_node: NodeId,
    me_name_node: NodeId,
    me_status_node: NodeId,
    client_size: (f32, f32),
    events: Arc<Mutex<Vec<HubInternalEvent>>>,
    pending_actions: Vec<HubAction>,
}

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        initial_page: Option<&str>,
        available_update: Option<UpdateRelease>,
        work_height: f32,
    ) -> Self {
        let look = Look::from_settings(settings);
        let theme = HubTheme::from_look(look.clone());
        let geom = theme.settings_shell_geometry(work_height);
        let groups = build_settings_groups(platform);
        let events = Arc::new(Mutex::new(Vec::new()));
        let jelly = JellyController::new();
        JellyController::init_springs(&mut engine.motion);

        let initial = initial_page
            .map(normalize_hub_page)
            .unwrap_or_else(|| "general".to_string());

        let (
            surface_node,
            nav_items,
            page_title_host,
            page_subtitle_node,
            page_host,
            footer_node,
            apply_btn,
            dialog_scrim,
            dialog_card,
            me_face_node,
            me_face_text_node,
            me_name_node,
            me_status_node,
        ) = {
            let surf = engine
                .surfaces
                .get_mut(&SurfaceRole::HubWindow)
                .expect("HubWindow surface must be attached before SettingsWindow::build");
            let scene = &mut surf.scene;
            let root = scene.root;
            clear_children(scene, root);
            if let Some(rn) = scene.nodes.get_mut(root) {
                let mut st = rn.style.clone();
                st.flex_direction = FlexDirection::Column;
                st.size = Size {
                    width: percent(1.0),
                    height: percent(1.0),
                };
                scene.set_style(root, st);
            }

            let surface_node = scene.add_node(
                root,
                Style {
                    flex_direction: FlexDirection::Row,
                    flex_grow: 1.0,
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    margin: taffy::Rect {
                        left: length(geom.outer_margin),
                        top: length(geom.outer_margin),
                        right: length(geom.outer_margin),
                        bottom: length(geom.outer_margin),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(theme.panel.clone()),
                    border: if geom.border_thickness > 0.0 {
                        Some(BorderStyle {
                            brush: Brush::Solid(geom.border_color),
                            width: geom.border_thickness,
                        })
                    } else {
                        None
                    },
                    radii: [geom.corners; 4],
                    shadow: geom.shadow,
                },
            );

            // Left sidebar
            let side_radii = if look.prism {
                [geom.prism_sidebar_corners; 4]
            } else {
                [geom.corners, 0.0, 0.0, geom.corners]
            };
            let side_border = scene.add_node(
                surface_node,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: length(geom.sidebar_width),
                        height: auto(),
                    },
                    flex_shrink: 0.0,
                    margin: taffy::Rect {
                        left: length(geom.prism_sidebar_inset),
                        top: length(geom.prism_sidebar_inset),
                        right: length(0.0),
                        bottom: length(geom.prism_sidebar_inset),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(theme.sidebar.clone()),
                    border: None,
                    radii: side_radii,
                    shadow: geom.prism_sidebar_shadow,
                },
            );
            if look.aero
                && let Some(n) = scene.nodes.get_mut(side_border)
            {
                n.clip_to_bounds = true;
            }

            if look.aero {
                let aero = scene.add_node(
                    side_border,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(AeroScenery::new(true))),
                );
                if let Some(n) = scene.nodes.get_mut(aero) {
                    n.handlers.transparent_to_hit = true;
                }
            }
            if let Some(detail) = DesignDetail::from_design(&look.current, false) {
                let dn = scene.add_node(
                    side_border,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(detail)),
                );
                if let Some(n) = scene.nodes.get_mut(dn) {
                    n.handlers.transparent_to_hit = true;
                }
            }
            if look.current.id == DotMatrix::DESIGN_ID {
                let dm = scene.add_node(
                    side_border,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(DotMatrix::grid(look.current.ink, 0x14, 6.0)),
                        border: None,
                        radii: [0.0; 4],
                        shadow: None,
                    },
                );
                if let Some(n) = scene.nodes.get_mut(dm) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            let sidebar = scene.add_node(
                side_border,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    padding: taffy::Rect {
                        left: length(14.0),
                        top: length(16.0),
                        right: length(10.0),
                        bottom: length(16.0),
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

            // Brand header (left drag moves window)
            let brand = scene.add_node(
                sidebar,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(6.0),
                        top: length(4.0),
                        right: length(0.0),
                        bottom: length(18.0),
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
            let ev_bdrag = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(brand) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        ev.handled = true;
                        ev_bdrag
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::HeaderDrag);
                    }
                }));
            }
            let notch_icon = scene.add_node(
                brand,
                Style {
                    size: Size {
                        width: length(30.0),
                        height: length(30.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::FLEX_START,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(look.notch_fill()),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(theme.edge),
                        width: 1.0,
                    }),
                    radii: [theme.round(8.0) as f32; 4],
                    shadow: None,
                },
            );
            let pill = scene.add_node(
                notch_icon,
                Style {
                    size: Size {
                        width: length(16.0),
                        height: length(6.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(6.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(look.ink)),
                    border: None,
                    radii: [3.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(notch_icon) {
                n.handlers.transparent_to_hit = true;
            }
            if let Some(n) = scene.nodes.get_mut(pill) {
                n.handlers.transparent_to_hit = true;
            }
            let brand_txt = scene.add_node(
                brand,
                Style {
                    flex_direction: FlexDirection::Column,
                    margin: taffy::Rect {
                        left: length(10.0),
                        top: length(0.0),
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
            if let Some(n) = scene.nodes.get_mut(brand_txt) {
                n.handlers.transparent_to_hit = true;
            }
            let b1 = scene.add_node(
                brand_txt,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Holm",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 16.0,
                        weight: 600,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            let b2 = scene.add_node(
                brand_txt,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    assets::version_label(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [b1, b2] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            // MeCard
            let me_name = settings
                .profile_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("You");
            let me_status = settings
                .profile_status
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Set a status");
            let me_color = settings
                .profile_color
                .as_deref()
                .and_then(Designs::try_color)
                .unwrap_or(0xFF0A_84FF);

            let me_card = scene.add_node(
                sidebar,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(10.0),
                        right: length(10.0),
                        bottom: length(10.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(14.0),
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
            let ev_me = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(me_card) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_me
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::NavClick("profile".to_string()));
                }));
            }
            let me_face = scene.add_node(
                me_card,
                Style {
                    size: Size {
                        width: length(36.0),
                        height: length(36.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(me_color))),
                    border: None,
                    radii: [18.0; 4],
                    shadow: None,
                },
            );
            let me_face_t = scene.add_node(
                me_face,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    initials_of(me_name),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.7,
                        weight: 600,
                        color: Look::ink_on_color(Color32(me_color)),
                        ..TextStyle::default()
                    },
                ))),
            );
            let me_words = scene.add_node(
                me_card,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    margin: taffy::Rect {
                        left: length(10.0),
                        top: length(0.0),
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
            let me_name_node = scene.add_node(
                me_words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    me_name,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        weight: 600,
                        color: look.ink,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            let me_status_node = scene.add_node(
                me_words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    me_status,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: theme.dim,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            for nid in [me_face, me_face_t, me_words, me_name_node, me_status_node] {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            // Scrollable Nav Stack
            let nav_scroll = scene.add_node(
                sidebar,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::ScrollView(ScrollData::default()),
            );

            let mut nav_items = Vec::new();
            let add_nav = |sc: &mut Scene,
                           items: &mut Vec<NavItemWidget>,
                           key: &str,
                           glyph: char,
                           title: &str,
                           subtitle: &str,
                           is_settings: bool| {
                let border_node = sc.add_node(
                    nav_scroll,
                    Style {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::CENTER,
                        padding: taffy::Rect {
                            left: length(10.0),
                            top: length(8.0),
                            right: length(10.0),
                            bottom: length(8.0),
                        },
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(2.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: None,
                        border: None,
                        radii: [if look.prism {
                            18.0
                        } else {
                            theme.round(8.0) as f32
                        }; 4],
                        shadow: None,
                    },
                );
                let icon_box = sc.add_node(
                    border_node,
                    Style {
                        size: Size {
                            width: length(28.0),
                            height: auto(),
                        },
                        justify_content: JustifyContent::FLEX_START,
                        align_items: AlignItems::CENTER,
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: None,
                        border: None,
                        radii: [0.0; 4],
                        shadow: None,
                    },
                );
                let icon_node = sc.add_node(
                    icon_box,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: glyph,
                        size: 15.0,
                        color: theme.dim,
                    },
                );
                let title_node = sc.add_node(
                    border_node,
                    Style {
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        title,
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 13.5,
                            color: look.ink,
                            trimming: TextTrimming::CharacterEllipsis,
                            ..TextStyle::default()
                        },
                    ))),
                );
                let badge_node = sc.add_node(
                    border_node,
                    Style {
                        min_size: Size {
                            width: length(18.0),
                            height: length(18.0),
                        },
                        padding: taffy::Rect {
                            left: length(5.0),
                            top: length(0.0),
                            right: length(5.0),
                            bottom: length(0.0),
                        },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        display: Display::None,
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(Brush::Solid(theme.red)),
                        border: None,
                        radii: [9.0; 4],
                        shadow: None,
                    },
                );
                let badge_text = sc.add_node(
                    badge_node,
                    Style::default(),
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "0",
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 11.0,
                            weight: 600,
                            color: Look::ink_on_color(theme.red),
                            ..TextStyle::default()
                        },
                    ))),
                );
                for nid in [icon_box, icon_node, title_node, badge_node, badge_text] {
                    if let Some(n) = sc.nodes.get_mut(nid) {
                        n.handlers.transparent_to_hit = true;
                    }
                }
                let ev_nav = Arc::clone(&events);
                let k = key.to_string();
                if let Some(n) = sc.nodes.get_mut(border_node) {
                    n.cursor = CursorKind::Pointer;
                    n.handlers.on_click = Some(Arc::new(move |_, ev| {
                        ev.handled = true;
                        ev_nav
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::NavClick(k.clone()));
                    }));
                }
                items.push(NavItemWidget {
                    key: key.to_string(),
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    is_settings,
                    border_node,
                    icon_node,
                    badge_node,
                    badge_text,
                });
            };

            // Friends section
            add_caption(scene, nav_scroll, &theme, "Friends");
            add_nav(
                scene,
                &mut nav_items,
                "activity",
                '\u{E716}',
                "Active now",
                "What your friends are up to",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "chat",
                '\u{E8BD}',
                "Chat",
                "Messages with your friends, sealed so only you two can read them",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "achievements",
                '\u{E734}',
                "Achievements",
                "What you've done with Holm",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "add",
                '\u{E8FA}',
                "Add a friend",
                "Share your invite code, or type in a friend's",
                false,
            );
            scene.add_node(
                nav_scroll,
                Style {
                    size: Size {
                        width: length(1.0),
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

            // Tools section
            add_caption(scene, nav_scroll, &theme, "Tools");
            add_nav(
                scene,
                &mut nav_items,
                "network",
                '\u{E701}',
                "Wi-Fi",
                "Speed test and connection details",
                false,
            );
            scene.add_node(
                nav_scroll,
                Style {
                    size: Size {
                        width: length(1.0),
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

            // Settings section
            add_caption(scene, nav_scroll, &theme, "Settings");
            add_nav(
                scene,
                &mut nav_items,
                "profile",
                '\u{E77B}',
                "Profile",
                "How your friends see you",
                true,
            );
            for g in &groups {
                add_nav(
                    scene,
                    &mut nav_items,
                    g.id,
                    g.glyph,
                    g.title,
                    g.subtitle,
                    true,
                );
            }
            add_nav(
                scene,
                &mut nav_items,
                "start",
                '\u{E8A9}',
                "Start page",
                "What the open notch shows, and where",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "design",
                '\u{E790}',
                "Design",
                "How Holm looks: the design, its accent colour, your own designs",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "updates",
                '\u{E896}',
                "Updates",
                "New versions of Holm",
                false,
            );

            if look.prism {
                let pg = scene.add_node(
                    side_border,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Custom(Box::new(PrismGlass::new(geom.prism_sidebar_corners))),
                );
                if let Some(n) = scene.nodes.get_mut(pg) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            // Right content column
            let content = scene.add_node(
                surface_node,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: percent(1.0),
                    },
                    padding: taffy::Rect {
                        left: length(28.0),
                        top: length(18.0),
                        right: length(22.0),
                        bottom: length(20.0),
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

            // Content header
            let header = scene.add_node(
                content,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::FLEX_START,
                    justify_content: JustifyContent::SPACE_BETWEEN,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(16.0),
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
            let ev_hdr = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(header) {
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Left) {
                        ev.handled = true;
                        ev_hdr
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::HeaderDrag);
                    }
                }));
            }
            let title_col = scene.add_node(
                header,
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
            if let Some(n) = scene.nodes.get_mut(title_col) {
                n.handlers.transparent_to_hit = true;
            }
            let page_title_host = scene.add_node(
                title_col,
                Style::default(),
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            if let Some(n) = scene.nodes.get_mut(page_title_host) {
                n.handlers.transparent_to_hit = true;
            }
            let page_subtitle_node = scene.add_node(
                title_col,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(2.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    display: if look.instrument {
                        Display::None
                    } else {
                        Display::Flex
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(page_subtitle_node) {
                n.handlers.transparent_to_hit = true;
            }

            let close_btn = scene.add_node(
                header,
                Style {
                    size: Size {
                        width: length(30.0),
                        height: length(30.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(theme.card.clone()),
                    border: None,
                    radii: [15.0; 4],
                    shadow: None,
                },
            );
            let close_ic = scene.add_node(
                close_btn,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E711}',
                    size: 11.0,
                    color: look.ink,
                },
            );
            if let Some(n) = scene.nodes.get_mut(close_ic) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_cls = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(close_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                    ev.handled = true;
                }));
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_cls
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::CloseClick);
                }));
            }

            // Page host scroller
            let page_host = scene.add_node(
                content,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    size: Size {
                        width: percent(1.0),
                        height: percent(1.0),
                    },
                    ..Default::default()
                },
                NodeKind::ScrollView(ScrollData::default()),
            );

            // Footer
            let footer_node = scene.add_node(
                content,
                Style {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::FLEX_END,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(14.0),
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
            let ev_rst = Arc::clone(&events);
            make_action_button(
                scene,
                footer_node,
                &theme,
                "Reset to defaults",
                false,
                taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(10.0),
                    bottom: length(0.0),
                },
                Arc::new(move || {
                    ev_rst
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::ResetClick);
                }),
            );
            let ev_app = Arc::clone(&events);
            let apply_btn = make_action_button(
                scene,
                footer_node,
                &theme,
                "Apply",
                true,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_app
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::ApplyClick);
                }),
            );

            // Modal dialog scrim + card
            let dialog_scrim = scene.add_node(
                root,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(geom.outer_margin),
                        top: length(geom.outer_margin),
                        right: length(geom.outer_margin),
                        bottom: length(geom.outer_margin),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    display: Display::None,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32::from_argb(100, 0, 0, 0))),
                    border: None,
                    radii: [geom.corners; 4],
                    shadow: None,
                },
            );
            let dialog_card = scene.add_node(
                dialog_scrim,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: length(460.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(22.0),
                        top: length(22.0),
                        right: length(22.0),
                        bottom: length(22.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.raised)),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(theme.edge),
                        width: 1.0,
                    }),
                    radii: [theme.round(12.0) as f32; 4],
                    shadow: Some(BoxShadow {
                        offset: [0.0, 4.0],
                        blur_radius: 24.0,
                        spread: 0.0,
                        color: Color32(0x7300_0000),
                    }),
                },
            );

            (
                surface_node,
                nav_items,
                page_title_host,
                page_subtitle_node,
                page_host,
                footer_node,
                apply_btn,
                dialog_scrim,
                dialog_card,
                me_face,
                me_face_t,
                me_name_node,
                me_status_node,
            )
        };

        let mut win = Self {
            current_page: String::new(),
            surface_node,
            jelly,
            switches: SwitchesState::new(),
            start_page: None,
            design_page: None,
            updates_page: None,
            profile_page: None,
            network_page: None,
            dialog_open: None,
            active: true,
            visible: true,
            typed_secret: String::new(),
            theme,
            groups,
            nav_items,
            group_pages: HashMap::new(),
            page_title_host,
            page_subtitle_node,
            page_host,
            footer_node,
            apply_btn,
            dialog_scrim,
            dialog_card,
            me_face_node,
            me_face_text_node,
            me_name_node,
            me_status_node,
            client_size: (geom.width, geom.height),
            events,
            pending_actions: Vec::new(),
        };

        if win.theme.look.prism {
            let scale = engine
                .surfaces
                .get(&SurfaceRole::HubWindow)
                .map(|s| s.scale)
                .unwrap_or(1.0);
            engine.set_rounded_window_region(
                SurfaceRole::HubWindow,
                (f64::from(geom.corners) * scale).round() as i32,
            );
        }

        win.build_switch_pages(engine, settings, platform);
        win.navigate(
            engine,
            &initial,
            settings,
            platform,
            sharing,
            account,
            available_update,
            0.0,
        );
        win.refresh_badges(engine, sharing);
        let _ = &mut win.jelly;
        win
    }

    fn build_switch_pages(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        let autostart_enabled = platform.autostart.is_enabled();
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        for g in &self.groups {
            let host = scene.add_node(
                self.page_host,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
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
            build_group_page(
                scene,
                host,
                g,
                &self.theme,
                settings,
                autostart_enabled,
                &mut self.switches,
            );
            self.group_pages.insert(g.id.to_string(), host);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn navigate(
        &mut self,
        engine: &mut UiEngine,
        key: &str,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        _now_s: f64,
    ) {
        let target = if self.nav_items.iter().any(|n| n.key == key) {
            key.to_string()
        } else {
            normalize_hub_page(key)
        };
        self.typed_secret.clear();

        if let Some(ref mut net) = self.network_page {
            net.detach();
        }
        if let Some(ref upd) = self.updates_page {
            upd.detach();
        }
        self.start_page = None;
        self.design_page = None;
        self.updates_page = None;
        self.profile_page = None;
        self.network_page = None;

        let nav_meta = self
            .nav_items
            .iter()
            .find(|n| n.key == target)
            .cloned();
        let Some(meta) = nav_meta else {
            return;
        };

        self.current_page = target.clone();

        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            scene.set_scroll_offset(self.page_host, 0.0, 0.0);

            // Detach dynamic children (keep switch group pages in place, hide them)
            let group_roots: Vec<NodeId> = self.group_pages.values().copied().collect();
            let children = scene
                .nodes
                .get(self.page_host)
                .map(|n| n.children.clone())
                .unwrap_or_default();
            for ch in children {
                if group_roots.contains(&ch) {
                    scene.set_visible(ch, false);
                } else {
                    scene.remove_node(ch);
                }
            }

            if let Some(&grp_node) = self.group_pages.get(&target) {
                scene.set_visible(grp_node, true);
            } else {
                match target.as_str() {
                    "profile" => {
                        let p = ProfilePageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            settings,
                            account,
                        );
                        self.profile_page = Some(p);
                    }
                    "start" => {
                        let sp = StartPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            settings,
                        );
                        self.start_page = Some(sp);
                    }
                    "design" => {
                        let dp = DesignPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            settings,
                        );
                        self.design_page = Some(dp);
                    }
                    "updates" => {
                        let up = UpdatesPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            settings,
                            available_update,
                        );
                        self.updates_page = Some(up);
                    }
                    "network" => {
                        let np = NetworkPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            platform,
                        );
                        self.network_page = Some(np);
                    }
                    social_key => {
                        build_social_page(
                            social_key,
                            scene,
                            self.page_host,
                            &self.theme,
                            sharing,
                        );
                    }
                }
            }

            // Update header title + subtitle
            clear_children(scene, self.page_title_host);
            let title_text = self.theme.look.heading(&meta.title);
            let dot_title = DotTextBlock::new(
                title_text,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 24.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
                &self.theme.look.current.id,
            );
            let title_node = scene.add_node(
                self.page_title_host,
                Style::default(),
                NodeKind::Custom(Box::new(dot_title)),
            );
            if let Some(n) = scene.nodes.get_mut(title_node) {
                n.handlers.transparent_to_hit = true;
            }
            scene.set_text(self.page_subtitle_node, &meta.subtitle);
            scene.set_visible(self.footer_node, meta.is_settings);

            // Highlight selected nav item
            for item in &self.nav_items {
                let selected = item.key == target;
                if let Some(n) = scene.nodes.get_mut(item.border_node)
                    && let NodeKind::Container { ref mut bg, .. } = n.kind
                {
                    *bg = if selected {
                        Some(self.theme.selected.clone())
                    } else {
                        None
                    };
                    scene.mark_dirty(item.border_node, DirtyFlags::PAINT);
                }
                if let Some(n) = scene.nodes.get_mut(item.icon_node)
                    && let NodeKind::Icon { ref mut color, .. } = n.kind
                {
                    *color = if selected {
                        self.theme.accent
                    } else {
                        self.theme.dim
                    };
                    scene.mark_dirty(item.icon_node, DirtyFlags::PAINT);
                }
            }
        }

        if let (Some(prof), Some(surf)) = (
            self.profile_page.as_mut(),
            engine.surfaces.get_mut(&SurfaceRole::HubWindow),
        ) {
            let _ = prof.sync_avatar_texture(&mut surf.scene, &mut engine.textures);
        }
        sharing.on_hub_page_shown(&target);

        self.refresh_apply_state(engine, settings, platform);
        self.refresh_badges(engine, sharing);
        self.jelly.on_navigate(
            &mut engine.motion,
            settings,
            self.dialog_open.is_some(),
            self.visible,
        );
    }

    pub fn has_unsaved_changes(
        &self,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) -> bool {
        self.switches
            .has_changes(settings, platform.autostart.is_enabled())
            || self
                .profile_page
                .as_ref()
                .is_some_and(ProfilePageController::has_changes)
    }

    pub fn refresh_apply_state(
        &self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        let dirty = self.has_unsaved_changes(settings, platform);
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            set_button_enabled(scene, self.apply_btn, dirty);
        }
    }

    pub fn refresh_badges(&self, engine: &mut UiEngine, sharing: &dyn SharingHooks) {
        let unread = sharing.unread_chat_count();
        let incoming = sharing.incoming_friend_requests();
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        for item in &self.nav_items {
            let count = match item.key.as_str() {
                "chat" => unread,
                "add" => incoming,
                _ => 0,
            };
            scene.set_visible(item.badge_node, count > 0);
            if count > 0 {
                let text = if count > 99 {
                    "99+".to_string()
                } else {
                    count.to_string()
                };
                scene.set_text(item.badge_text, text);
            }
        }
    }

    pub fn refresh_switch(
        &mut self,
        engine: &mut UiEngine,
        key: SettingKey,
        value: bool,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
    ) {
        self.switches
            .set_draft(key, value, settings.animations, now_s);
        self.refresh_apply_state(engine, settings, platform);
    }

    pub fn show_dialog(&mut self, engine: &mut UiEngine, spec: HubDialogSpec) {
        self.typed_secret.clear();
        self.dialog_open = Some(spec.kind);
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        scene.set_focus(None);
        scene.set_pointer_capture(None);
        if let Some(sn) = scene.nodes.get_mut(self.surface_node) {
            sn.hit_test_visible = false;
        }
        clear_children(scene, self.dialog_card);
        scene.add_node(
            self.dialog_card,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                spec.title,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 18.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            self.dialog_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(10.0),
                    right: length(0.0),
                    bottom: length(20.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                spec.message,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: self.theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let btn_row = scene.add_node(
            self.dialog_card,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::FLEX_END,
                gap: Size {
                    width: length(6.0),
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
        let last_idx = spec.buttons.len().saturating_sub(1);
        for (idx, (label, choice_id)) in spec.buttons.into_iter().enumerate() {
            let ev_d = Arc::clone(&self.events);
            let kind = spec.kind;
            make_action_button(
                scene,
                btn_row,
                &self.theme,
                &label,
                idx == last_idx && idx > 0,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_d.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::DialogChoice(kind, choice_id));
                }),
            );
        }
        scene.set_visible(self.dialog_scrim, true);
    }

    pub fn hide_dialog(&mut self, engine: &mut UiEngine) {
        self.dialog_open = None;
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            scene.set_visible(self.dialog_scrim, false);
            if let Some(sn) = scene.nodes.get_mut(self.surface_node) {
                sn.hit_test_visible = true;
            }
        }
    }

    pub fn show_reset_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::ResetDefaults,
                title: "Reset settings?".to_string(),
                message: "Restore the switches to their defaults? Click Apply afterwards to save them.".to_string(),
                buttons: vec![
                    ("Cancel".to_string(), 0),
                    ("Reset to defaults".to_string(), 1),
                ],
            },
        );
    }

    pub fn show_unapplied_close_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::UnappliedClose,
                title: "Unapplied changes".to_string(),
                message: "Your changes have not been applied. Apply them before closing, or discard them?".to_string(),
                buttons: vec![
                    ("Keep editing".to_string(), 0),
                    ("Discard".to_string(), 1),
                    ("Apply and close".to_string(), 2),
                ],
            },
        );
    }

    pub fn show_sign_out_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::SignOut,
                title: "Sign out?".to_string(),
                message: "This computer stops syncing. Everything stays here as it is, and in the account for your other computers.".to_string(),
                buttons: vec![("Cancel".to_string(), 0), ("Sign out".to_string(), 1)],
            },
        );
    }

    pub fn show_delete_account_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::DeleteAccount,
                title: "Delete your Holm account?".to_string(),
                message: "The account and everything in it are deleted for good. Every computer keeps its own settings, friends and achievements.".to_string(),
                buttons: vec![("Cancel".to_string(), 0), ("Delete".to_string(), 1)],
            },
        );
    }

    pub fn show_which_friend_code_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::WhichFriendCode,
                title: "Which friend code?".to_string(),
                message: "This computer has friends under its own friend code, and your account has another one. With the account's, friends reach you the same way on every computer; friends who only know this computer's code get your account's and can add it back. Keeping this computer's makes it the account's code on every computer instead.".to_string(),
                buttons: vec![
                    ("Keep this computer's".to_string(), 0),
                    ("Use the account's".to_string(), 1),
                ],
            },
        );
    }

    pub fn apply_changes(
        &mut self,
        engine: &mut UiEngine,
        settings: &mut AppSettings,
        platform: &PlatformServices,
        now_s: f64,
    ) {
        let _ = self.switches.apply_to(settings, platform);
        if let Some(ref mut prof) = self.profile_page
            && prof.has_changes()
        {
            prof.apply_to(settings);
        }
        settings.save();
        self.refresh_me_card(engine, settings);
        self.refresh_from_settings(engine, settings, platform, now_s);
        self.jelly.on_apply(
            &mut engine.motion,
            settings,
            self.dialog_open.is_some(),
            self.visible,
        );
        self.pending_actions.push(HubAction::SettingsApplied);
    }

    pub fn refresh_me_card(&self, engine: &mut UiEngine, settings: &AppSettings) {
        let name = settings
            .profile_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("You")
            .to_string();
        let status = settings
            .profile_status
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Set a status")
            .to_string();
        let me_color = settings
            .profile_color
            .as_deref()
            .and_then(Designs::try_color)
            .unwrap_or(0xFF0A_84FF);
        let initials = initials_of(&name);
        let initials_ink = Look::ink_on_color(Color32(me_color));
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            if let Some(n) = scene.nodes.get_mut(self.me_face_node)
                && let NodeKind::Container { ref mut bg, .. } = n.kind
            {
                *bg = Some(Brush::Solid(Color32(me_color)));
                scene.mark_dirty(self.me_face_node, DirtyFlags::PAINT);
            }
            if let Some(n) = scene.nodes.get_mut(self.me_face_text_node)
                && let NodeKind::Text(ref mut td) = n.kind
                && (td.text != initials || td.style.color != initials_ink)
            {
                td.text = initials;
                td.style.color = initials_ink;
                td.cached_layout = None;
                td.cached_max_width = None;
                scene.mark_dirty(
                    self.me_face_text_node,
                    DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                );
            }
            scene.set_text(self.me_name_node, name);
            scene.set_text(self.me_status_node, status);
        }
    }

    pub fn sync_profile_from_settings(&mut self, engine: &mut UiEngine, settings: &AppSettings) {
        if let (Some(prof), Some(surf)) = (
            self.profile_page.as_mut(),
            engine.surfaces.get_mut(&SurfaceRole::HubWindow),
        ) {
            prof.sync_from_settings(&mut surf.scene, &mut engine.textures, &self.theme, settings);
        }
    }

    pub fn refresh_from_settings(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
    ) {
        self.switches
            .refresh_from_settings(settings, platform.autostart.is_enabled(), now_s);
        self.sync_profile_from_settings(engine, settings);
        self.refresh_apply_state(engine, settings, platform);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refresh_social_page_if_open(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        now_s: f64,
    ) {
        let should_rebuild = match self.current_page.as_str() {
            "activity" | "achievements" | "add" => true,
            "profile" => !self.has_unsaved_changes(settings, platform) && self.dialog_open.is_none(),
            _ => false,
        };
        if should_rebuild {
            let page = self.current_page.clone();
            self.navigate(
                engine,
                &page,
                settings,
                platform,
                sharing,
                account,
                available_update,
                now_s,
            );
        }
    }

    pub fn set_profile_picture_path(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        path: &Path,
    ) {
        if let (Some(prof), Some(surf)) = (
            self.profile_page.as_mut(),
            engine.surfaces.get_mut(&SurfaceRole::HubWindow),
        ) {
            let _ = prof.set_picture_from_path(&mut surf.scene, path);
            let _ = prof.sync_avatar_texture(&mut surf.scene, &mut engine.textures);
        }
        self.refresh_apply_state(engine, settings, platform);
    }

    pub fn request_close(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        if self.has_unsaved_changes(settings, platform) {
            self.show_unapplied_close_dialog(engine);
        } else {
            self.pending_actions.push(HubAction::Close);
        }
    }

    pub fn on_key_down(
        &mut self,
        engine: &mut UiEngine,
        key: KeyCode,
        modifiers: Modifiers,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        if key == KeyCode::Escape {
            if self.dialog_open.is_some() {
                self.hide_dialog(engine);
            } else {
                self.request_close(engine, settings, platform);
            }
            return;
        }

        // Clear secret buffer only on modifier combos or non-character control keys
        // (actual typed letters arrive through `on_text_input` -> `HostEvent::TextInput`).
        if self.current_page == "general" && self.dialog_open.is_none() {
            let has_mods =
                modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::SUPER);
            if has_mods
                || matches!(
                    key,
                    KeyCode::Backspace | KeyCode::Delete | KeyCode::Enter | KeyCode::Tab
                )
            {
                self.typed_secret.clear();
            }
        }
    }

    pub fn on_text_input(&mut self, engine: &mut UiEngine, text: &str) {
        if self.current_page != "general" || self.dialog_open.is_some() {
            return;
        }
        for ch in text.chars() {
            if ch.is_ascii_alphabetic() {
                self.feed_secret_char(engine, ch.to_ascii_lowercase());
            } else {
                self.typed_secret.clear();
            }
        }
    }

    fn feed_secret_char(&mut self, engine: &mut UiEngine, ch: char) {
        let has_hidden = engine
            .scene(SurfaceRole::HubWindow)
            .is_some_and(|s| self.switches.has_hidden_secret(s, "general"));
        if !has_hidden {
            return;
        }
        self.typed_secret.push(ch);
        if self.typed_secret.len() > 16 {
            let start = self.typed_secret.len() - 16;
            self.typed_secret.drain(..start);
        }
        if self.typed_secret.ends_with("jelly")
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let _ = self.switches.reveal_secret(scene, "general", "jelly");
        }
    }

    pub fn on_pointer_up(
        &mut self,
        engine: &mut UiEngine,
        x: f64,
        button: PointerButton,
        settings: &AppSettings,
    ) {
        if button == PointerButton::Left {
            self.jelly.on_pointer_release(
                &mut engine.motion,
                settings,
                self.dialog_open.is_some(),
                self.visible,
                x,
                f64::from(self.client_size.0),
            );
        }
    }

    pub fn on_moved(
        &mut self,
        engine: &mut UiEngine,
        x: i32,
        y: i32,
        scale: f64,
        settings: &AppSettings,
    ) {
        self.jelly.on_window_moved(
            &mut engine.motion,
            settings,
            self.dialog_open.is_some(),
            self.visible,
            self.active,
            x,
            y,
            scale,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_focused(
        &mut self,
        engine: &mut UiEngine,
        focused: bool,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        now_ms: u64,
        now_s: f64,
    ) {
        self.active = focused;
        sharing.set_hub_active(focused, now_ms);
        if !focused {
            self.typed_secret.clear();
        } else {
            if !self.has_unsaved_changes(settings, platform) && self.dialog_open.is_none() {
                self.refresh_from_settings(engine, settings, platform, now_s);
            }
            if self.current_page == "chat" {
                sharing.on_hub_page_shown("chat");
            }
        }
    }

    pub fn on_resized(&mut self, engine: &mut UiEngine, width: u32, height: u32) {
        self.client_size = (width as f32, height as f32);
        if self.theme.look.prism {
            let geom = self.theme.settings_shell_geometry(height as f32 + 24.0);
            let scale = engine
                .surfaces
                .get(&SurfaceRole::HubWindow)
                .map(|s| s.scale)
                .unwrap_or(1.0);
            engine.set_rounded_window_region(
                SurfaceRole::HubWindow,
                (f64::from(geom.corners) * scale).round() as i32,
            );
        }
    }

    pub fn apply_picked_accent_hex(
        &mut self,
        engine: &mut UiEngine,
        settings: &mut AppSettings,
        hex: &str,
    ) -> bool {
        let Some(ref mut dp) = self.design_page else {
            return false;
        };
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return false;
        };
        dp.apply_picked_hex(scene, &self.theme, settings, hex)
    }

    pub fn import_design_path(
        &mut self,
        engine: &mut UiEngine,
        settings: &mut AppSettings,
        path: &Path,
    ) {
        let Some(ref mut dp) = self.design_page else {
            return;
        };
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        let _ = dp.import_design_from_path(scene, &self.theme, settings, path, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        engine: &mut UiEngine,
        settings: &mut AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        clipboard: Option<&dyn HostClipboard>,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
        available_update: Option<UpdateRelease>,
        busy: bool,
        task_visible: bool,
        now_s: f64,
    ) -> Vec<HubAction> {
        let switch_events = self.switches.drain_events();
        for ev in switch_events {
            match ev {
                SwitchEvent::Toggled(key) => {
                    self.switches.toggle_key(key, settings.animations, now_s);
                    self.refresh_apply_state(engine, settings, platform);
                }
                SwitchEvent::ResetPosition => {
                    self.pending_actions.push(HubAction::ResetNotchPosition);
                }
            }
        }

        let internal: Vec<HubInternalEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in internal {
            match ev {
                HubInternalEvent::NavClick(key) => {
                    self.navigate(
                        engine,
                        &key,
                        settings,
                        platform,
                        sharing,
                        account,
                        available_update.clone(),
                        now_s,
                    );
                }
                HubInternalEvent::CloseClick => {
                    self.request_close(engine, settings, platform);
                }
                HubInternalEvent::ApplyClick => {
                    self.apply_changes(engine, settings, platform, now_s);
                }
                HubInternalEvent::ResetClick => {
                    self.show_reset_dialog(engine);
                }
                HubInternalEvent::HeaderDrag => {
                    self.pending_actions.push(HubAction::BeginMoveDrag);
                }
                HubInternalEvent::DialogChoice(kind, choice) => {
                    self.hide_dialog(engine);
                    match (kind, choice) {
                        (DialogKind::ResetDefaults, 1) => {
                            self.switches.reset_defaults(settings.animations, now_s);
                            self.refresh_apply_state(engine, settings, platform);
                        }
                        (DialogKind::UnappliedClose, 1) => {
                            self.pending_actions.push(HubAction::Close);
                        }
                        (DialogKind::UnappliedClose, 2) => {
                            self.apply_changes(engine, settings, platform, now_s);
                            if !self.has_unsaved_changes(settings, platform) {
                                self.pending_actions.push(HubAction::Close);
                            }
                        }
                        (DialogKind::SignOut, 1) => {
                            self.pending_actions.push(HubAction::AccountSignOut);
                        }
                        (DialogKind::DeleteAccount, 1) => {
                            self.pending_actions.push(HubAction::AccountDelete);
                        }
                        (DialogKind::WhichFriendCode, c) => {
                            self.pending_actions.push(HubAction::ChooseIdentity {
                                use_account: c == 1,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }

        if let Some(ref mut sp) = self.start_page {
            let prev_beam = settings.beam;
            let prev_beam_bar = !HomeLayout::read(settings).is_tool_hidden(HomeLayout::BEAM);
            let prev_clip = settings.clipboard_history;
            let changed = engine
                .scene_mut(SurfaceRole::HubWindow)
                .is_some_and(|scene| sp.drain_and_apply(scene, &self.theme, settings, platform));
            if changed {
                for (key, prev_val, new_val) in [
                    (SettingKey::Beam, prev_beam, settings.beam),
                    (
                        SettingKey::BeamInToolbar,
                        prev_beam_bar,
                        !HomeLayout::read(settings).is_tool_hidden(HomeLayout::BEAM),
                    ),
                    (
                        SettingKey::ClipboardHistory,
                        prev_clip,
                        settings.clipboard_history,
                    ),
                ] {
                    if prev_val != new_val && self.switches.get_draft(key) == Some(prev_val) {
                        self.switches.set_draft(key, new_val, false, now_s);
                    }
                }
                self.refresh_apply_state(engine, settings, platform);
                self.pending_actions.push(HubAction::SettingsApplied);
            }
        }

        if let Some(ref mut dp) = self.design_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let (changed, d_actions) = dp.drain_and_apply(scene, &self.theme, settings, clipboard);
            if changed {
                self.pending_actions.push(HubAction::DesignSettingsSaved);
            }
            for act in d_actions {
                match act {
                    DesignPageAction::OpenColorPickerForDesign => {
                        self.pending_actions.push(HubAction::OpenColorPickerForDesign);
                    }
                    DesignPageAction::PickDesignFile => {
                        self.pending_actions.push(HubAction::PickDesignFile);
                    }
                    DesignPageAction::RestartApp => {
                        self.pending_actions.push(HubAction::RestartApp);
                    }
                }
            }
        }

        if let Some(ref mut up) = self.updates_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let (auto_changed, avail_changed) = up.drain_and_step(
                scene,
                &self.theme,
                settings,
                platform,
                rt,
                Arc::clone(&dispatcher),
                busy,
                sharing.has_active_share(),
                task_visible,
            );
            if auto_changed {
                self.pending_actions.push(HubAction::AutoUpdatesToggled(
                    settings.check_for_updates_automatically,
                ));
            }
            if let Some(rel) = avail_changed {
                self.pending_actions
                    .push(HubAction::AvailableUpdateChanged(rel));
            }
        }

        let mut profile_dirty_refresh = false;
        let mut profile_submit = false;
        let mut choose_picture = false;
        if let (Some(prof), Some(surf)) = (
            self.profile_page.as_mut(),
            engine.surfaces.get_mut(&SurfaceRole::HubWindow),
        ) {
            let (changed, submit) = prof.drain_events(&mut surf.scene, &self.theme);
            let _ = prof.sync_avatar_texture(&mut surf.scene, &mut engine.textures);
            choose_picture = prof.take_choose_picture_requested();
            profile_dirty_refresh = changed;
            profile_submit = submit;
        }
        if choose_picture {
            self.pending_actions.push(HubAction::PickProfilePicture);
        }
        if profile_dirty_refresh {
            self.refresh_apply_state(engine, settings, platform);
        }
        if profile_submit && self.has_unsaved_changes(settings, platform) {
            self.apply_changes(engine, settings, platform, now_s);
        }

        if let Some(ref mut net) = self.network_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let _ = net.drain_and_step(scene, &self.theme, clipboard, rt, dispatcher, now_s);
        }

        let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::HubWindow) {
            let _ = sharing.step_hub_scene(&mut surf.scene, &mut engine.textures, now_ms);
        }

        // Step ToggleSwitch animations & Jelly surface transform
        if let Some(surf) = engine.surfaces.get_mut(&SurfaceRole::HubWindow) {
            let _ = self.switches.step_animations(&mut surf.scene, now_s);
            self.jelly.sync_to_scene(
                &mut engine.motion,
                &mut surf.scene,
                self.surface_node,
                settings,
                self.dialog_open.is_some(),
                self.visible,
                f64::from(self.client_size.0),
                f64::from(self.client_size.1),
            );
        }

        std::mem::take(&mut self.pending_actions)
    }
}

//! `SettingsWindow` Hub (`Holm.App/SettingsWindow.cs`, `NotchWindow.Settings.cs`,
//! `NotchWindow.Hub.cs`): 232px sidebar, custom glass/prism/aero frame, nav badges,
//! staged `Apply`/`Reset to defaults`, modal `ShowDialog`, `"jelly"` secret reveal & wobble.

pub mod color_picker_page;
pub mod design_page;
pub mod jelly;
pub mod social_shell;
pub mod start_page;
pub mod switches;
pub mod totp_settings_page;
pub mod updates_page;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::settings_lock::SettingsLock;
use holm_core::totp::TotpStore;
use holm_core::updates::update_service::UpdateRelease;
use holm_platform::{PlatformServices, UiDispatcher};
use holm_ui::display_list::{BoxShadow, Brush, Color32};
use holm_ui::text::{TextAlign, TextStyle, TextTrimming};
use holm_ui::{
    AeroScenery, BorderStyle, CursorKind, DesignDetail, DirtyFlags, DotMatrix, DotTextBlock,
    HubTheme, KeyCode, Look, Modifiers, NodeId, NodeKind, NodeTransform, PointerButton, PrismGlass,
    SantaHat, Scene, ScrollData, Snowfall, SurfaceRole, TextInputState, TextNodeData, UiEngine,
    WinterScene,
};
use taffy::prelude::*;

use crate::assets;
use crate::host::HostClipboard;
use crate::state::{AccountHooks, SharingHooks};
use crate::windows::notch::home::clear_children;
use crate::windows::notch::hot_key::HotKeyController;
use crate::windows::notch::language::{LanguagePageAction, LanguagePageController, tr};
use crate::windows::notch::totp::open_totp_store;
use crate::windows::qr_snip::QrSnipResult;
use crate::windows::settings::color_picker_page::{
    ColorPickerPageAction, ColorPickerPageController,
};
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
use crate::windows::settings::totp_settings_page::{
    TotpSettingsAction, TotpSettingsController,
};
use crate::windows::settings::updates_page::UpdatesPageController;
use crate::windows::shortcut_window::{
    ShortcutDialogEvent, ShortcutOutcome, ShortcutWindowController,
};

pub fn normalize_hub_page(key: &str) -> String {
    match key.trim().to_ascii_lowercase().as_str() {
        "settings" => "general".to_string(),
        "friends" => "chat".to_string(),
        "account" => "profile".to_string(),
        "messages" => "popouts".to_string(),
        "quiet" => "privacy".to_string(),
        "big_clock" => "start".to_string(),
        "language" | "lang" => "language".to_string(),
        "lock" | "settings_lock" => "lock".to_string(),
        "totp" | "authenticator" | "2fa" => "totp".to_string(),
        "color" | "color_picker" | "colorpicker" => "color".to_string(),
        "winter" => "winter".to_string(),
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
    ToggleMaximize,
    SettingsApplied,
    ResetNotchPosition,
    OpenColorPickerForDesign,
    OpenColorPickerForTool,
    OpenQrSnip,
    PickDesignFile,
    PickProfilePicture,
    PickTotpBackupFile,
    DesignSettingsSaved,
    TotpStoreChanged,
    ApplyShortcut(holm_platform::HotKeyCombo),
    RestartApp,
    AutoUpdatesToggled(bool),
    AvailableUpdateChanged(Option<UpdateRelease>),
    /// The update is with the installer: Holm closes so it can be replaced and started again.
    QuitForUpdate,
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
    Shortcut,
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
    BackClick,
    MaximizeClick,
    ApplyClick,
    ResetClick,
    DialogChoice(DialogKind, usize),
    HeaderDrag,
    UnlockSubmit,
    LockCloseClick,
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

/// Wrong settings passwords in a row, and the wait they earn
/// ([`SecurityGuards::progressive_lockout_delay`]).
#[derive(Default)]
struct UnlockThrottle {
    failures: i32,
    locked_until: Option<Instant>,
}

impl UnlockThrottle {
    /// The whole seconds left to wait, while a wait is on.
    fn wait_seconds(&self, now: Instant) -> Option<u64> {
        let left = self.locked_until?.checked_duration_since(now)?;
        (left > Duration::ZERO).then(|| (left.as_secs_f64().ceil() as u64).max(1))
    }

    fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Counts a wrong password; the seconds to wait when that starts a wait.
    fn failed(&mut self, now: Instant) -> Option<u64> {
        self.failures += 1;
        let delay = SecurityGuards::progressive_lockout_delay(self.failures);
        (delay > Duration::ZERO).then(|| {
            self.locked_until = Some(now + delay);
            delay.as_secs()
        })
    }
}

/// One for the app, as in the C# app: closing and reopening the window does not start over.
static UNLOCK_THROTTLE: Mutex<UnlockThrottle> = Mutex::new(UnlockThrottle {
    failures: 0,
    locked_until: None,
});

/// Counts one checked password; the seconds to wait when a wrong one starts a wait. Called where
/// the password is checked, not where the answer is shown: a window closed before the answer
/// came must not make the try free.
fn count_unlock_try(ok: bool) -> Option<u64> {
    let mut throttle = UNLOCK_THROTTLE.lock().unwrap_or_else(|e| e.into_inner());
    if ok {
        throttle.succeeded();
        None
    } else {
        throttle.failed(Instant::now())
    }
}

fn too_many_attempts(seconds: u64) -> String {
    crate::l10n::L10n::format_str(
        "Too many attempts. Try again in {0}s.",
        &[&seconds.to_string()],
    )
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
    /// Unapplied profile edits while another page is shown.
    pub profile_draft: Option<social_shell::ProfileDraft>,
    pub network_page: Option<NetworkPageController>,
    pub language_page: Option<crate::windows::notch::language::LanguagePageController>,
    pub totp_page: Option<totp_settings_page::TotpSettingsController>,
    pub color_page: Option<color_picker_page::ColorPickerPageController>,
    pub lock_page: Option<SettingsLockPageController>,
    pub shortcut_dialog: Option<crate::windows::shortcut_window::ShortcutWindowController>,
    pub dialog_open: Option<DialogKind>,
    pub active: bool,
    pub visible: bool,
    pub locked: bool,
    pub maximized: bool,
    pub normal_bounds: Option<(i32, i32, u32, u32)>,
    pub pending_page: Option<String>,
    pub history: Vec<String>,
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
    pub back_btn: NodeId,
    pub maximize_btn: NodeId,
    maximize_ic: NodeId,
    dialog_scrim: NodeId,
    dialog_card: NodeId,
    lock_overlay: Option<NodeId>,
    lock_pw_input: Option<NodeId>,
    lock_error_node: Option<NodeId>,
    /// The answer of a password check that runs on a worker thread.
    unlock_check: Option<std::sync::mpsc::Receiver<(bool, Option<u64>)>>,
    surface_corners: f32,
    surface_margin: f32,
    me_face_node: NodeId,
    me_face_text_node: NodeId,
    me_face_image_node: NodeId,
    me_name_node: NodeId,
    me_status_node: NodeId,
    /// The OS account name: the sidebar card's name until a profile name is set (C# `AccountName`).
    me_account_name: String,
    /// The texture of the profile picture and the picture it shows.
    me_picture: Option<(holm_ui::TextureId, String)>,
    client_size: (f32, f32),
    last_header_click_s: f64,
    last_totp_unix_s: i64,
    totp_store: Option<std::sync::Arc<holm_core::totp::TotpStore>>,
    events: Arc<Mutex<Vec<HubInternalEvent>>>,
    pending_actions: Vec<HubAction>,
    brand_hat: NodeId,
    winter_fx: Snowfall,
    winter_fx_node: NodeId,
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
        Self::build_with_store(
            engine,
            settings,
            platform,
            sharing,
            account,
            initial_page,
            available_update,
            work_height,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_with_store(
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        initial_page: Option<&str>,
        available_update: Option<UpdateRelease>,
        work_height: f32,
        totp_store: Option<Arc<TotpStore>>,
    ) -> Self {
        let look = Look::from_settings(settings);
        let theme = HubTheme::from_look(look.clone());
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut geom = theme.settings_shell_geometry(work_height);
        // The Win32 hub is not truly transparent (DWM fills see-through pixels with the white frame
        // colour), so the card fills the window; Windows 11 rounds it and draws the shadow itself.
        #[cfg(windows)]
        {
            geom.outer_margin = 0.0;
            geom.shadow = None;
            if !theme.look.prism {
                geom.corners = 0.0;
            }
        }
        let groups = build_settings_groups(platform);
        let me_account_name = Some(platform.identity.account_name())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "You".to_string());
        let events = Arc::new(Mutex::new(Vec::new()));
        let jelly = JellyController::new();
        JellyController::init_springs(&mut engine.motion);
        let winter_fx = Snowfall::new(&look)
            .with_corner_radius(geom.corners)
            .with_light_inset(70.0);

        let initial = initial_page
            .map(normalize_hub_page)
            .unwrap_or_else(|| "general".to_string());
        let is_locked = settings.settings_lock_enabled
            && settings
                .settings_lock_hash
                .as_deref()
                .is_some_and(|h| !h.is_empty());

        let (
            surface_node,
            nav_items,
            page_title_host,
            page_subtitle_node,
            page_host,
            footer_node,
            apply_btn,
            back_btn,
            maximize_btn,
            maximize_ic,
            dialog_scrim,
            dialog_card,
            lock_overlay,
            lock_pw_input,
            lock_error_node,
            me_face_node,
            me_face_text_node,
            me_face_image_node,
            me_name_node,
            me_status_node,
            brand_hat,
            winter_fx_node,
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
                    // Grow and stretch instead of 100 % size, so the margin fits inside the window.
                    flex_grow: 1.0,
                    flex_basis: length(0.0),
                    min_size: Size {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(geom.outer_margin),
                        top: length(geom.outer_margin),
                        right: length(geom.outer_margin),
                        bottom: length(geom.outer_margin),
                    },
                    display: if is_locked {
                        Display::None
                    } else {
                        Display::Flex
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
            // December Santa hat on the brand icon, mirrored (C# `_brandHat`, SettingsWindow.cs).
            let brand_hat = scene.add_node(
                notch_icon,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(-8.0),
                        top: length(-15.0),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(38.0),
                        height: length(25.0),
                    },
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(SantaHat)),
            );
            scene.set_transform(
                brand_hat,
                NodeTransform {
                    scale: [-1.0, 1.0],
                    ..NodeTransform::default()
                },
            );
            if let Some(n) = scene.nodes.get_mut(brand_hat) {
                n.handlers.transparent_to_hit = true;
            }
            scene.set_visible(brand_hat, false);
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
                .unwrap_or(&me_account_name);
            let me_status = settings
                .profile_status
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Set a status");
            let me_color = settings
                .profile_color
                .as_deref()
                .and_then(Designs::try_color)
                .unwrap_or_else(|| social_shell::avatar_color(me_name));
            let me_rank = holm_core::sharing::DevRanks::of(sharing.my_public_key().as_deref());

            // Tooltips take the design's raised surface, so light designs stay readable.
            scene.tooltip_look = holm_ui::TooltipLook {
                fill: theme.raised,
                ink: Look::ink_on_color(theme.raised),
                edge: theme.line,
            };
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
            scene.set_tooltip(me_card, Some("Edit your profile"));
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
                    // Developers and admins wear their rank's ring (C# `HubTheme.Ringed`).
                    border: crate::social::chat_ui::rank_border_style(&theme, me_rank, 36.0),
                    radii: [18.0; 4],
                    shadow: None,
                },
            );
            let me_face_img = scene.add_node(
                me_face,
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
                NodeKind::Image(holm_ui::ImageNodeData {
                    texture: holm_ui::TextureId(0),
                    intrinsic_size: [36.0, 36.0],
                    uv: holm_ui::display_list::Rect::new(0.0, 0.0, 1.0, 1.0),
                    tint: Color32::WHITE,
                    filter: holm_ui::TextureFilter::Linear,
                    radii: [18.0; 4],
                }),
            );
            scene.set_visible(me_face_img, false);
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
            // The name, then the rank's badge right after it (C# `HubTheme.WithRank`).
            let me_name_row = scene.add_node(
                me_words,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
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
            let me_name_node = scene.add_node(
                me_name_row,
                Style {
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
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
            let me_badge =
                crate::social::chat_ui::add_rank_badge(scene, me_name_row, &theme, me_rank);
            for nid in [me_face, me_face_t, me_face_img, me_words, me_name_row, me_name_node, me_status_node]
                .into_iter()
                .chain(me_badge)
            {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    n.handlers.transparent_to_hit = true;
                }
            }

            // Scrollable Nav Stack
            let nav_scroll = scene.add_node(
                sidebar,
                Style {
                    flex_direction: FlexDirection::Column,
                    // Takes the height left under the header; 100 % would run past the window.
                    flex_grow: 1.0,
                    flex_basis: length(0.0),
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    min_size: Size {
                        width: length(0.0),
                        height: length(0.0),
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
                "",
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
                "",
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
                "totp",
                '\u{E8D7}',
                "Authenticator",
                "Two-factor codes, screen QR scanner and backup import",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "network",
                '\u{E701}',
                "Wi-Fi",
                "Speed test and connection details",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "color",
                '\u{EF3C}',
                "Color picker",
                "Pick a color from the screen and copy its hex code",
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
            add_nav(
                scene,
                &mut nav_items,
                "language",
                '\u{E774}',
                "Language",
                "The language Holm speaks.",
                false,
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
                "Arrange sections and tools.",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "design",
                '\u{E790}',
                "Design",
                "Theme and accent colour.",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "lock",
                '\u{E72E}',
                "Settings lock",
                "Protect Holm Settings with a password",
                false,
            );
            add_nav(
                scene,
                &mut nav_items,
                "updates",
                '\u{E896}',
                "Updates",
                "",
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
            let back_btn = scene.add_node(
                header,
                Style {
                    size: Size {
                        width: length(30.0),
                        height: length(30.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(3.0),
                        right: length(12.0),
                        bottom: length(0.0),
                    },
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
            scene.set_tooltip(back_btn, Some("Back (Esc)"));
            let back_ic = scene.add_node(
                back_btn,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E72B}',
                    size: 12.0,
                    color: look.ink,
                },
            );
            if let Some(n) = scene.nodes.get_mut(back_ic) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_bk = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(back_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                    ev.handled = true;
                }));
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_bk
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::BackClick);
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

            let window_btns = scene.add_node(
                header,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(6.0),
                        height: length(0.0),
                    },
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
            let maximize_btn = scene.add_node(
                window_btns,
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
            scene.set_tooltip(maximize_btn, Some("Maximize / Restore"));
            let max_ic = scene.add_node(
                maximize_btn,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E740}',
                    size: 11.0,
                    color: look.ink,
                },
            );
            if let Some(n) = scene.nodes.get_mut(max_ic) {
                n.handlers.transparent_to_hit = true;
            }
            let ev_max = Arc::clone(&events);
            if let Some(n) = scene.nodes.get_mut(maximize_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                    ev.handled = true;
                }));
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_max
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(HubInternalEvent::MaximizeClick);
                }));
            }

            let close_btn = scene.add_node(
                window_btns,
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
            scene.set_tooltip(close_btn, Some("Close (Esc)"));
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
                    // Takes the height left under the header; 100 % would run past the window.
                    flex_grow: 1.0,
                    flex_basis: length(0.0),
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    min_size: Size {
                        width: length(0.0),
                        height: length(0.0),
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

            // Window-wide winter snow, trim and lights (C# `_winterEffects`), off until December.
            let winter_fx_node = scene.add_node(
                surface_node,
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
                NodeKind::Custom(Box::new(winter_fx.clone())),
            );
            if let Some(n) = scene.nodes.get_mut(winter_fx_node) {
                n.handlers.transparent_to_hit = true;
            }
            scene.set_visible(winter_fx_node, false);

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

            let (lock_overlay, lock_pw_input, lock_error_node) = if is_locked {
                let lock_overlay = scene.add_node(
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
                let lock_close_btn = scene.add_node(
                    lock_overlay,
                    Style {
                        position: Position::Absolute,
                        inset: taffy::Rect {
                            left: auto(),
                            top: length(18.0),
                            right: length(22.0),
                            bottom: auto(),
                        },
                        size: Size {
                            width: length(30.0),
                            height: length(30.0),
                        },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(theme.card.clone()),
                        border: None,
                        radii: [15.0; 4],
                        shadow: None,
                    },
                );
                scene.set_tooltip(lock_close_btn, Some("Close (Esc)"));
                let lc_ic = scene.add_node(
                    lock_close_btn,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: '\u{E711}',
                        size: 11.0,
                        color: look.ink,
                    },
                );
                if let Some(n) = scene.nodes.get_mut(lc_ic) {
                    n.handlers.transparent_to_hit = true;
                }
                let ev_lcls = Arc::clone(&events);
                if let Some(n) = scene.nodes.get_mut(lock_close_btn) {
                    n.cursor = CursorKind::Pointer;
                    n.handlers.on_click = Some(Arc::new(move |_, ev| {
                        ev.handled = true;
                        ev_lcls
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::LockCloseClick);
                    }));
                }

                let lock_card = scene.add_node(
                    lock_overlay,
                    Style {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::CENTER,
                        padding: taffy::Rect {
                            left: length(28.0),
                            top: length(26.0),
                            right: length(28.0),
                            bottom: length(26.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(theme.card.clone()),
                        border: Some(BorderStyle {
                            brush: Brush::Solid(theme.edge),
                            width: 1.0,
                        }),
                        radii: [theme.round(16.0) as f32; 4],
                        shadow: None,
                    },
                );
                let badge = scene.add_node(
                    lock_card,
                    Style {
                        size: Size {
                            width: length(48.0),
                            height: length(48.0),
                        },
                        justify_content: JustifyContent::CENTER,
                        align_items: AlignItems::CENTER,
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(12.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Container {
                        bg: Some(theme.action_surface.clone()),
                        border: Some(BorderStyle {
                            brush: Brush::Solid(theme.edge),
                            width: 1.0,
                        }),
                        radii: [24.0; 4],
                        shadow: None,
                    },
                );
                scene.add_node(
                    badge,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: '\u{E72E}',
                        size: 20.0,
                        color: theme.accent,
                    },
                );
                scene.add_node(
                    lock_card,
                    Style {
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(6.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        tr("Settings locked"),
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 20.0,
                            weight: 600,
                            color: look.ink,
                            align: TextAlign::Center,
                            ..TextStyle::default()
                        },
                    ))),
                );
                scene.add_node(
                    lock_card,
                    Style {
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(14.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        tr("Enter your password to open Holm Settings."),
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 13.0,
                            color: theme.dim,
                            align: TextAlign::Center,
                            ..TextStyle::default()
                        },
                    ))),
                );
                let ft = theme.field_tokens();
                let lock_pw_box = scene.add_node(
                    lock_card,
                    Style {
                        size: Size {
                            width: length(280.0),
                            height: length(36.0),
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
                let lock_pw_input = scene.add_node(
                    lock_pw_box,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: auto(),
                        },
                        ..Default::default()
                    },
                    NodeKind::TextInput(TextInputState {
                        placeholder: tr("Password").to_string(),
                        password_char: Some('•'),
                        multiline: false,
                        submit_on_enter: true,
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
                let ev_lsub = Arc::clone(&events);
                if let Some(n) = scene.nodes.get_mut(lock_pw_input) {
                    n.handlers.on_submit = Some(Arc::new(move |_, _| {
                        ev_lsub
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::UnlockSubmit);
                    }));
                }
                let lock_error_node = scene.add_node(
                    lock_card,
                    Style {
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(8.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        display: Display::None,
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "",
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 12.0,
                            color: theme.red,
                            align: TextAlign::Center,
                            ..TextStyle::default()
                        },
                    ))),
                );
                let lock_btns = scene.add_node(
                    lock_card,
                    Style {
                        flex_direction: FlexDirection::Row,
                        gap: Size {
                            width: length(10.0),
                            height: length(0.0),
                        },
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(16.0),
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
                let ev_lcan = Arc::clone(&events);
                make_action_button(
                    scene,
                    lock_btns,
                    &theme,
                    tr("Close"),
                    false,
                    taffy::Rect::zero(),
                    Arc::new(move || {
                        ev_lcan
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::LockCloseClick);
                    }),
                );
                let ev_lun = Arc::clone(&events);
                make_action_button(
                    scene,
                    lock_btns,
                    &theme,
                    tr("Unlock"),
                    true,
                    taffy::Rect::zero(),
                    Arc::new(move || {
                        ev_lun
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(HubInternalEvent::UnlockSubmit);
                    }),
                );
                scene.set_focus(Some(lock_pw_input));
                (Some(lock_overlay), Some(lock_pw_input), Some(lock_error_node))
            } else {
                (None, None, None)
            };

            (
                surface_node,
                nav_items,
                page_title_host,
                page_subtitle_node,
                page_host,
                footer_node,
                apply_btn,
                back_btn,
                maximize_btn,
                max_ic,
                dialog_scrim,
                dialog_card,
                lock_overlay,
                lock_pw_input,
                lock_error_node,
                me_face,
                me_face_t,
                me_face_img,
                me_name_node,
                me_status_node,
                brand_hat,
                winter_fx_node,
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
            profile_draft: None,
            network_page: None,
            language_page: None,
            totp_page: None,
            color_page: None,
            lock_page: None,
            shortcut_dialog: None,
            dialog_open: None,
            active: true,
            visible: true,
            locked: is_locked,
            maximized: false,
            normal_bounds: None,
            pending_page: if is_locked {
                Some(initial.clone())
            } else {
                None
            },
            history: Vec::new(),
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
            back_btn,
            maximize_btn,
            maximize_ic,
            dialog_scrim,
            dialog_card,
            lock_overlay,
            lock_pw_input,
            lock_error_node,
            unlock_check: None,
            surface_corners: geom.corners,
            surface_margin: geom.outer_margin,
            me_face_node,
            me_face_text_node,
            me_face_image_node,
            me_name_node,
            me_status_node,
            me_account_name,
            me_picture: None,
            client_size: (geom.width, geom.height),
            last_header_click_s: -10.0,
            last_totp_unix_s: 0,
            totp_store,
            events,
            pending_actions: Vec::new(),
            brand_hat,
            winter_fx,
            winter_fx_node,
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
        if !is_locked {
            win.navigate_with_history(
                engine,
                &initial,
                settings,
                platform,
                sharing,
                account,
                available_update,
                0.0,
                false,
            );
        }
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
        now_s: f64,
    ) {
        self.navigate_with_history(
            engine,
            key,
            settings,
            platform,
            sharing,
            account,
            available_update,
            now_s,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn navigate_with_history(
        &mut self,
        engine: &mut UiEngine,
        key: &str,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        _now_s: f64,
        record_history: bool,
    ) {
        let target = if self.nav_items.iter().any(|n| n.key == key) {
            key.to_string()
        } else {
            normalize_hub_page(key)
        };
        if self.locked {
            self.pending_page = Some(target);
            return;
        }
        if record_history && !self.current_page.is_empty() && self.current_page != target {
            self.history.push(self.current_page.clone());
        }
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
        if let Some(mut p) = self.profile_page.take() {
            p.release_texture(&mut engine.textures);
            if let Some(d) = p.take_draft() {
                self.profile_draft = Some(d);
            }
        }
        self.network_page = None;
        self.language_page = None;
        self.totp_page = None;
        self.color_page = None;
        self.lock_page = None;

        let nav_meta = self
            .nav_items
            .iter()
            .find(|n| n.key == target)
            .cloned();
        let Some(meta) = nav_meta else {
            return;
        };

        self.current_page = target.clone();

        // The back button names the page it goes back to (C# `SettingsWindow` back tooltip).
        let back_tip = self
            .history
            .last()
            .and_then(|k| self.nav_items.iter().find(|n| &n.key == k))
            .map_or_else(
                || "Back (Esc)".to_string(),
                |n| {
                    crate::l10n::L10n::format_str(
                        "Back to {0} (Alt+Left)",
                        &[&crate::l10n::L10n::t(&n.title)],
                    )
                },
            );
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            scene.set_scroll_offset(self.page_host, 0.0, 0.0);
            scene.set_tooltip(self.back_btn, Some(&back_tip));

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
                        let mut p = p;
                        if let Some(d) = self.profile_draft.take() {
                            p.restore_draft(scene, &self.theme, d);
                        }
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
                    "language" => {
                        let lp = LanguagePageController::build(
                            scene,
                            self.page_host,
                            settings,
                            &self.theme,
                        );
                        self.language_page = Some(lp);
                    }
                    "totp" => {
                        let store = self.totp_store.clone().unwrap_or_else(|| {
                            open_totp_store(
                                &holm_core::diag::Diag::folder(),
                                Arc::clone(&platform.identity),
                            )
                        });
                        let unix_s = jiff::Timestamp::now().as_second();
                        let now_ms = (_now_s.max(0.0) * 1000.0).round() as i64;
                        self.last_totp_unix_s = unix_s;
                        let tp = TotpSettingsController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            store,
                            unix_s,
                            now_ms,
                        );
                        self.totp_page = Some(tp);
                    }
                    "color" => {
                        let cp = ColorPickerPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                        );
                        self.color_page = Some(cp);
                    }
                    "lock" => {
                        let sp = SettingsLockPageController::build(
                            scene,
                            self.page_host,
                            &self.theme,
                            settings,
                        );
                        self.lock_page = Some(sp);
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
            || self.profile_draft.is_some()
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

    pub fn show_shortcut_dialog(&mut self, engine: &mut UiEngine, settings: &AppSettings) {
        self.typed_secret.clear();
        self.dialog_open = Some(DialogKind::Shortcut);
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        scene.set_focus(None);
        scene.set_pointer_capture(None);
        if let Some(sn) = scene.nodes.get_mut(self.surface_node) {
            sn.hit_test_visible = false;
        }
        clear_children(scene, self.dialog_card);
        let ctrl = ShortcutWindowController::build(
            scene,
            self.dialog_card,
            &self.theme,
            HotKeyController::shortcut(settings),
        );
        self.shortcut_dialog = Some(ctrl);
        scene.set_visible(self.dialog_scrim, true);
    }

    pub fn hide_dialog(&mut self, engine: &mut UiEngine) {
        self.dialog_open = None;
        self.shortcut_dialog = None;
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

    /// The window's own pictures (the sidebar face, the profile page's) go with it.
    pub fn release_textures(&mut self, textures: &mut holm_ui::TextureStore) {
        if let Some((id, _)) = self.me_picture.take() {
            textures.remove(id);
        }
        if let Some(ref mut p) = self.profile_page {
            p.release_texture(textures);
        }
    }

    pub fn show_which_friend_code_dialog(&mut self, engine: &mut UiEngine) {
        self.show_dialog(
            engine,
            HubDialogSpec {
                kind: DialogKind::WhichFriendCode,
                title: "Which friend code?".to_string(),
                message: "Choose one code for all devices. If you use your account code, friends who only have the local code can add you again.".to_string(),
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
        if let Some(d) = self.profile_draft.take() {
            d.apply_to(settings);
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

    pub fn refresh_me_card(&mut self, engine: &mut UiEngine, settings: &AppSettings) {
        let name = settings
            .profile_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.me_account_name)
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
            .unwrap_or_else(|| social_shell::avatar_color(&name));
        // The picture covers the initials (C# `ProfileEditor.PictureBrush`).
        let picture = settings
            .profile_picture
            .as_deref()
            .filter(|b| !b.is_empty())
            .and_then(|b64| {
                if self.me_picture.as_ref().is_some_and(|(_, shown)| shown == b64) {
                    return self.me_picture.as_ref().map(|(id, _)| *id);
                }
                let (w, h, rgba) = social_shell::decode_profile_picture_rgba(b64)?;
                let id = self
                    .me_picture
                    .as_ref()
                    .map_or_else(social_shell::alloc_profile_texture_id, |(id, _)| *id);
                engine.textures.insert_rgba_straight(id, w, h, &rgba);
                self.me_picture = Some((id, b64.to_string()));
                Some(id)
            });
        if picture.is_none()
            && let Some((id, _)) = self.me_picture.take()
        {
            engine.textures.remove(id);
        }
        let initials = if picture.is_some() { String::new() } else { initials_of(&name) };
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
            if let Some(n) = scene.nodes.get_mut(self.me_face_image_node)
                && let NodeKind::Image(ref mut img) = n.kind
                && let Some(id) = picture
            {
                img.texture = id;
                scene.mark_dirty(self.me_face_image_node, DirtyFlags::PAINT);
            }
            scene.set_visible(self.me_face_image_node, picture.is_some());
            // The person's own name and status show as typed; the fallbacks are translated.
            for (node, verbatim) in [
                (self.me_name_node, true),
                (self.me_status_node, settings.profile_status.as_deref().is_some_and(|s| !s.trim().is_empty())),
            ] {
                if let Some(n) = scene.nodes.get_mut(node)
                    && let NodeKind::Text(ref mut td) = n.kind
                    && td.verbatim != verbatim
                {
                    td.verbatim = verbatim;
                    td.cached_layout = None;
                    scene.mark_dirty(node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
                }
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

    /// Friends pages re-render their lists in place, as C# does: a rebuild would wipe typed
    /// text, scroll position, pending results and restart loads (offline Add page looped).
    /// The profile editor itself was already re-synced by `refresh_from_settings`.
    pub fn refresh_social_page_if_open(&mut self, sharing: &mut dyn SharingHooks) {
        if matches!(
            self.current_page.as_str(),
            "activity" | "achievements" | "add" | "profile"
        ) {
            sharing.refresh_hub_social_page();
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

    #[allow(clippy::too_many_arguments)]
    pub fn go_back(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        now_s: f64,
    ) -> bool {
        if self.locked {
            self.pending_actions.push(HubAction::Close);
            return false;
        }
        if let Some(prev) = self.history.pop() {
            self.navigate_with_history(
                engine,
                &prev,
                settings,
                platform,
                sharing,
                account,
                available_update,
                now_s,
                false,
            );
            true
        } else {
            self.request_close(engine, settings, platform);
            false
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn unlock_with_password(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        password: &str,
        now_s: f64,
    ) -> bool {
        if !self.locked {
            return true;
        }
        if self.show_unlock_wait(engine) {
            return false;
        }
        let ok = SettingsLock::verify(settings.settings_lock_hash.as_deref(), Some(password));
        let lockout = count_unlock_try(ok);
        self.finish_unlock(
            engine,
            settings,
            platform,
            sharing,
            account,
            available_update,
            ok,
            lockout,
            now_s,
        )
    }

    /// Shows how long to wait after too many wrong passwords; false when a try is allowed now.
    fn show_unlock_wait(&mut self, engine: &mut UiEngine) -> bool {
        let waiting = UNLOCK_THROTTLE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .wait_seconds(Instant::now());
        let Some(wait_seconds) = waiting else {
            return false;
        };
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
            && let Some(err_id) = self.lock_error_node
        {
            scene.set_text(err_id, too_many_attempts(wait_seconds));
            scene.set_visible(err_id, true);
        }
        true
    }

    /// Checks the password on a worker thread, as C# 2.9.2's Task.Run: PBKDF2 with 600,000 rounds
    /// would stall the window. `step` picks the answer up.
    pub fn begin_unlock(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        dispatcher: Arc<dyn UiDispatcher>,
        password: String,
    ) {
        if !self.locked || self.unlock_check.is_some() || self.show_unlock_wait(engine) {
            return;
        }
        let hash = settings.settings_lock_hash.clone();
        let (answer, check) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ok = SettingsLock::verify(hash.as_deref(), Some(&password));
            let _ = answer.send((ok, count_unlock_try(ok)));
            // Nothing to run: this only wakes the UI thread so that `step` reads the answer.
            dispatcher.post(Box::new(|| {}));
        });
        self.unlock_check = Some(check);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_unlock(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        account: &mut dyn AccountHooks,
        available_update: Option<UpdateRelease>,
        ok: bool,
        lockout: Option<u64>,
        now_s: f64,
    ) -> bool {
        if ok {
            self.locked = false;
            if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
                if let Some(overlay) = self.lock_overlay.take() {
                    scene.remove_node(overlay);
                }
                self.lock_pw_input = None;
                self.lock_error_node = None;
                scene.set_visible(self.surface_node, true);
            }
            if let Some(pending) = self.pending_page.take() {
                self.navigate_with_history(
                    engine,
                    &pending,
                    settings,
                    platform,
                    sharing,
                    account,
                    available_update,
                    now_s,
                    false,
                );
            }
            // Focus came while locked and `on_focus_changed` skipped this: the open chat now
            // counts as read and GIFs play again (C# `Reading` checks `IsLocked`).
            if self.active {
                sharing.set_hub_active(true, (now_s.max(0.0) * 1000.0).round() as u64);
                if self.current_page == "chat" {
                    sharing.on_hub_page_shown("chat");
                }
            }
            self.refresh_badges(engine, sharing);
            true
        } else {
            if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
                if let Some(err_id) = self.lock_error_node {
                    match lockout {
                        Some(seconds) => scene.set_text(err_id, too_many_attempts(seconds)),
                        None => scene.set_text(err_id, tr("Incorrect password.")),
                    }
                    scene.set_visible(err_id, true);
                }
                if let Some(pw_id) = self.lock_pw_input {
                    if let Some(n) = scene.nodes.get_mut(pw_id)
                        && let NodeKind::TextInput(ref mut inp) = n.kind
                    {
                        let len = inp.text.len();
                        inp.selection_anchor = if len > 0 { Some(0) } else { None };
                        inp.caret_index = len;
                        scene.mark_dirty(pw_id, DirtyFlags::PAINT);
                    }
                    scene.set_focus(Some(pw_id));
                }
            }
            false
        }
    }

    pub fn set_maximized(&mut self, engine: &mut UiEngine, maximized: bool) {
        self.maximized = maximized;
        let margin = if maximized { 0.0 } else { self.surface_margin };
        let corners = if maximized { 0.0 } else { self.surface_corners };
        if let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) {
            for nid in std::iter::once(self.surface_node)
                .chain(std::iter::once(self.dialog_scrim))
                .chain(self.lock_overlay)
            {
                if let Some(n) = scene.nodes.get_mut(nid) {
                    let mut st = n.style.clone();
                    // The surface is in the flow: its margin places it, an inset would shift it again.
                    if nid != self.surface_node {
                        st.inset = taffy::Rect {
                            left: length(margin),
                            top: length(margin),
                            right: length(margin),
                            bottom: length(margin),
                        };
                    }
                    if nid == self.surface_node {
                        st.margin = taffy::Rect {
                            left: length(margin),
                            top: length(margin),
                            right: length(margin),
                            bottom: length(margin),
                        };
                    }
                    scene.set_style(nid, st);
                    if let Some(node) = scene.nodes.get_mut(nid)
                        && let NodeKind::Container { ref mut radii, .. } = node.kind
                    {
                        *radii = [corners; 4];
                    }
                    scene.mark_dirty(nid, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
                }
            }
            if let Some(n) = scene.nodes.get_mut(self.maximize_ic)
                && let NodeKind::Icon {
                    ref mut codepoint, ..
                } = n.kind
            {
                *codepoint = '\u{E740}';
                scene.mark_dirty(self.maximize_ic, DirtyFlags::PAINT);
            }
        }
        if self.theme.look.prism {
            let scale = engine
                .surfaces
                .get(&SurfaceRole::HubWindow)
                .map(|s| s.scale)
                .unwrap_or(1.0);
            engine.set_rounded_window_region(
                SurfaceRole::HubWindow,
                (f64::from(corners) * scale).round() as i32,
            );
        }
    }

    pub fn refresh_general_shortcut_help(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        let Some(&general_host) = self.group_pages.get("general") else {
            return;
        };
        let Some(general_def) = self.groups.iter().find(|g| g.id == "general").cloned() else {
            return;
        };
        let autostart_enabled = platform.autostart.is_enabled();
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        self.switches.rows.retain(|r| r.group_id != "general");
        clear_children(scene, general_host);
        build_group_page(
            scene,
            general_host,
            &general_def,
            &self.theme,
            settings,
            autostart_enabled,
            &mut self.switches,
        );
        self.refresh_apply_state(engine, settings, platform);
    }

    pub fn apply_picked_tool_color(
        &mut self,
        engine: &mut UiEngine,
        hex: &str,
        copied: bool,
    ) -> bool {
        let Some(ref mut cp) = self.color_page else {
            return false;
        };
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return false;
        };
        cp.apply_picked(scene, &self.theme, hex, copied);
        true
    }

    pub fn apply_qr_snip_result(
        &mut self,
        engine: &mut UiEngine,
        res: QrSnipResult,
        unix_s: i64,
        now_ms: i64,
    ) -> bool {
        let Some(ref mut tp) = self.totp_page else {
            return false;
        };
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return false;
        };
        tp.apply_qr_snip_result(scene, &self.theme, res, unix_s, now_ms)
    }

    pub fn request_close(
        &mut self,
        engine: &mut UiEngine,
        settings: &AppSettings,
        platform: &PlatformServices,
    ) {
        if self.locked {
            self.pending_actions.push(HubAction::Close);
            return;
        }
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
        if self.locked {
            if key == KeyCode::Escape {
                self.pending_actions.push(HubAction::Close);
            }
            return;
        }

        if self.dialog_open == Some(DialogKind::Shortcut)
            && let Some(ref mut sd) = self.shortcut_dialog
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
            && let Some(outcome) = sd.on_key_down(scene, key, modifiers)
        {
            self.hide_dialog(engine);
            if let ShortcutOutcome::Picked(combo) = outcome {
                self.pending_actions.push(HubAction::ApplyShortcut(combo));
            }
            return;
        }

        if key == KeyCode::Left
            && modifiers.contains(Modifiers::ALT)
            && self.dialog_open.is_none()
        {
            self.events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(HubInternalEvent::BackClick);
            return;
        }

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
        if self.locked || self.current_page != "general" || self.dialog_open.is_some() {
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
        if self.locked {
            if focused
                && let Some(pw_id) = self.lock_pw_input
                && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
            {
                scene.set_focus(Some(pw_id));
            }
            return;
        }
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
            // A maximized window fills the work area: square corners, as `set_maximized`.
            let corners = if self.maximized { 0.0 } else { f64::from(geom.corners) };
            engine.set_rounded_window_region(
                SurfaceRole::HubWindow,
                (corners * scale).round() as i32,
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

    /// The December hat and the window-wide snow scene (C# `SetWinterAppearance`); called every step.
    pub fn set_winter_appearance(
        &mut self,
        engine: &mut UiEngine,
        winter: WinterScene,
        show_hat: bool,
        now_s: f64,
    ) {
        let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow) else {
            return;
        };
        let winter = if self.visible { winter } else { WinterScene::default() };
        if scene.nodes.get(self.brand_hat).is_some_and(|n| n.visible != show_hat) {
            scene.set_visible(self.brand_hat, show_hat);
        }
        if self.winter_fx.scene() != winter {
            self.winter_fx.set_scene(winter);
            scene.set_visible(self.winter_fx_node, winter.is_visible());
            scene.mark_dirty(self.winter_fx_node, DirtyFlags::PAINT);
        }
        let h = scene
            .nodes
            .get(self.winter_fx_node)
            .map(|n| n.window_rect.height)
            .unwrap_or(0.0);
        if self.winter_fx.step(now_s, h) {
            scene.mark_dirty(self.winter_fx_node, DirtyFlags::PAINT);
        }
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
        if let Some(check) = self.unlock_check.as_ref() {
            match check.try_recv() {
                Ok((ok, lockout)) => {
                    self.unlock_check = None;
                    self.finish_unlock(
                        engine,
                        settings,
                        platform,
                        sharing,
                        account,
                        available_update.clone(),
                        ok,
                        lockout,
                        now_s,
                    );
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.unlock_check = None,
            }
        }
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
                SwitchEvent::ChangeShortcut => {
                    self.show_shortcut_dialog(engine, settings);
                }
            }
        }

        if self.dialog_open == Some(DialogKind::Shortcut)
            && let Some(ref sd) = self.shortcut_dialog
        {
            for sev in sd.drain_events() {
                match sev {
                    ShortcutDialogEvent::CancelClicked => {
                        self.hide_dialog(engine);
                    }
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
                HubInternalEvent::BackClick => {
                    self.go_back(
                        engine,
                        settings,
                        platform,
                        sharing,
                        account,
                        available_update.clone(),
                        now_s,
                    );
                }
                HubInternalEvent::MaximizeClick => {
                    self.pending_actions.push(HubAction::ToggleMaximize);
                }
                HubInternalEvent::ApplyClick => {
                    self.apply_changes(engine, settings, platform, now_s);
                }
                HubInternalEvent::ResetClick => {
                    self.show_reset_dialog(engine);
                }
                HubInternalEvent::HeaderDrag => {
                    if (now_s - self.last_header_click_s).abs() <= 0.40 {
                        self.last_header_click_s = -10.0;
                        self.pending_actions.push(HubAction::ToggleMaximize);
                    } else {
                        self.last_header_click_s = now_s;
                        // Dragging a maximized hub restores it first, as Windows does.
                        if self.maximized {
                            self.pending_actions.push(HubAction::ToggleMaximize);
                        }
                        self.pending_actions.push(HubAction::BeginMoveDrag);
                    }
                }
                HubInternalEvent::LockCloseClick => {
                    self.pending_actions.push(HubAction::Close);
                }
                HubInternalEvent::UnlockSubmit => {
                    let entered = self
                        .lock_pw_input
                        .and_then(|pw_id| {
                            engine
                                .scene(SurfaceRole::HubWindow)
                                .and_then(|s| s.nodes.get(pw_id))
                        })
                        .and_then(|n| match &n.kind {
                            NodeKind::TextInput(t) => Some(t.text.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    self.begin_unlock(engine, settings, Arc::clone(&dispatcher), entered);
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
            let (auto_changed, avail_changed, installed) = up.drain_and_step(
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
            if installed {
                self.pending_actions.push(HubAction::QuitForUpdate);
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

        if let Some(ref mut lp) = self.language_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let (lang_changed, lang_actions) = lp.drain_and_apply(scene, settings, &self.theme);
            if lang_changed {
                self.pending_actions.push(HubAction::SettingsApplied);
            }
            for act in lang_actions {
                if let LanguagePageAction::RestartRequested = act {
                    self.pending_actions.push(HubAction::RestartApp);
                }
            }
        }

        if let Some(ref mut tp) = self.totp_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            let unix_s = jiff::Timestamp::now().as_second();
            let now_ms_i64 = (now_s.max(0.0) * 1000.0).round() as i64;
            let (changed, t_actions) =
                tp.drain_and_apply(scene, &self.theme, clipboard, unix_s, now_ms_i64);
            if changed {
                self.pending_actions.push(HubAction::TotpStoreChanged);
            }
            for act in t_actions {
                match act {
                    TotpSettingsAction::StartQrSnip => {
                        self.pending_actions.push(HubAction::OpenQrSnip);
                    }
                    TotpSettingsAction::PickBackupFile => {
                        self.pending_actions.push(HubAction::PickTotpBackupFile);
                    }
                }
            }
            if unix_s != self.last_totp_unix_s {
                self.last_totp_unix_s = unix_s;
                tp.tick_codes(scene, &self.theme, unix_s, now_ms_i64);
            }
        }

        if let Some(ref mut cp) = self.color_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
        {
            for act in cp.drain_and_apply(scene, &self.theme, clipboard) {
                match act {
                    ColorPickerPageAction::StartScreenPick => {
                        self.pending_actions.push(HubAction::OpenColorPickerForTool);
                    }
                }
            }
        }

        if let Some(ref mut lock_page) = self.lock_page
            && let Some(scene) = engine.scene_mut(SurfaceRole::HubWindow)
            && lock_page.drain_and_apply(scene, &self.theme, settings)
        {
            self.pending_actions.push(HubAction::SettingsApplied);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsLockPageEvent {
    Enable,
    Change,
    Disable,
}

/// Settings Lock configuration page (`SettingsWindow.Settings.cs` `SettingsLockPage`).
pub struct SettingsLockPageController {
    pub root: NodeId,
    cur_pw_input: Option<NodeId>,
    pw1_input: NodeId,
    pw2_input: NodeId,
    err_node: NodeId,
    events: Arc<Mutex<Vec<SettingsLockPageEvent>>>,
}

impl SettingsLockPageController {
    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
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
        let mut ctrl = Self {
            root,
            cur_pw_input: None,
            pw1_input: NodeId::default(),
            pw2_input: NodeId::default(),
            err_node: NodeId::default(),
            events,
        };
        ctrl.rebuild(scene, theme, settings, None);
        ctrl
    }

    pub fn rebuild(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &AppSettings,
        notice: Option<&str>,
    ) {
        clear_children(scene, self.root);
        let look = &theme.look;
        let font = look.font_key().to_string();
        let ft = theme.field_tokens();
        let enabled = settings.settings_lock_enabled
            && settings
                .settings_lock_hash
                .as_deref()
                .is_some_and(|h| !h.is_empty());

        scene.add_node(
            self.root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(12.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                tr("Require a password each time Holm Settings is opened on this computer (off by default). This locks the Settings window only; it does not encrypt settings.json on disk."),
                TextStyle {
                    font_family: font.clone(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        if let Some(msg) = notice
            && !msg.is_empty()
        {
            scene.add_node(
                self.root,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(12.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    msg,
                    TextStyle {
                        font_family: font.clone(),
                        font_size: 13.0,
                        color: theme.green,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        let card = scene.add_node(
            self.root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(14.0),
                    top: length(14.0),
                    right: length(14.0),
                    bottom: length(14.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.edge),
                    width: 1.0,
                }),
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        scene.add_node(
            card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                if enabled {
                    tr("Status: Locked with password")
                } else {
                    tr("Status: Off")
                },
                TextStyle {
                    font_family: font.clone(),
                    font_size: 14.0,
                    weight: 600,
                    color: if enabled { theme.green } else { theme.dim },
                    ..TextStyle::default()
                },
            ))),
        );

        let add_pw_field = |scene: &mut Scene, placeholder: &str, submit: Option<SettingsLockPageEvent>, events: &Arc<Mutex<Vec<SettingsLockPageEvent>>>| -> NodeId {
            let bx = scene.add_node(
                card,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: length(34.0),
                    },
                    padding: taffy::Rect {
                        left: length(ft.pad[0]),
                        top: length(ft.pad[1]),
                        right: length(ft.pad[0]),
                        bottom: length(ft.pad[1]),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(8.0),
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
            let inp = scene.add_node(
                bx,
                Style {
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::TextInput(TextInputState {
                    placeholder: placeholder.to_string(),
                    password_char: Some('•'),
                    multiline: false,
                    submit_on_enter: true,
                    style: TextStyle {
                        font_family: font.clone(),
                        font_size: ft.font_size,
                        color: ft.fg,
                        ..TextStyle::default()
                    },
                    caret_color: Some(theme.accent),
                    selection_color: Some(ft.selection),
                    ..Default::default()
                }),
            );
            if let Some(ev_kind) = submit {
                let q = Arc::clone(events);
                if let Some(n) = scene.nodes.get_mut(inp) {
                    n.handlers.on_submit = Some(Arc::new(move |_, _| {
                        q.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(ev_kind);
                    }));
                }
            }
            inp
        };

        if !enabled {
            self.cur_pw_input = None;
            self.pw1_input = add_pw_field(scene, tr("New password"), None, &self.events);
            self.pw2_input = add_pw_field(
                scene,
                tr("Confirm password"),
                Some(SettingsLockPageEvent::Enable),
                &self.events,
            );
            self.err_node = scene.add_node(
                card,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(8.0),
                    },
                    display: Display::None,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: font,
                        font_size: 12.0,
                        color: theme.red,
                        ..TextStyle::default()
                    },
                ))),
            );
            let ev_en = Arc::clone(&self.events);
            make_action_button(
                scene,
                card,
                theme,
                tr("Enable password lock"),
                true,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_en
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SettingsLockPageEvent::Enable);
                }),
            );
        } else {
            self.cur_pw_input = Some(add_pw_field(scene, tr("Current password"), None, &self.events));
            self.pw1_input = add_pw_field(scene, tr("New password"), None, &self.events);
            self.pw2_input = add_pw_field(
                scene,
                tr("Confirm new password"),
                Some(SettingsLockPageEvent::Change),
                &self.events,
            );
            self.err_node = scene.add_node(
                card,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(8.0),
                    },
                    display: Display::None,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: font,
                        font_size: 12.0,
                        color: theme.red,
                        ..TextStyle::default()
                    },
                ))),
            );
            let btns = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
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
            let ev_ch = Arc::clone(&self.events);
            make_action_button(
                scene,
                btns,
                theme,
                tr("Change password"),
                true,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_ch
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SettingsLockPageEvent::Change);
                }),
            );
            let ev_dis = Arc::clone(&self.events);
            make_action_button(
                scene,
                btns,
                theme,
                tr("Disable lock"),
                false,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_dis
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(SettingsLockPageEvent::Disable);
                }),
            );
        }
    }

    pub fn drain_and_apply(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
    ) -> bool {
        let evs: Vec<SettingsLockPageEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut changed = false;
        for ev in evs {
            let read_text = |id: NodeId| -> String {
                scene
                    .nodes
                    .get(id)
                    .and_then(|n| match &n.kind {
                        NodeKind::TextInput(t) => Some(t.text.clone()),
                        _ => None,
                    })
                    .unwrap_or_default()
            };
            match ev {
                SettingsLockPageEvent::Enable => {
                    let a = read_text(self.pw1_input);
                    let b = read_text(self.pw2_input);
                    if a.chars().count() < 4 {
                        scene.set_text(self.err_node, tr("Use at least 4 characters."));
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    if a != b {
                        scene.set_text(self.err_node, tr("Passwords do not match."));
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    if let Ok(hash) = SettingsLock::hash(&a) {
                        settings.settings_lock_hash = Some(hash);
                        settings.settings_lock_enabled = true;
                        settings.save();
                        changed = true;
                        self.rebuild(
                            scene,
                            theme,
                            settings,
                            Some(tr("Settings lock enabled. It will ask for your password next time you open Settings.")),
                        );
                    }
                }
                SettingsLockPageEvent::Change => {
                    let cur = self.cur_pw_input.map(read_text).unwrap_or_default();
                    if !SettingsLock::verify(settings.settings_lock_hash.as_deref(), Some(&cur)) {
                        scene.set_text(self.err_node, tr("Current password is incorrect."));
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    let a = read_text(self.pw1_input);
                    let b = read_text(self.pw2_input);
                    if a.chars().count() < 4 {
                        scene.set_text(self.err_node, tr("Use at least 4 characters."));
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    if a != b {
                        scene.set_text(self.err_node, tr("New passwords do not match."));
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    if let Ok(hash) = SettingsLock::hash(&a) {
                        settings.settings_lock_hash = Some(hash);
                        settings.settings_lock_enabled = true;
                        settings.save();
                        changed = true;
                        self.rebuild(scene, theme, settings, Some(tr("Password updated.")));
                    }
                }
                SettingsLockPageEvent::Disable => {
                    let cur = self.cur_pw_input.map(read_text).unwrap_or_default();
                    if !SettingsLock::verify(settings.settings_lock_hash.as_deref(), Some(&cur)) {
                        scene.set_text(
                            self.err_node,
                            tr("Enter your current password to disable the lock."),
                        );
                        scene.set_visible(self.err_node, true);
                        continue;
                    }
                    settings.settings_lock_enabled = false;
                    settings.settings_lock_hash = None;
                    settings.save();
                    changed = true;
                    self.rebuild(scene, theme, settings, Some(tr("Settings lock disabled.")));
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_throttle_waits_after_five_wrong_passwords_and_resets_on_success() {
        let start = Instant::now();
        let mut throttle = UnlockThrottle::default();
        for _ in 0..4 {
            assert_eq!(throttle.failed(start), None);
        }
        assert_eq!(throttle.wait_seconds(start), None);

        assert_eq!(throttle.failed(start), Some(5));
        assert_eq!(throttle.wait_seconds(start), Some(5));
        assert_eq!(throttle.wait_seconds(start + Duration::from_millis(4100)), Some(1));
        assert_eq!(throttle.wait_seconds(start + Duration::from_secs(5)), None);
        assert_eq!(throttle.failed(start + Duration::from_secs(5)), Some(10));
        for _ in 0..10 {
            throttle.failed(start);
        }
        assert_eq!(throttle.failed(start), Some(300), "the wait never grows past 5 minutes");

        throttle.succeeded();
        assert_eq!(throttle.wait_seconds(start), None);
        assert_eq!(throttle.failed(start), None);
        assert_eq!(too_many_attempts(5), "Too many attempts. Try again in 5s.");
    }
}

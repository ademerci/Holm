//! Hub social & account page controllers (`AccountPage`, `ActivityPage`, `AddFriendPage`,
//! `AchievementsPage`) wired to [`SocialContext`].
//!
//! [`HubPagesState`] stays a unit struct to preserve `social/mod.rs`'s struct initialization,
//! while per-context UI controllers live in [`HubPagesRuntime`] keyed by `(ctx_ptr, settings_ptr)`
//! and released cleanly on [`on_hub_closed`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::diag::Diag;
use holm_core::settings::{Friend, OwnInvite, PendingFriendRequest};
use holm_core::sharing::{
    CancelToken, DevRank, DevRanks, FriendActivity, FriendIdentity, FriendInvite, FriendProfile,
    FriendRequestResult, FriendsService, InviteResult, OwnDevice, SharingError,
};
use holm_core::tools::achievements::{Achievement, AchievementBook};
use holm_ui::display_list::{Brush, Color32, VectorPathBuilder};
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, HubTheme, Look, NodeId, NodeKind, NodeTransform, Scene,
    TextInputState, TextNodeData, VectorNodeData,
};
use jiff::Timestamp;
use taffy::prelude::*;

use crate::qr::QrCode;
use crate::social::chat_ui::{add_rank_badge, rank_border_style};
use crate::social::SocialContext;
use crate::state::{HubDialogRequest, SocialCommand};
use crate::windows::notch::home::clear_children;
use crate::windows::settings::social_shell::{avatar_color, initials_of};
use crate::windows::settings::start_page::{
    make_action_button, make_checkbox_row, set_button_enabled, set_checkbox_visual,
};

#[derive(Debug, Default)]
pub struct HubPagesState;

pub const MIN_PASSWORD: usize = 10;
pub const ACTIVITY_ASK_EVERY_MS: u64 = 180_000;
pub const ACTIVITY_TICK_EVERY_MS: u64 = 60_000;
pub const COPY_FEEDBACK_MS: u64 = 3_000;

/// Shown before anyone signs up: what the account keeps, where, and who can read it.
pub const PRIVACY: &str = "A Holm account is optional. It keeps your settings, profile, achievements and friends the same on every computer you sign in on.\n\n\
What goes into it: the settings that mean the same everywhere (switches, clock, quiet hours, quick reactions), your profile (name, status, color, picture), your achievements, your friends list, and your friends key and inbox, so friends reach you with one friend code on every computer.\n\n\
Encrypted here first: your password never leaves this computer. Holm makes two keys of it; Firebase (Google) gets one to check your sign-in, the other opens your data and stays on your computers. The account service stores your email address, when you sync, and sealed data it can't read. Firebase sees your IP address, as any web service does.\n\n\
Stays on this computer: notes, reminders, the shelf, chats, files, where the notch sits and on which display, the weather place and your AI app.\n\n\
Where: Google Firebase. The data is stored in Zürich, Switzerland (europe-west6); sign-in is run by Firebase Authentication.\n\n\
You can delete the account and everything in it here at any time. A forgotten password can't be reset: the account's data is then lost, each computer keeps its own.";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RuntimeKey(usize, usize);

impl RuntimeKey {
    fn of(ctx: &Arc<SocialContext>) -> Self {
        Self(Arc::as_ptr(ctx) as usize, Arc::as_ptr(&ctx.settings) as usize)
    }
}

static RUNTIME_REGISTRY: OnceLock<Mutex<HashMap<RuntimeKey, Arc<Mutex<HubPagesRuntime>>>>> =
    OnceLock::new();

fn registry() -> &'static Mutex<HashMap<RuntimeKey, Arc<Mutex<HubPagesRuntime>>>> {
    RUNTIME_REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn runtime_for(ctx: &Arc<SocialContext>) -> Arc<Mutex<HubPagesRuntime>> {
    let key = RuntimeKey::of(ctx);
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(
        map.entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(HubPagesRuntime::default()))),
    )
}

pub fn release_runtime(ctx: &Arc<SocialContext>) {
    let key = RuntimeKey::of(ctx);
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    map.remove(&key);
}

#[derive(Default)]
pub struct HubPagesRuntime {
    pub account: Option<AccountPageController>,
    pub activity: Option<ActivityPageController>,
    pub add_friend: Option<AddFriendPageController>,
    pub achievements: Option<AchievementsPageController>,
    pub active_page: Option<String>,
    pub add_back_offers: Vec<Friend>,
    pub first_start_offer: bool,
    pub my_activity: Option<FriendActivity>,
    pub stream_available: bool,
    pub selected_chat_friend: Option<String>,
    pub pending_stream_targets: Vec<String>,
    pub last_theme: Option<HubTheme>,
    /// Set by `request_refresh`; the next `drain_and_step` re-renders the shown page's lists in place.
    pub refresh_requested: bool,
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn spawn_on_ctx<F>(ctx: &SocialContext, fut: F) -> bool
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    if let Some(ref rt) = ctx.runtime_handle {
        rt.spawn(fut);
        true
    } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(fut);
        true
    } else {
        false
    }
}

fn theme_from_ctx(ctx: &SocialContext, cached: Option<&HubTheme>) -> HubTheme {
    if let Some(t) = cached {
        return t.clone();
    }
    let settings = ctx.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    HubTheme::from_settings(&settings)
}

/// Card background for AccountPage: light desktops can wash out white text through dark glass.
pub fn account_card_bg(theme: &HubTheme) -> Brush {
    if theme.look.current.glass && theme.look.current.is_dark() {
        Brush::Solid(theme.raised)
    } else {
        theme.card.clone()
    }
}

pub fn format_sync_time(unix_s: i64) -> String {
    let Ok(ts) = Timestamp::from_second(unix_s) else {
        return "Synced".to_string();
    };
    let z = ts.to_zoned(jiff::tz::TimeZone::system());
    format!("{}{}", crate::l10n::L10n::t("Synced "), z.strftime("%-d %b, %H:%M"))
}

pub fn format_unlocked_date(ts: Timestamp) -> String {
    let z = ts.to_zoned(jiff::tz::TimeZone::system());
    format!("{}{}", crate::l10n::L10n::t("Unlocked "), z.strftime("%-d %b %Y"))
}

pub fn format_invite_expiry(unix_s: i64) -> String {
    let Ok(ts) = Timestamp::from_second(unix_s) else {
        return String::new();
    };
    let tz = jiff::tz::TimeZone::system();
    let z = ts.to_zoned(tz.clone());
    let today = Timestamp::now().to_zoned(tz).date();
    let time = z.strftime("%H:%M").to_string();
    if z.date() == today {
        time
    } else {
        format!("{}{time}", crate::l10n::L10n::t("tomorrow, "))
    }
}

/// Returns `(glyph, argb, verb)` for a [`FriendActivity`] kind matching C# `ActivityPage.cs:246-264`.
pub fn activity_look(kind: &str) -> (char, u32, &'static str) {
    match kind {
        FriendActivity::MUSIC => ('\u{E8D6}', 0xFF1D_B954, "Listening to"),
        FriendActivity::CALL => ('\u{E717}', 0xFF30_D158, "In a call"),
        FriendActivity::GAME => ('\u{E7FC}', 0xFF5E_5CE6, "Playing"),
        FriendActivity::TIMER => ('\u{E916}', 0xFFFF_9F0A, "On a timer"),
        FriendActivity::STREAM => ('\u{E714}', 0xFFFF_375F, "Live"),
        _ => ('\u{E716}', 0xFF63_6366, "Online"),
    }
}

fn describe_activity(act: &FriendActivity) -> String {
    match act.kind.as_str() {
        FriendActivity::MUSIC => format!("{}{}", crate::l10n::L10n::t("Listening to "), act.title),
        FriendActivity::GAME => format!("{}{}", crate::l10n::L10n::t("Playing "), act.title),
        _ => act.title.clone(),
    }
}

/// `"just now"`, `"for 12 min"`, `"for 2 h 5 min"`; empty when unknown or in the future.
pub fn format_for(since_unix_s: i64, now_unix_s: i64) -> String {
    if since_unix_s <= 0 || now_unix_s < since_unix_s {
        return String::new();
    }
    let span_s = now_unix_s - since_unix_s;
    if span_s < 60 {
        return "just now".to_string();
    }
    if span_s < 3600 {
        return crate::l10n::L10n::format_str("for {0} min", &[&(span_s / 60).to_string()]);
    }
    let hours = span_s / 3600;
    let mins = (span_s % 3600) / 60;
    crate::l10n::L10n::format_str("for {0} h {1} min", &[&hours.to_string(), &mins.to_string()])
}

pub fn sorted_achievements(book: &AchievementBook) -> Vec<&'static Achievement> {
    let mut list: Vec<&'static Achievement> = AchievementBook::ALL.iter().collect();
    list.sort_by(|a, b| {
        let ua = book.is_unlocked(a);
        let ub = book.is_unlocked(b);
        ub.cmp(&ua)
            .then_with(|| {
                let ta = book.unlocked_at(a).map(|t| t.as_nanosecond()).unwrap_or(i128::MIN);
                let tb = book.unlocked_at(b).map(|t| t.as_nanosecond()).unwrap_or(i128::MIN);
                tb.cmp(&ta)
            })
            .then_with(|| {
                let ra = (book.value(a.counter) as f64 / a.goal.max(1) as f64).min(1.0);
                let rb = (book.value(b.counter) as f64 / b.goal.max(1) as f64).min(1.0);
                rb.total_cmp(&ra)
            })
    });
    list
}

fn friend_face_color(friend: &Friend) -> u32 {
    FriendProfile::clean_color(friend.color.as_deref())
        .and_then(|hex| holm_core::design::Designs::try_color(&hex))
        .unwrap_or_else(|| avatar_color(&friend.name))
}

#[allow(clippy::too_many_arguments)]
fn build_face_circle(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    name: &str,
    fill_argb: u32,
    size: f32,
    online: bool,
    dev_rank: DevRank,
) -> (NodeId, NodeId) {
    let wrap = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(size),
                height: length(size),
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
    let circle = scene.add_node(
        wrap,
        Style {
            size: Size {
                width: length(size),
                height: length(size),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32(fill_argb))),
            border: rank_border_style(theme, dev_rank, size),
            radii: [size * 0.5; 4],
            shadow: None,
        },
    );
    let txt = scene.add_node(
        circle,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            initials_of(name),
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: size * 0.38,
                weight: 600,
                color: Look::ink_on_color(Color32(fill_argb)),
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(txt) {
        n.handlers.transparent_to_hit = true;
    }
    if online {
        let dot_sz = size * 0.32;
        scene.add_node(
            wrap,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: auto(),
                    top: auto(),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: length(dot_sz),
                    height: length(dot_sz),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.green)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(Color32(0xFF26_2628)),
                    width: 2.0,
                }),
                radii: [dot_sz * 0.5; 4],
                shadow: None,
            },
        );
    }
    (wrap, circle)
}

struct IconTileSpec {
    glyph: char,
    color: Color32,
    size: f32,
    margin_right: f32,
    dim_locked: bool,
}

fn build_icon_tile(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    spec: IconTileSpec,
) -> NodeId {
    let IconTileSpec {
        glyph,
        color,
        size,
        margin_right,
        dim_locked,
    } = spec;
    let tok = theme.icon_tile_tokens(color, size);
    let bg = if dim_locked && !theme.look.instrument {
        Some(Brush::Solid(Color32(0xFF3A_3A3C)))
    } else {
        tok.bg
    };
    let tile = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(size),
                height: length(size),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            flex_shrink: 0.0,
            margin: taffy::Rect {
                left: length(0.0),
                top: length(0.0),
                right: length(margin_right),
                bottom: length(0.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg,
            border: tok.border.map(|b| BorderStyle {
                brush: Brush::Solid(b),
                width: tok.border_thickness,
            }),
            radii: [tok.radius; 4],
            shadow: None,
        },
    );
    if dim_locked {
        scene.set_transform(
            tile,
            NodeTransform {
                opacity: 0.8,
                ..Default::default()
            },
        );
    }
    scene.add_node(
        tile,
        Style::default(),
        NodeKind::Icon {
            codepoint: glyph,
            size: tok.glyph_size,
            color: if dim_locked {
                theme.faint
            } else {
                tok.glyph_color
            },
        },
    );
    tile
}

fn add_section_caption(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    title: &str,
    margin_top: f32,
    margin_bottom: f32,
) -> NodeId {
    scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(4.0),
                top: length(margin_top),
                right: length(0.0),
                bottom: length(margin_bottom),
            },
            ..Default::default()
        },
        NodeKind::Text(Box::new(TextNodeData::new(
            title.to_uppercase(),
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 11.0,
                weight: 600,
                letter_spacing: 0.6,
                color: theme.faint,
                ..TextStyle::default()
            },
        ))),
    )
}

fn add_progress_bar(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    share: f64,
    fill: Color32,
    height: f32,
    grow: bool,
) -> NodeId {
    let clamped = share.clamp(0.0, 1.0);
    let track = scene.add_node(
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            flex_grow: if grow { 1.0 } else { 0.0 },
            flex_shrink: 1.0,
            size: Size {
                width: percent(1.0),
                height: length(height),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(theme.line)),
            border: None,
            radii: [height * 0.5; 4],
            shadow: None,
        },
    );
    if clamped > 0.0 {
        scene.add_node(
            track,
            Style {
                size: Size {
                    width: percent(clamped as f32),
                    height: length(height),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(fill)),
                border: None,
                radii: [height * 0.5; 4],
                shadow: None,
            },
        );
    }
    track
}

fn build_empty_with_add(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    glyph: char,
    title: &str,
    desc: &str,
    on_add: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let card = scene.add_node(
        parent,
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
    make_action_button(
        scene,
        card,
        theme,
        "Add a friend",
        true,
        taffy::Rect {
            left: length(0.0),
            top: length(8.0),
            right: length(0.0),
            bottom: length(0.0),
        },
        on_add,
    );
    card
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. AccountPageController
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum AccountUiEvent {
    HideForm,
    ShowForm,
    NotNow,
    HoverCross(bool),
    EmailChanged(String),
    PasswordChanged(String),
    RepeatChanged(String),
    ToggleAgree,
    ToggleReadAll,
    CreateAccount,
    SignIn,
    SyncNow,
    AskSignOut,
    AskDeleteAccount,
}

#[derive(Debug, Clone)]
enum AccountAsyncMsg {
    AuthDone(Result<(), String>),
    SyncDone,
}

const VIEW_UNAVAILABLE: u8 = 0;
const VIEW_SIGNED_IN: u8 = 1;
const VIEW_HIDDEN: u8 = 2;
const VIEW_SIGNED_OUT: u8 = 3;

pub struct AccountPageController {
    pub host: NodeId,
    pub email_draft: String,
    pub password_draft: String,
    pub repeat_draft: String,
    pub agreed: bool,
    pub read_all: bool,
    pub busy: bool,
    pub first_start_offer: bool,
    pub status_message: Option<(String, bool)>,
    agree_box_node: Option<NodeId>,
    cross_node: Option<NodeId>,
    whole_privacy_node: Option<NodeId>,
    read_all_label_node: Option<NodeId>,
    status_node: Option<NodeId>,
    sign_up_btn: Option<NodeId>,
    sign_in_btn: Option<NodeId>,
    sync_btn: Option<NodeId>,
    shown_view: u8,
    events: Arc<Mutex<Vec<AccountUiEvent>>>,
    async_msgs: Arc<Mutex<Vec<AccountAsyncMsg>>>,
}

impl AccountPageController {
    pub fn build(
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        first_start_offer: bool,
    ) -> Self {
        let host = scene.add_node(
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
        let mut ctrl = Self {
            host,
            email_draft: String::new(),
            password_draft: String::new(),
            repeat_draft: String::new(),
            agreed: false,
            read_all: false,
            busy: false,
            first_start_offer,
            status_message: None,
            agree_box_node: None,
            cross_node: None,
            whole_privacy_node: None,
            read_all_label_node: None,
            status_node: None,
            sign_up_btn: None,
            sign_in_btn: None,
            sync_btn: None,
            shown_view: 0,
            events: Arc::new(Mutex::new(Vec::new())),
            async_msgs: Arc::new(Mutex::new(Vec::new())),
        };
        ctrl.render(ctx, scene, theme);
        ctrl
    }

    pub fn render(&mut self, ctx: &Arc<SocialContext>, scene: &mut Scene, theme: &HubTheme) {
        clear_children(scene, self.host);
        self.agree_box_node = None;
        self.cross_node = None;
        self.whole_privacy_node = None;
        self.read_all_label_node = None;
        self.status_node = None;
        self.sign_up_btn = None;
        self.sign_in_btn = None;
        self.sync_btn = None;
        self.shown_view = self.view_of(ctx);

        let Some(acc) = ctx.account.as_ref() else {
            self.render_unavailable(scene, theme);
            return;
        };
        match self.shown_view {
            VIEW_SIGNED_IN => self.render_signed_in(acc, scene, theme),
            VIEW_HIDDEN => self.render_hidden(scene, theme),
            _ => self.render_signed_out(scene, theme),
        }
    }

    fn view_of(&self, ctx: &SocialContext) -> u8 {
        let Some(acc) = ctx.account.as_ref() else {
            return VIEW_UNAVAILABLE;
        };
        if acc.signed_in() {
            return VIEW_SIGNED_IN;
        }
        let account_hidden = ctx
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .account_hidden;
        if account_hidden && !self.first_start_offer {
            VIEW_HIDDEN
        } else {
            VIEW_SIGNED_OUT
        }
    }

    /// Re-renders after an outside change, but leaves the sign-in form alone while it stays
    /// shown so typed email, password and the last error survive (C# keeps the page too).
    pub fn refresh(&mut self, ctx: &Arc<SocialContext>, scene: &mut Scene, theme: &HubTheme) {
        let view = self.view_of(ctx);
        if view != self.shown_view || view == VIEW_SIGNED_IN {
            self.render(ctx, scene, theme);
        }
    }

    fn make_card(&self, scene: &mut Scene, theme: &HubTheme, gap: f32) -> NodeId {
        scene.add_node(
            self.host,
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
                    height: length(gap),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(account_card_bg(theme)),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        )
    }

    fn add_words(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        text: &str,
        dim: bool,
    ) -> NodeId {
        scene.add_node(
            parent,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                text,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: if dim { theme.dim } else { theme.look.ink },
                    ..TextStyle::default()
                },
            ))),
        )
    }

    fn add_privacy_heading(scene: &mut Scene, parent: NodeId, theme: &HubTheme) -> NodeId {
        scene.add_node(
            parent,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "WHAT THE ACCOUNT KEEPS",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 11.0,
                    weight: 600,
                    letter_spacing: 0.6,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        )
    }

    fn render_unavailable(&self, scene: &mut Scene, theme: &HubTheme) {
        let card = self.make_card(scene, theme, 8.0);
        Self::add_words(
            scene,
            card,
            theme,
            "The Holm account isn't part of this build.",
            true,
        );
    }

    fn render_hidden(&self, scene: &mut Scene, theme: &HubTheme) {
        let card = self.make_card(scene, theme, 0.0);
        let row = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(12.0),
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
        let msg = scene.add_node(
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
                "Holm account: keep your settings and friends on every computer.",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let _ = msg;
        let ev = Arc::clone(&self.events);
        make_action_button(
            scene,
            row,
            theme,
            "Sign in…",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::ShowForm);
            }),
        );
    }

    fn render_signed_in(
        &mut self,
        acc: &holm_core::account::AccountService,
        scene: &mut Scene,
        theme: &HubTheme,
    ) {
        let top = self.make_card(scene, theme, 6.0);
        let title = acc.email().unwrap_or_else(|| "Signed in".to_string());
        scene.add_node(
            top,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                title,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 17.0,
                    weight: 600,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let syncing = acc.syncing();
        let problem = acc.problem();
        let state_text = if syncing {
            "Syncing…".to_string()
        } else if let Some(ref prob) = problem {
            prob.clone()
        } else if let Some(at) = acc.last_sync() {
            format_sync_time(at)
        } else {
            "Not synced yet".to_string()
        };
        scene.add_node(
            top,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                state_text,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: if problem.is_some() && !syncing {
                        theme.red
                    } else {
                        theme.dim
                    },
                    ..TextStyle::default()
                },
            ))),
        );

        Self::add_words(
            scene,
            top,
            theme,
            "Settings, profile, achievements and friends stay the same on every computer signed in to this account. Everything is encrypted on your computer before it goes.",
            true,
        );

        let actions = scene.add_node(
            top,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                gap: Size {
                    width: length(10.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(8.0),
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
        let ev_sync = Arc::clone(&self.events);
        let sync_btn = make_action_button(
            scene,
            actions,
            theme,
            "Sync now",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_sync
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::SyncNow);
            }),
        );
        set_button_enabled(scene, sync_btn, !syncing);
        self.sync_btn = Some(sync_btn);

        let ev_out = Arc::clone(&self.events);
        make_action_button(
            scene,
            actions,
            theme,
            "Sign out",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_out
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::AskSignOut);
            }),
        );

        let ev_del = Arc::clone(&self.events);
        let del_btn = make_action_button(
            scene,
            actions,
            theme,
            "Delete account…",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_del
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::AskDeleteAccount);
            }),
        );
        if let Some(lbl_id) = scene
            .nodes
            .get(del_btn)
            .and_then(|n| n.children.first().copied())
            && let Some(ln) = scene.nodes.get_mut(lbl_id)
            && let NodeKind::Text(ref mut td) = ln.kind
        {
            td.style.color = theme.red;
            td.cached_layout = None;
            scene.mark_dirty(lbl_id, DirtyFlags::PAINT);
        }

        let what = self.make_card(scene, theme, 4.0);
        Self::add_privacy_heading(scene, what, theme);
        for line in [
            "Settings that mean the same on every computer",
            "Your profile: name, status, color and picture",
            "Your achievements",
            "Your friends and your friends key",
        ] {
            Self::add_words(scene, what, theme, &format!("•  {}", crate::l10n::L10n::t(line)), false);
        }
        Self::add_words(
            scene,
            what,
            theme,
            "Notes, reminders, the shelf, chats and files stay on each computer.",
            false,
        );
    }

    fn render_signed_out(&mut self, scene: &mut Scene, theme: &HubTheme) {
        let form = self.make_card(scene, theme, 10.0);
        let heading = scene.add_node(
            form,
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
        scene.add_node(
            heading,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "Your Holm, on every computer",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 17.0,
                    weight: 600,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        // CloseCross (26x26, CornerRadius 13, Raised hover Edge, U+E711)
        let cross = scene.add_node(
            heading,
            Style {
                size: Size {
                    width: length(26.0),
                    height: length(26.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.raised)),
                border: None,
                radii: [13.0; 4],
                shadow: None,
            },
        );
        let cross_icon = scene.add_node(
            cross,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E711}',
                size: 10.0,
                color: theme.dim,
            },
        );
        if let Some(n) = scene.nodes.get_mut(cross_icon) {
            n.handlers.transparent_to_hit = true;
        }
        self.cross_node = Some(cross);
        scene.set_tooltip(cross, Some(if self.first_start_offer { "Not now" } else { "Close" }));
        let ev_cross = Arc::clone(&self.events);
        let ev_enter = Arc::clone(&self.events);
        let ev_exit = Arc::clone(&self.events);
        let offer = self.first_start_offer;
        if let Some(n) = scene.nodes.get_mut(cross) {
            n.cursor = CursorKind::Pointer;
            n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                ev_enter
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::HoverCross(true));
            }));
            n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                ev_exit
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::HoverCross(false));
            }));
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_cross
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(if offer {
                        AccountUiEvent::NotNow
                    } else {
                        AccountUiEvent::HideForm
                    });
            }));
        }

        Self::add_words(
            scene,
            form,
            theme,
            "Optional. Sign in on each computer and your settings, profile, achievements and friends stay the same.",
            true,
        );

        let ft = theme.field_tokens();
        let make_field = |sc: &mut Scene,
                          initial: &str,
                          placeholder: &str,
                          password_char: Option<char>,
                          on_change: Arc<dyn Fn(&str) + Send + Sync>| {
            let box_n = sc.add_node(
                form,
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
                    placeholder: placeholder.to_string(),
                    password_char,
                    multiline: false,
                    submit_on_enter: false,
                    style: TextStyle {
                        font_family: theme.look.font_key().to_string(),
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
            }
            inp
        };

        let ev_e = Arc::clone(&self.events);
        make_field(
            scene,
            &self.email_draft,
            "Email",
            None,
            Arc::new(move |t| {
                ev_e.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::EmailChanged(t.to_string()));
            }),
        );
        let ev_p = Arc::clone(&self.events);
        make_field(
            scene,
            &self.password_draft,
            "Password (at least 10 characters)",
            Some('•'),
            Arc::new(move |t| {
                ev_p.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::PasswordChanged(t.to_string()));
            }),
        );
        let ev_r = Arc::clone(&self.events);
        make_field(
            scene,
            &self.repeat_draft,
            "Password again (new account only)",
            Some('•'),
            Arc::new(move |t| {
                ev_r.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::RepeatChanged(t.to_string()));
            }),
        );

        let ev_ag = Arc::clone(&self.events);
        let (_row, box_node, _lbl) = make_checkbox_row(
            scene,
            form,
            theme,
            "I have read what the account keeps (below) and agree",
            self.agreed,
            13.0,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_ag
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::ToggleAgree);
            }),
        );
        self.agree_box_node = Some(box_node);

        let (msg_text, msg_problem) = self
            .status_message
            .clone()
            .unwrap_or_else(|| (String::new(), false));
        let status_node = scene.add_node(
            form,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                &msg_text,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: if msg_problem { theme.red } else { theme.dim },
                    ..TextStyle::default()
                },
            ))),
        );
        scene.set_visible(status_node, !msg_text.is_empty());
        self.status_node = Some(status_node);

        let actions = scene.add_node(
            form,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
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
        let ev_up = Arc::clone(&self.events);
        let sign_up_btn = make_action_button(
            scene,
            actions,
            theme,
            "Create account",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_up
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::CreateAccount);
            }),
        );
        set_button_enabled(scene, sign_up_btn, !self.busy);
        self.sign_up_btn = Some(sign_up_btn);

        let ev_in = Arc::clone(&self.events);
        let sign_in_btn = make_action_button(
            scene,
            actions,
            theme,
            "Sign in",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_in
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::SignIn);
            }),
        );
        set_button_enabled(scene, sign_in_btn, !self.busy);
        self.sign_in_btn = Some(sign_in_btn);

        if self.first_start_offer {
            let ev_later = Arc::clone(&self.events);
            make_action_button(
                scene,
                actions,
                theme,
                "Not now",
                false,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_later
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(AccountUiEvent::NotNow);
                }),
            );
        }

        // Privacy summary card
        let about = self.make_card(scene, theme, 4.0);
        Self::add_privacy_heading(scene, about, theme);
        for line in [
            "Settings, profile, achievements and friends, the same on every computer",
            "Encrypted on this computer first: Firebase (Google) can't read it",
            "Stored in Zürich; the service sees your email address",
            "Notes, reminders, chats and files stay on each computer",
            "A forgotten password can't be reset",
        ] {
            Self::add_words(scene, about, theme, &format!("•  {}", crate::l10n::L10n::t(line)), false);
        }
        let ev_more = Arc::clone(&self.events);
        let more_btn = make_action_button(
            scene,
            about,
            theme,
            if self.read_all { "Show less" } else { "Read all" },
            false,
            taffy::Rect {
                left: length(0.0),
                top: length(8.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_more
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AccountUiEvent::ToggleReadAll);
            }),
        );
        if let Some(st) = scene.nodes.get(more_btn).map(|n| {
            let mut s = n.style.clone();
            s.align_self = Some(AlignSelf::FLEX_START);
            s
        }) {
            scene.set_style(more_btn, st);
        }
        self.read_all_label_node = scene
            .nodes
            .get(more_btn)
            .and_then(|n| n.children.first().copied());

        let whole = scene.add_node(
            about,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(8.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                PRIVACY,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.set_visible(whole, self.read_all);
        self.whole_privacy_node = Some(whole);
    }

    fn set_status(&mut self, scene: &mut Scene, theme: &HubTheme, text: &str, problem: bool) {
        self.status_message = if text.is_empty() {
            None
        } else {
            Some((text.to_string(), problem))
        };
        if let Some(nid) = self.status_node {
            scene.set_text(nid, text);
            if let Some(n) = scene.nodes.get_mut(nid)
                && let NodeKind::Text(ref mut td) = n.kind
            {
                td.style.color = if problem { theme.red } else { theme.dim };
                td.cached_layout = None;
                scene.mark_dirty(nid, DirtyFlags::PAINT);
            }
            scene.set_visible(nid, !text.is_empty());
        }
    }

    fn set_busy(&mut self, scene: &mut Scene, busy: bool) {
        self.busy = busy;
        if let Some(b) = self.sign_up_btn {
            set_button_enabled(scene, b, !busy);
        }
        if let Some(b) = self.sign_in_btn {
            set_button_enabled(scene, b, !busy);
        }
    }

    pub fn validate_auth(&self, create: bool) -> Result<(String, String), &'static str> {
        let mail = self.email_draft.trim();
        let pass = &self.password_draft;
        if !mail.contains('@') || mail.len() < 5 {
            return Err("Type your email address.");
        }
        if pass.chars().count() < MIN_PASSWORD {
            return Err("The password needs at least 10 characters.");
        }
        if create && pass != &self.repeat_draft {
            return Err("The two passwords aren't the same.");
        }
        if !self.agreed {
            return Err("Tick the box once you've read what the account keeps.");
        }
        Ok((mail.to_string(), pass.clone()))
    }

    pub fn submit_auth(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        create: bool,
    ) {
        if self.busy {
            return;
        }
        let (mail, pass) = match self.validate_auth(create) {
            Ok(v) => v,
            Err(err) => {
                self.set_status(scene, theme, err, true);
                return;
            }
        };
        let Some(acc) = ctx.account.clone() else {
            self.set_status(scene, theme, "The Holm account isn't part of this build.", true);
            return;
        };
        self.set_busy(scene, true);
        self.set_status(
            scene,
            theme,
            if create {
                "Creating your account…"
            } else {
                "Signing in…"
            },
            false,
        );
        let msgs = Arc::clone(&self.async_msgs);
        let ctx_c = Arc::clone(ctx);
        let spawned = spawn_on_ctx(ctx, async move {
            let res = if create {
                acc.sign_up_async(&mail, &pass).await
            } else {
                acc.sign_in_async(&mail, &pass).await
            }
            .map_err(|e| e.message);
            msgs.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(AccountAsyncMsg::AuthDone(res));
            ctx_c.push_command(SocialCommand::RefreshHubView);
        });
        if !spawned {
            self.set_busy(scene, false);
            self.set_status(scene, theme, "Account runtime isn't available.", true);
        }
    }

    pub fn set_hidden(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        hidden: bool,
    ) {
        {
            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            s.account_hidden = hidden;
            s.save();
        }
        if let Some(ref acc) = ctx.account {
            acc.on_local_change();
        }
        self.first_start_offer = false;
        self.render(ctx, scene, theme);
        ctx.push_command(SocialCommand::SettingsMutated);
    }

    pub fn toggle_read_all(&mut self, scene: &mut Scene) {
        self.read_all = !self.read_all;
        if let Some(nid) = self.whole_privacy_node {
            scene.set_visible(nid, self.read_all);
        }
        if let Some(lbl) = self.read_all_label_node {
            scene.set_text(lbl, if self.read_all { "Show less" } else { "Read all" });
        }
    }

    pub fn drain_and_step(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
    ) -> bool {
        let mut dirty = false;
        let evs: Vec<AccountUiEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            dirty = true;
            match ev {
                AccountUiEvent::HideForm => self.set_hidden(ctx, scene, theme, true),
                AccountUiEvent::ShowForm => self.set_hidden(ctx, scene, theme, false),
                AccountUiEvent::NotNow => self.set_hidden(ctx, scene, theme, true),
                AccountUiEvent::HoverCross(hovered) => {
                    if let Some(cid) = self.cross_node
                        && let Some(n) = scene.nodes.get_mut(cid)
                        && let NodeKind::Container { ref mut bg, .. } = n.kind
                    {
                        *bg = Some(Brush::Solid(if hovered {
                            theme.edge
                        } else {
                            theme.raised
                        }));
                        scene.mark_dirty(cid, DirtyFlags::PAINT);
                    }
                }
                AccountUiEvent::EmailChanged(s) => self.email_draft = s,
                AccountUiEvent::PasswordChanged(s) => self.password_draft = s,
                AccountUiEvent::RepeatChanged(s) => self.repeat_draft = s,
                AccountUiEvent::ToggleAgree => {
                    self.agreed = !self.agreed;
                    if let Some(b) = self.agree_box_node {
                        set_checkbox_visual(scene, b, theme, self.agreed);
                    }
                }
                AccountUiEvent::ToggleReadAll => self.toggle_read_all(scene),
                AccountUiEvent::CreateAccount => self.submit_auth(ctx, scene, theme, true),
                AccountUiEvent::SignIn => self.submit_auth(ctx, scene, theme, false),
                AccountUiEvent::SyncNow => {
                    if let Some(btn) = self.sync_btn {
                        set_button_enabled(scene, btn, false);
                    }
                    let msgs = Arc::clone(&self.async_msgs);
                    let ctx_c = Arc::clone(ctx);
                    if let Some(acc) = ctx.account.clone() {
                        spawn_on_ctx(ctx, async move {
                            acc.sync_async().await;
                            msgs.lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(AccountAsyncMsg::SyncDone);
                            ctx_c.push_command(SocialCommand::RefreshHubView);
                        });
                    }
                }
                AccountUiEvent::AskSignOut => {
                    ctx.push_command(SocialCommand::ShowHubDialog(HubDialogRequest {
                        kind_tag: "SignOut".to_string(),
                        title: "Sign out?".to_string(),
                        message: "Sync stops here. Local and account data stay saved.".to_string(),
                        buttons: vec![("Cancel".to_string(), 0), ("Sign out".to_string(), 1)],
                    }));
                }
                AccountUiEvent::AskDeleteAccount => {
                    ctx.push_command(SocialCommand::ShowHubDialog(HubDialogRequest {
                        kind_tag: "DeleteAccount".to_string(),
                        title: "Delete your Holm account?".to_string(),
                        message: "Permanently deletes the account. Each device keeps its local data.".to_string(),
                        buttons: vec![("Cancel".to_string(), 0), ("Delete".to_string(), 1)],
                    }));
                }
            }
        }

        let msgs: Vec<AccountAsyncMsg> = {
            let mut g = self.async_msgs.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for m in msgs {
            dirty = true;
            match m {
                AccountAsyncMsg::AuthDone(Ok(())) => {
                    self.set_busy(scene, false);
                    self.password_draft.clear();
                    self.repeat_draft.clear();
                    self.status_message = None;
                    self.first_start_offer = false;
                    self.render(ctx, scene, theme);
                }
                AccountAsyncMsg::AuthDone(Err(err)) => {
                    self.set_busy(scene, false);
                    self.set_status(scene, theme, &err, true);
                }
                AccountAsyncMsg::SyncDone => {
                    self.render(ctx, scene, theme);
                }
            }
        }
        dirty
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. ActivityPageController
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum ActivityUiEvent {
    AddFriend,
    OpenChat(String),
    Wave(Friend),
    StreamTo(String),
    RemoveFriend(Friend),
    ForgetDevice(OwnDevice),
}

pub struct ActivityPageController {
    pub root: NodeId,
    pub last_asked_ms: u64,
    pub last_tick_ms: u64,
    pub needs_refresh: bool,
    events: Arc<Mutex<Vec<ActivityUiEvent>>>,
}

pub struct ActivityStepState<'a> {
    pub my_activity: Option<&'a FriendActivity>,
    pub stream_available: bool,
    pub selected_chat_friend: &'a mut Option<String>,
    pub pending_stream_targets: &'a mut Vec<String>,
}

impl ActivityPageController {
    pub fn build(
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        my_activity: Option<&FriendActivity>,
        stream_available: bool,
        now_ms: u64,
    ) -> Self {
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
        ctx.friends.ping_all(30);
        let mut ctrl = Self {
            root,
            last_asked_ms: now_ms,
            last_tick_ms: now_ms,
            needs_refresh: false,
            events: Arc::new(Mutex::new(Vec::new())),
        };
        ctrl.render(ctx, scene, theme, my_activity, stream_available);
        ctrl
    }

    pub fn on_tick(&mut self, ctx: &Arc<SocialContext>, now_ms: u64) {
        if now_ms.saturating_sub(self.last_asked_ms) >= ACTIVITY_ASK_EVERY_MS {
            self.last_asked_ms = now_ms;
            ctx.friends.ping_all(30);
        }
        if now_ms.saturating_sub(self.last_tick_ms) >= ACTIVITY_TICK_EVERY_MS {
            self.last_tick_ms = now_ms;
            self.needs_refresh = true;
        }
    }

    pub fn render(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        my_activity: Option<&FriendActivity>,
        stream_available: bool,
    ) {
        clear_children(scene, self.root);
        self.needs_refresh = false;
        let now_s = current_unix_secs();
        let share_activity = ctx
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .share_activity;

        self.render_you_card(scene, theme, share_activity, my_activity);

        let friends = ctx.friends.friends();
        if friends.is_empty() {
            scene.add_node(
                self.root,
                Style {
                    size: Size {
                        width: length(1.0),
                        height: length(40.0),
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
            let ev_add = Arc::clone(&self.events);
            build_empty_with_add(
                scene,
                self.root,
                theme,
                '\u{E716}',
                "No friends yet",
                "Exchange invite codes to see friends here.",
                Arc::new(move || {
                    ev_add
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ActivityUiEvent::AddFriend);
                }),
            );
        } else {
            let mut active: Vec<(Friend, FriendActivity)> = Vec::new();
            let mut online: Vec<Friend> = Vec::new();
            let mut offline: Vec<Friend> = Vec::new();
            for f in friends {
                if let Some(act) = ctx.friends.activity_of(&f) {
                    active.push((f, act));
                } else if ctx.friends.is_online(&f) {
                    online.push(f);
                } else {
                    offline.push(f);
                }
            }
            active.sort_by(|a, b| a.0.name.cmp(&b.0.name));
            online.sort_by(|a, b| a.name.cmp(&b.name));
            offline.sort_by(|a, b| a.name.cmp(&b.name));

            if !active.is_empty() {
                add_section_caption(
                    scene,
                    self.root,
                    theme,
                    &crate::l10n::L10n::format_str("Active now — {0}", &[&active.len().to_string()]),
                    20.0,
                    8.0,
                );
                let wrap = scene.add_node(
                    self.root,
                    Style {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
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
                for (friend, act) in &active {
                    self.render_active_card(
                        ctx,
                        scene,
                        wrap,
                        theme,
                        friend,
                        act,
                        stream_available,
                        now_s,
                    );
                }
            }
            if !online.is_empty() {
                add_section_caption(
                    scene,
                    self.root,
                    theme,
                    &crate::l10n::L10n::format_str("Online — {0}", &[&online.len().to_string()]),
                    20.0,
                    8.0,
                );
                self.render_friend_list(ctx, scene, theme, &online, false);
            }
            if !offline.is_empty() {
                add_section_caption(
                    scene,
                    self.root,
                    theme,
                    &crate::l10n::L10n::format_str("Offline — {0}", &[&offline.len().to_string()]),
                    20.0,
                    8.0,
                );
                self.render_friend_list(ctx, scene, theme, &offline, true);
            }
            if active.is_empty() && online.is_empty() {
                scene.add_node(
                    self.root,
                    Style {
                        margin: taffy::Rect {
                            left: length(4.0),
                            top: length(10.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "Refreshes every few minutes.",
                        TextStyle {
                            font_family: theme.look.font_key().to_string(),
                            font_size: 12.0,
                            color: theme.faint,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
        }

        // Own devices section
        let devices = ctx.friends.own_devices_now();
        if !devices.is_empty() {
            add_section_caption(scene, self.root, theme, "Your other computers", 20.0, 8.0);
            let card = scene.add_node(
                self.root,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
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
            for (i, dev) in devices.iter().enumerate() {
                if i > 0 {
                    scene.add_node(
                        card,
                        Style {
                            size: Size {
                                width: percent(1.0),
                                height: length(1.0),
                            },
                            margin: taffy::Rect {
                                left: length(14.0),
                                top: length(0.0),
                                right: length(0.0),
                                bottom: length(0.0),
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
                    card,
                    Style {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::CENTER,
                        justify_content: JustifyContent::SPACE_BETWEEN,
                        padding: taffy::Rect {
                            left: length(14.0),
                            top: length(10.0),
                            right: length(12.0),
                            bottom: length(10.0),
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
                    row,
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
                    words,
                    Style::default(),
                    NodeKind::Text(Box::new(TextNodeData::verbatim(
                        &dev.name,
                        TextStyle {
                            font_family: theme.look.font_key().to_string(),
                            font_size: 13.0,
                            weight: 600,
                            color: theme.look.ink,
                            ..TextStyle::default()
                        },
                    ))),
                );
                let seen_txt = format_for(dev.seen.as_second(), now_s);
                let seen_line = if seen_txt.is_empty() {
                    "Seen recently".to_string()
                } else {
                    format!("Active {seen_txt}")
                };
                scene.add_node(
                    words,
                    Style::default(),
                    NodeKind::Text(Box::new(TextNodeData::new(
                        seen_line,
                        TextStyle {
                            font_family: theme.look.font_key().to_string(),
                            font_size: 12.0,
                            color: theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
                let ev_fg = Arc::clone(&self.events);
                let dev_c = dev.clone();
                make_action_button(
                    scene,
                    row,
                    theme,
                    "Forget",
                    false,
                    taffy::Rect::zero(),
                    Arc::new(move || {
                        ev_fg
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(ActivityUiEvent::ForgetDevice(dev_c.clone()));
                    }),
                );
            }
        }
    }

    fn render_you_card(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        sharing: bool,
        mine: Option<&FriendActivity>,
    ) {
        let (title, detail, glyph, argb) = if !sharing {
            (
                "You don't share your activity".to_string(),
                "Enable Share my activity in Settings › Friends."
                    .to_string(),
                '\u{E8F8}',
                0xFF63_6366,
            )
        } else if let Some(act) = mine {
            let (g, c, _) = activity_look(&act.kind);
            (
                format!("{}{}", crate::l10n::L10n::t("Friends see: "), describe_activity(act)),
                act.detail.clone().unwrap_or_default(),
                g,
                c,
            )
        } else {
            (
                "Friends see you as online".to_string(),
                "Friends can see music, games, calls, timers and streams."
                    .to_string(),
                '\u{E716}',
                0xFF30_D158,
            )
        };

        let card = scene.add_node(
            self.root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(14.0),
                    right: length(16.0),
                    bottom: length(14.0),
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
        build_icon_tile(
            scene,
            card,
            theme,
            IconTileSpec {
                glyph,
                color: Color32(argb),
                size: 40.0,
                margin_right: 14.0,
                dim_locked: false,
            },
        );
        let words = scene.add_node(
            card,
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
        scene.add_node(
            words,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                title,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 14.0,
                    weight: 600,
                    color: theme.look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        if !detail.is_empty() {
            scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    detail,
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
    }

    fn render_name_line(
        ctx: &SocialContext,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        friend: &Friend,
        font_size: f32,
    ) {
        let line = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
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
            line,
            Style {
                max_size: Size {
                    width: length(170.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::verbatim(
                &friend.name,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size,
                    weight: 600,
                    color: theme.look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let _ = add_rank_badge(scene, line, theme, DevRanks::of(Some(&friend.key)));
        if let Some(trophies) = ctx.friends.trophies_of(friend)
            && trophies > 0
        {
            let badge = scene.add_node(
                line,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(6.0),
                        top: length(1.0),
                        right: length(7.0),
                        bottom: length(1.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    gap: Size {
                        width: length(4.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(Color32(0x26FF_C43D))),
                    border: None,
                    radii: [8.0; 4],
                    shadow: None,
                },
            );
            scene.set_tooltip(
                badge,
                Some(&crate::l10n::L10n::format_str(
                    "{0} has {1} achievements",
                    &[&friend.name, &trophies.to_string()],
                )),
            );
            scene.add_node(
                badge,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E734}',
                    size: 10.0,
                    color: theme.gold,
                },
            );
            scene.add_node(
                badge,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    trophies.to_string(),
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 11.0,
                        weight: 600,
                        color: theme.gold,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_active_card(
        &self,
        ctx: &SocialContext,
        scene: &mut Scene,
        wrap: NodeId,
        theme: &HubTheme,
        friend: &Friend,
        act: &FriendActivity,
        stream_available: bool,
        now_s: i64,
    ) {
        let (glyph, argb, verb) = activity_look(&act.kind);
        let card = scene.add_node(
            wrap,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(300.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(16.0),
                    right: length(16.0),
                    bottom: length(16.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(12.0),
                    bottom: length(12.0),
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
            card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        build_face_circle(
            scene,
            top,
            theme,
            &friend.name,
            friend_face_color(friend),
            44.0,
            ctx.friends.is_online(friend),
            DevRanks::of(Some(&friend.key)),
        );
        let who = scene.add_node(
            top,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(12.0),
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
        Self::render_name_line(ctx, scene, who, theme, friend, 15.0);
        scene.add_node(
            who,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                friend.status.as_deref().unwrap_or("Online"),
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 12.0,
                    color: theme.dim,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );

        // Colored activity strip (#24RRGGBB)
        let strip = scene.add_node(
            card,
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
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(12.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(argb).with_alpha(0x24))),
                border: None,
                radii: [theme.round(10.0) as f32; 4],
                shadow: None,
            },
        );
        build_icon_tile(
            scene,
            strip,
            theme,
            IconTileSpec {
                glyph,
                color: Color32(argb),
                size: 36.0,
                margin_right: 12.0,
                dim_locked: false,
            },
        );
        let what = scene.add_node(
            strip,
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
        scene.add_node(
            what,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                verb.to_uppercase(),
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 10.0,
                    weight: 600,
                    color: Color32(argb),
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            what,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::verbatim(
                &act.title,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    weight: 600,
                    color: theme.look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let for_str = format_for(act.since, now_s);
        let detail_parts: Vec<&str> = [act.detail.as_deref().unwrap_or(""), for_str.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        if !detail_parts.is_empty() {
            scene.add_node(
                what,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    detail_parts.join(" · "),
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        let actions = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                gap: Size {
                    width: length(8.0),
                    height: length(6.0),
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
        let ev_msg = Arc::clone(&self.events);
        let key_msg = friend.key.clone();
        make_action_button(
            scene,
            actions,
            theme,
            "Message",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_msg
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ActivityUiEvent::OpenChat(key_msg.clone()));
            }),
        );
        let ev_wave = Arc::clone(&self.events);
        let f_wave = friend.clone();
        make_action_button(
            scene,
            actions,
            theme,
            "Wave",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_wave
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ActivityUiEvent::Wave(f_wave.clone()));
            }),
        );
        if stream_available && act.kind != FriendActivity::STREAM {
            let ev_st = Arc::clone(&self.events);
            let key_st = friend.key.clone();
            let stream_btn = make_action_button(
                scene,
                actions,
                theme,
                "Stream to",
                false,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_st
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ActivityUiEvent::StreamTo(key_st.clone()));
                }),
            );
            scene.set_tooltip(
                stream_btn,
                Some(&crate::l10n::L10n::format_str(
                    "Invite {0} to watch your screen",
                    &[&friend.name],
                )),
            );
        }
        let ev_rm = Arc::clone(&self.events);
        let f_rm = friend.clone();
        make_action_button(
            scene,
            actions,
            theme,
            "Remove",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_rm
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(ActivityUiEvent::RemoveFriend(f_rm.clone()));
            }),
        );
    }

    fn render_friend_list(
        &self,
        ctx: &SocialContext,
        scene: &mut Scene,
        theme: &HubTheme,
        friends: &[Friend],
        dim: bool,
    ) {
        let card = scene.add_node(
            self.root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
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
        for (i, friend) in friends.iter().enumerate() {
            if i > 0 {
                scene.add_node(
                    card,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(1.0),
                        },
                        margin: taffy::Rect {
                            left: length(62.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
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
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(14.0),
                        top: length(10.0),
                        right: length(12.0),
                        bottom: length(10.0),
                    },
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
            let (face_wrap, _) = build_face_circle(
                scene,
                row,
                theme,
                &friend.name,
                friend_face_color(friend),
                36.0,
                ctx.friends.is_online(friend),
                DevRanks::of(Some(&friend.key)),
            );
            if dim {
                scene.set_transform(
                    face_wrap,
                    NodeTransform {
                        opacity: 0.55,
                        ..Default::default()
                    },
                );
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
                    margin: taffy::Rect {
                        left: length(4.0),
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
            if dim {
                scene.set_transform(
                    words,
                    NodeTransform {
                        opacity: 0.6,
                        ..Default::default()
                    },
                );
            }
            Self::render_name_line(ctx, scene, words, theme, friend, 13.0);
            scene.add_node(
                words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData {
                    verbatim: friend.status.is_some(),
                    ..TextNodeData::new(
                    friend
                        .status
                        .as_deref()
                        .unwrap_or(if dim { "Offline" } else { "Online" }),
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                    )
                })),
            );

            // Round 34x34 message button
            let msg_btn = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(34.0),
                        height: length(34.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.card_strong)),
                    border: None,
                    radii: [17.0; 4],
                    shadow: None,
                },
            );
            let msg_icon = scene.add_node(
                msg_btn,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E8BD}',
                    size: 14.0,
                    color: theme.look.ink,
                },
            );
            if let Some(n) = scene.nodes.get_mut(msg_icon) {
                n.handlers.transparent_to_hit = true;
            }
            scene.set_tooltip(
                msg_btn,
                Some(&format!("{}{}", crate::l10n::L10n::t("Message "), friend.name)),
            );
            let ev_m = Arc::clone(&self.events);
            let key_m = friend.key.clone();
            if let Some(n) = scene.nodes.get_mut(msg_btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_m.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ActivityUiEvent::OpenChat(key_m.clone()));
                }));
            }

            // Remove friend button
            let ev_rm = Arc::clone(&self.events);
            let f_rm = friend.clone();
            make_action_button(
                scene,
                row,
                theme,
                "Remove",
                false,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_rm
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(ActivityUiEvent::RemoveFriend(f_rm.clone()));
                }),
            );
        }
    }

    pub fn wave_friend(ctx: &Arc<SocialContext>, friend: &Friend) -> bool {
        if ctx.friends.wave(friend) {
            {
                let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
                book.add(AchievementBook::WAVES, 1);
            }
            ctx.push_command(SocialCommand::ShowPeek {
                glyph: None,
                title: crate::l10n::L10n::format_str("You waved at {0}", &[&friend.name]),
                subtitle: String::new(),
                duration_s: 2.5,
            });
            true
        } else {
            let wait = ctx.friends.wave_wait(friend);
            let secs = wait.as_secs_f64().ceil().max(1.0).to_string();
            ctx.push_command(SocialCommand::ShowPeek {
                glyph: None,
                title: crate::l10n::L10n::format_str("You just waved at {0}", &[&friend.name]),
                subtitle: crate::l10n::L10n::format_str("again in {0} s", &[&secs]),
                duration_s: 2.5,
            });
            false
        }
    }

    pub fn remove_friend(ctx: &Arc<SocialContext>, friend: Friend) {
        let friend_key = friend.key.clone();
        {
            let mut chats = ctx.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.forget(&friend_key);
        }
        let ctx_c = Arc::clone(ctx);
        let spawned = spawn_on_ctx(ctx, async move {
            let _ = ctx_c.friends.remove_async(&friend).await;
            ctx_c.push_command(SocialCommand::RefreshHubBadges);
            ctx_c.push_command(SocialCommand::RefreshHubView);
        });
        if !spawned {
            // Synchronous fallback in headless/non-tokio tests: remove from settings list directly
            let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
            s.friends.retain(|f| f.key != friend_key);
            ctx.push_command(SocialCommand::RefreshHubBadges);
            ctx.push_command(SocialCommand::RefreshHubView);
        }
    }

    pub fn drain_and_step(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        state: &mut ActivityStepState<'_>,
    ) -> bool {
        let mut dirty = false;
        let evs: Vec<ActivityUiEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            dirty = true;
            match ev {
                ActivityUiEvent::AddFriend => {
                    ctx.push_command(SocialCommand::OpenHubPage("add".to_string()));
                }
                ActivityUiEvent::OpenChat(key) => {
                    *state.selected_chat_friend = Some(key);
                    ctx.push_command(SocialCommand::OpenHubPage("chat".to_string()));
                }
                ActivityUiEvent::Wave(f) => {
                    Self::wave_friend(ctx, &f);
                }
                ActivityUiEvent::StreamTo(key) => {
                    if !state.pending_stream_targets.contains(&key) {
                        state.pending_stream_targets.push(key);
                    }
                }
                ActivityUiEvent::RemoveFriend(f) => {
                    Self::remove_friend(ctx, f);
                    self.needs_refresh = true;
                }
                ActivityUiEvent::ForgetDevice(dev) => {
                    ctx.friends.forget_device(&dev);
                    self.needs_refresh = true;
                }
            }
        }
        if self.needs_refresh {
            self.render(ctx, scene, theme, state.my_activity, state.stream_available);
            dirty = true;
        }
        dirty
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. AddFriendPageController
// ─────────────────────────────────────────────────────────────────────────────

type RequestButton<'a> = (&'a str, bool, Arc<dyn Fn() + Send + Sync>);

#[derive(Debug, Clone)]
enum AddFriendUiEvent {
    CopyCode,
    CopyMessage,
    NewCode,
    InputChanged(String),
    SubmitAdd,
    CopyLongCode,
    AddBack(Friend),
    AnswerIncoming(Friend, String, bool),
    WithdrawPending(PendingFriendRequest),
}

#[derive(Debug, Clone)]
enum AddFriendAsyncMsg {
    InviteLoaded(Result<OwnInvite, String>),
    AddFinished(bool, String),
    RequestUpdated,
}

pub struct AddFriendPageController {
    pub root: NodeId,
    pub invite: Option<OwnInvite>,
    pub input_text: String,
    pub adding: bool,
    pub saved_code_note: String,
    pub code_note_revert_ms: Option<u64>,
    pub status_text: String,
    pub last_qr_code: Option<String>,
    code_node: NodeId,
    qr_host_node: NodeId,
    code_note_node: NodeId,
    copy_btn: NodeId,
    copy_msg_btn: NodeId,
    new_code_btn: NodeId,
    new_code_label: NodeId,
    input_node: NodeId,
    add_btn: NodeId,
    status_node: NodeId,
    requests_section: NodeId,
    requests_list: NodeId,
    events: Arc<Mutex<Vec<AddFriendUiEvent>>>,
    async_msgs: Arc<Mutex<Vec<AddFriendAsyncMsg>>>,
}

/// Invalid cards read "That code isn't valid."; anything else is the network (C# `IOException`).
fn add_friend_error(err: &SharingError) -> String {
    if matches!(
        err,
        SharingError::Crypto(_) | SharingError::InvalidInput(_) | SharingError::Identity(_)
    ) {
        Diag::log(&format!("Add friend rejected invalid card: {err}"));
        "That code isn't valid.".to_string()
    } else {
        format!("{err}. Check your connection and try again.")
    }
}

fn beam_on(ctx: &SocialContext) -> bool {
    ctx.settings.lock().unwrap_or_else(|e| e.into_inner()).beam
}

fn normalize_friend_code_input(raw: &str) -> String {
    let leading_ws = raw.len() - raw.trim_start().len();
    let after_ws = &raw[leading_ws..];
    if after_ws
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("WNF1."))
    {
        let mut out = String::with_capacity(raw.len());
        out.push_str(&raw[..leading_ws]);
        out.push_str("WNF1.");
        out.push_str(&after_ws[5..]);
        out
    } else {
        raw.to_uppercase()
    }
}

impl AddFriendPageController {
    pub fn invite_message(code: &str) -> String {
        crate::l10n::L10n::format_str("Add me as a friend on Holm: {0} (get Holm at github.com/ademerci/Holm)", &[code])
    }

    pub fn build(
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        add_back_offers: &[Friend],
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let async_msgs = Arc::new(Mutex::new(Vec::new()));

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

        let halves = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(18.0),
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

        let make_half_card = |sc: &mut Scene| -> NodeId {
            sc.add_node(
                halves,
                Style {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: length(0.0),
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(26.0),
                        top: length(24.0),
                        right: length(26.0),
                        bottom: length(24.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(theme.card.clone()),
                    border: None,
                    radii: [theme.round(16.0) as f32; 4],
                    shadow: None,
                },
            )
        };

        let make_heading = |sc: &mut Scene, card: NodeId, glyph: char, bg: Color32, fg: Color32, text: &str| {
            let row = sc.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(12.0),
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
            let tile = sc.add_node(
                row,
                Style {
                    size: Size {
                        width: length(34.0),
                        height: length(34.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(bg)),
                    border: None,
                    radii: [theme.round(10.0) as f32; 4],
                    shadow: None,
                },
            );
            sc.add_node(
                tile,
                Style::default(),
                NodeKind::Icon {
                    codepoint: glyph,
                    size: 16.0,
                    color: fg,
                },
            );
            sc.add_node(
                row,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    text,
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 17.0,
                        weight: 600,
                        color: theme.look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
        };

        // Left card: Your invite code
        let mine_card = make_half_card(scene);
        make_heading(
            scene,
            mine_card,
            '\u{E8C8}',
            theme.accent,
            theme.on_accent,
            "Your invite code",
        );
        let code_node = scene.add_node(
            mine_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(18.0),
                    right: length(0.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Making your code…",
                TextStyle {
                    font_family: "mono".to_string(),
                    font_size: 36.0,
                    weight: 700,
                    color: theme.look.ink,
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let qr_host_node = scene.add_node(
            mine_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(10.0),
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
        scene.set_visible(qr_host_node, false);
        let code_note_node = scene.add_node(
            mine_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let btns = scene.add_node(
            mine_card,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                gap: Size {
                    width: length(8.0),
                    height: length(8.0),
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
        let ev_copy = Arc::clone(&events);
        let copy_btn = make_action_button(
            scene,
            btns,
            theme,
            "Copy code",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_copy
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::CopyCode);
            }),
        );
        let ev_cmsg = Arc::clone(&events);
        let copy_msg_btn = make_action_button(
            scene,
            btns,
            theme,
            "Copy invite message",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_cmsg
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::CopyMessage);
            }),
        );
        let ev_new = Arc::clone(&events);
        let new_code_btn = make_action_button(
            scene,
            btns,
            theme,
            "Revoke and renew",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_new
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::NewCode);
            }),
        );
        scene.set_tooltip(
            new_code_btn,
            Some(&crate::l10n::L10n::t(
                "Makes a new code and revokes the old one here. A copy already fetched can still ask to be added.",
            )),
        );
        let new_code_label = scene
            .nodes
            .get(new_code_btn)
            .and_then(|n| n.children.first().copied())
            .unwrap_or(new_code_btn);

        // Right card: Got a friend's code?
        let theirs_card = make_half_card(scene);
        make_heading(
            scene,
            theirs_card,
            '\u{E8FA}',
            theme.green,
            Look::ink_on_color(theme.green),
            "Got a friend's code?",
        );
        scene.add_node(
            theirs_card,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(14.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Invite codes add friends immediately.",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let entry = scene.add_node(
            theirs_card,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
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
        let inp_box = scene.add_node(
            entry,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: length(0.0),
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
        let input_node = scene.add_node(
            inp_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: String::new(),
                placeholder: "HOLM-XXXX-XXXX-XXXX-XXXX".to_string(),
                multiline: false,
                submit_on_enter: true,
                style: TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 16.0,
                    color: ft.fg,
                    ..TextStyle::default()
                },
                caret_color: Some(theme.accent),
                selection_color: Some(ft.selection),
                ..Default::default()
            }),
        );
        let ev_chg = Arc::clone(&events);
        let ev_sub = Arc::clone(&events);
        if let Some(n) = scene.nodes.get_mut(input_node) {
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_chg
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::InputChanged(txt.to_string()));
            }));
            n.handlers.on_submit = Some(Arc::new(move |_, _| {
                ev_sub
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::SubmitAdd);
            }));
        }
        let ev_add = Arc::clone(&events);
        let add_btn = make_action_button(
            scene,
            entry,
            theme,
            "Add friend",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_add
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::SubmitAdd);
            }),
        );
        set_button_enabled(scene, add_btn, false);

        let status_node = scene.add_node(
            theirs_card,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        // Requests section
        let requests_section = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(22.0),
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
        scene.set_visible(requests_section, false);
        add_section_caption(scene, requests_section, theme, "Requests", 0.0, 8.0);
        let requests_list = scene.add_node(
            requests_section,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(8.0),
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

        // Legacy long code section
        let older_row = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(26.0),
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
        scene.add_node(
            older_row,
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
                "For Holm 1.9.5 or earlier, exchange long friend codes.",
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 12.5,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );
        let ev_old = Arc::clone(&events);
        let older_btn = make_action_button(
            scene,
            older_row,
            theme,
            "Copy my long friend code",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_old
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AddFriendUiEvent::CopyLongCode);
            }),
        );
        if let Some(st) = scene.nodes.get(older_btn).map(|n| {
            let mut s = n.style.clone();
            s.align_self = Some(AlignSelf::FLEX_START);
            s
        }) {
            scene.set_style(older_btn, st);
        }

        let existing_invite = ctx.friends.invites().into_iter().last();
        let mut ctrl = Self {
            root,
            invite: existing_invite.clone(),
            input_text: String::new(),
            adding: false,
            saved_code_note: String::new(),
            code_note_revert_ms: None,
            status_text: String::new(),
            last_qr_code: None,
            code_node,
            qr_host_node,
            code_note_node,
            copy_btn,
            copy_msg_btn,
            new_code_btn,
            new_code_label,
            input_node,
            add_btn,
            status_node,
            requests_section,
            requests_list,
            events,
            async_msgs,
        };
        if let Some(inv) = existing_invite {
            ctrl.apply_invite(scene, theme, Some(inv), None);
        } else if !ctx.selftest_mode {
            ctrl.load_invite(ctx, scene, theme, false);
        } else {
            set_button_enabled(scene, ctrl.copy_btn, false);
            set_button_enabled(scene, ctrl.copy_msg_btn, false);
        }
        ctrl.render_requests(ctx, scene, theme, add_back_offers);
        ctrl
    }

    pub fn load_invite(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        _theme: &HubTheme,
        fresh: bool,
    ) {
        if !beam_on(ctx) {
            let theme = theme_from_ctx(ctx, None);
            self.apply_invite(scene, &theme, None, Some("Turn on Beam in Settings to add friends"));
            return;
        }
        set_button_enabled(scene, self.new_code_btn, false);
        set_button_enabled(scene, self.copy_btn, false);
        set_button_enabled(scene, self.copy_msg_btn, false);
        if fresh || self.invite.is_none() {
            scene.set_text(self.code_node, "Making your code…");
        }
        let msgs = Arc::clone(&self.async_msgs);
        let ctx_c = Arc::clone(ctx);
        let spawned = spawn_on_ctx(ctx, async move {
            let cancel = CancelToken::new();
            let res = ctx_c
                .friends
                .invite_async(fresh, &cancel)
                .await
                .map_err(|e| match e {
                    SharingError::Crypto(_)
                    | SharingError::Identity(_)
                    | SharingError::InvalidInput(_) => {
                        Diag::log(&format!("Couldn't make a friend invite: {e}"));
                        "Your friend identity couldn't be used. Try again or add a new long friend code.".to_string()
                    }
                    other => other.to_string(),
                });
            msgs.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(AddFriendAsyncMsg::InviteLoaded(res));
            ctx_c.push_command(SocialCommand::RefreshHubView);
        });
        if !spawned {
            self.apply_invite(scene, &theme_from_ctx(ctx, None), self.invite.clone(), Some("The invite server couldn't be reached"));
        }
    }

    pub fn apply_invite(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        invite: Option<OwnInvite>,
        error: Option<&str>,
    ) {
        if let Some(inv) = invite {
            self.invite = Some(inv);
        }
        let Some(ref inv) = self.invite else {
            scene.set_text(self.code_node, "No code yet");
            let note = match error {
                Some(e) if e.ends_with('.') => e.to_string(),
                Some(e) if !e.is_empty() => format!("{}. Try again in a moment.", crate::l10n::L10n::t(e)),
                _ => "The invite server couldn't be reached. Check your connection and try again.".to_string(),
            };
            self.saved_code_note = note.clone();
            scene.set_text(self.code_note_node, note);
            scene.set_text(self.new_code_label, "Try again");
            set_button_enabled(scene, self.new_code_btn, true);
            set_button_enabled(scene, self.copy_btn, false);
            set_button_enabled(scene, self.copy_msg_btn, false);
            self.update_qr_preview(scene, theme, None);
            return;
        };
        let code = inv.code.clone();
        scene.set_text(self.code_node, &code);
        let when = format_invite_expiry(inv.expires);
        let note = crate::l10n::L10n::format_str(
            "Adds one friend automatically, then stops working here (or at {0}). Only share with people you trust.",
            &[&when],
        );
        self.saved_code_note = note.clone();
        scene.set_text(self.code_note_node, note);
        scene.set_text(self.new_code_label, "Revoke and renew");
        set_button_enabled(scene, self.new_code_btn, true);
        set_button_enabled(scene, self.copy_btn, true);
        set_button_enabled(scene, self.copy_msg_btn, true);
        self.update_qr_preview(scene, theme, Some(&code));
    }

    fn update_qr_preview(&mut self, scene: &mut Scene, theme: &HubTheme, code: Option<&str>) {
        clear_children(scene, self.qr_host_node);
        let Some(text) = code else {
            self.last_qr_code = None;
            scene.set_visible(self.qr_host_node, false);
            return;
        };
        let Ok(qr) = QrCode::encode_str(text) else {
            self.last_qr_code = None;
            scene.set_visible(self.qr_host_node, false);
            return;
        };
        self.last_qr_code = Some(text.to_string());
        let side_px = 76.0_f32;
        let quiet = 2usize;
        let total = (qr.size() + quiet * 2) as f32;
        let cell = side_px / total;
        let mut pb = VectorPathBuilder::new();
        for y in 0..qr.size() {
            for x in 0..qr.size() {
                if qr.get(x, y) {
                    let rx = (x + quiet) as f32 * cell;
                    let ry = (y + quiet) as f32 * cell;
                    pb.move_to([rx, ry])
                        .line_to([rx + cell, ry])
                        .line_to([rx + cell, ry + cell])
                        .line_to([rx, ry + cell])
                        .close();
                }
            }
        }
        let wrap = scene.add_node(
            self.qr_host_node,
            Style {
                size: Size {
                    width: length(side_px),
                    height: length(side_px),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::WHITE)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.line),
                    width: 1.0,
                }),
                radii: [theme.round(8.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            wrap,
            Style {
                size: Size {
                    width: length(side_px),
                    height: length(side_px),
                },
                ..Default::default()
            },
            NodeKind::Vector(Box::new(VectorNodeData {
                path: pb.build(),
                fill: Some(Brush::Solid(Color32::BLACK)),
                even_odd: false,
                stroke: None,
                glow: None,
            })),
        );
        scene.set_visible(self.qr_host_node, true);
    }

    pub fn show_copy_feedback(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        text: &str,
        ok: bool,
        now_ms: u64,
    ) {
        scene.set_text(self.code_note_node, text);
        if let Some(n) = scene.nodes.get_mut(self.code_note_node)
            && let NodeKind::Text(ref mut td) = n.kind
        {
            td.style.color = if ok { theme.green } else { theme.red };
            td.cached_layout = None;
            scene.mark_dirty(self.code_note_node, DirtyFlags::PAINT);
        }
        self.code_note_revert_ms = Some(now_ms.saturating_add(COPY_FEEDBACK_MS));
    }

    pub fn step_timers(&mut self, scene: &mut Scene, theme: &HubTheme, now_ms: u64) -> bool {
        if let Some(until) = self.code_note_revert_ms
            && now_ms >= until
        {
            self.code_note_revert_ms = None;
            scene.set_text(self.code_note_node, &self.saved_code_note);
            if let Some(n) = scene.nodes.get_mut(self.code_note_node)
                && let NodeKind::Text(ref mut td) = n.kind
            {
                td.style.color = theme.dim;
                td.cached_layout = None;
                scene.mark_dirty(self.code_note_node, DirtyFlags::PAINT);
            }
            return true;
        }
        false
    }

    pub fn set_status(&mut self, scene: &mut Scene, color: Color32, text: &str) {
        self.status_text = text.to_string();
        scene.set_text(self.status_node, text);
        if let Some(n) = scene.nodes.get_mut(self.status_node)
            && let NodeKind::Text(ref mut td) = n.kind
        {
            td.style.color = color;
            td.cached_layout = None;
            scene.mark_dirty(self.status_node, DirtyFlags::PAINT);
        }
    }

    pub fn set_input_text(&mut self, scene: &mut Scene, raw: &str) {
        let normalized = normalize_friend_code_input(raw);
        self.input_text = normalized.clone();
        if let Some(n) = scene.nodes.get_mut(self.input_node)
            && let NodeKind::TextInput(ref mut ti) = n.kind
            && ti.text != normalized
        {
            ti.text = normalized;
            ti.caret_index = ti.caret_index.min(ti.text.len());
            ti.cached_layout = None;
            scene.mark_dirty(self.input_node, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
        let enabled = !self.adding && self.input_text.trim().chars().count() >= 10;
        set_button_enabled(scene, self.add_btn, enabled);
    }

    /// Uses a friend invite code (C# `AddFriendByCodeAsync`, invite branch); also used by the copied-invite card.
    pub async fn add_friend_by_invite_async(
        friends: &FriendsService,
        code: &str,
        cancel: &CancelToken,
    ) -> (bool, String) {
        match friends
            .use_invite_async(code, Duration::from_secs(25), cancel)
            .await
        {
            Ok((InviteResult::Added, Some(card))) => {
                (true, crate::l10n::L10n::format_str("You and {0} are now friends.", &[&card.name]))
            }
            Ok((InviteResult::Added, None)) => (true, "You are now friends.".to_string()),
            Ok((InviteResult::Sent, Some(card))) => (
                true,
                crate::l10n::L10n::format_str(
                    "Sent to {0}. You'll be friends as soon as their Holm is on.",
                    &[&card.name],
                ),
            ),
            Ok((InviteResult::Sent, None)) => (
                true,
                "Sent. You'll be friends as soon as their Holm is on.".to_string(),
            ),
            // Already friends counts as done, as in C#.
            Ok((InviteResult::AlreadyFriends, Some(card))) => {
                (true, crate::l10n::L10n::format_str("{0} is already your friend.", &[&card.name]))
            }
            Ok((InviteResult::AlreadyFriends, None)) => {
                (true, "Already friends.".to_string())
            }
            Ok((InviteResult::OwnCode, _)) => (
                false,
                "That's your own code: send it to a friend.".to_string(),
            ),
            Ok((InviteResult::NotFound, _)) => (
                false,
                "That code doesn't work. It may have run out: ask your friend for a new one."
                    .to_string(),
            ),
            Err(err) => (false, add_friend_error(&err)),
        }
    }

    pub async fn add_friend_by_code_async(ctx: &SocialContext, raw: &str) -> (bool, String) {
        let beam_on = ctx
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .beam;
        if !beam_on {
            return (false, "Turn on Beam in Settings to add friends.".to_string());
        }
        if let Some(code) = FriendInvite::find(Some(raw)) {
            return Self::add_friend_by_invite_async(&ctx.friends, &code, &CancelToken::new()).await;
        }
        if let Some(card) = FriendIdentity::parse_friend_code(Some(raw)) {
            if ctx.friends.is_me(&card) {
                return (false, "That's your own friend code.".to_string());
            }
            if ctx.friends.find(&card.key).is_some() {
                return (true, crate::l10n::L10n::format_str("{0} is already your friend.", &[&card.name]));
            }
            let cancel = CancelToken::new();
            return match ctx
                .friends
                .request_add_async(card.clone(), Duration::from_secs(25), &cancel, None)
                .await
            {
                Ok(FriendRequestResult::Accepted) => {
                    (true, crate::l10n::L10n::format_str("You and {0} are now friends.", &[&card.name]))
                }
                Ok(FriendRequestResult::Declined) => (false, crate::l10n::L10n::format_str("{0} declined.", &[&card.name])),
                Ok(FriendRequestResult::NoResponse) => (
                    true,
                    crate::l10n::L10n::format_str(
                        "Request sent to {0}. You'll be friends once they accept it in their notch.",
                        &[&card.name],
                    ),
                ),
                Err(err) => (false, add_friend_error(&err)),
            };
        }
        (
            false,
            "That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ.".to_string(),
        )
    }

    pub fn submit_add(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
    ) {
        let trimmed = self.input_text.trim().to_string();
        if self.adding || trimmed.chars().count() < 10 {
            return;
        }
        self.adding = true;
        set_button_enabled(scene, self.add_btn, false);
        self.set_status(scene, theme.dim, "Adding…");
        let msgs = Arc::clone(&self.async_msgs);
        let ctx_c = Arc::clone(ctx);
        let spawned = spawn_on_ctx(ctx, async move {
            let (ok, msg) = Self::add_friend_by_code_async(&ctx_c, &trimmed).await;
            msgs.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(AddFriendAsyncMsg::AddFinished(ok, msg));
            ctx_c.push_command(SocialCommand::RefreshHubBadges);
            ctx_c.push_command(SocialCommand::RefreshHubView);
        });
        if !spawned {
            // Offline non-runtime validation fallback
            self.adding = false;
            set_button_enabled(scene, self.add_btn, true);
            let beam_on = ctx
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .beam;
            if !beam_on {
                self.set_status(scene, theme.red, "Turn on Beam in Settings to add friends.");
            } else if FriendInvite::find(Some(&self.input_text)).is_none()
                && FriendIdentity::parse_friend_code(Some(&self.input_text)).is_none()
            {
                self.set_status(
                    scene,
                    theme.red,
                    "That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ.",
                );
            } else {
                self.set_status(scene, theme.red, "That code isn't valid.");
            }
        }
    }

    pub fn render_requests(
        &self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        add_back_offers: &[Friend],
    ) {
        clear_children(scene, self.requests_list);
        let incoming = ctx.friends.incoming();
        let pending = ctx.friends.pending();
        let mut count = 0usize;

        for card in add_back_offers {
            if ctx.friends.find(&card.key).is_some() {
                continue;
            }
            count += 1;
            let ev_ab = Arc::clone(&self.events);
            let c = card.clone();
            self.add_request_row(
                scene,
                theme,
                card,
                "Added you as a friend",
                vec![("Add back", true, Arc::new(move || {
                    ev_ab
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(AddFriendUiEvent::AddBack(c.clone()));
                }))],
            );
        }

        for req in &incoming {
            count += 1;
            let ev_acc = Arc::clone(&self.events);
            let c1 = req.card.clone();
            let id1 = req.request_id.clone();
            let ev_dec = Arc::clone(&self.events);
            let c2 = req.card.clone();
            let id2 = req.request_id.clone();
            self.add_request_row(
                scene,
                theme,
                &req.card,
                "wants to be your friend",
                vec![
                    (
                        "Accept",
                        true,
                        Arc::new(move || {
                            ev_acc
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(AddFriendUiEvent::AnswerIncoming(
                                    c1.clone(),
                                    id1.clone(),
                                    true,
                                ));
                        }),
                    ),
                    (
                        "Decline",
                        false,
                        Arc::new(move || {
                            ev_dec
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(AddFriendUiEvent::AnswerIncoming(
                                    c2.clone(),
                                    id2.clone(),
                                    false,
                                ));
                        }),
                    ),
                ],
            );
        }

        for pend in &pending {
            count += 1;
            let line = if pend.by_invite {
                "joins as soon as their Holm is on"
            } else {
                "still has to accept your request"
            };
            let ev_wd = Arc::clone(&self.events);
            let p_clone = pend.clone();
            self.add_request_row(
                scene,
                theme,
                &pend.card,
                line,
                vec![(
                    "Withdraw",
                    false,
                    Arc::new(move || {
                        ev_wd
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(AddFriendUiEvent::WithdrawPending(p_clone.clone()));
                    }),
                )],
            );
        }

        scene.set_visible(self.requests_section, count > 0);
    }

    fn add_request_row(
        &self,
        scene: &mut Scene,
        theme: &HubTheme,
        card: &Friend,
        line: &str,
        buttons: Vec<RequestButton<'_>>,
    ) {
        let row = scene.add_node(
            self.requests_list,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(14.0),
                    top: length(10.0),
                    right: length(14.0),
                    bottom: length(10.0),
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
        build_face_circle(
            scene,
            row,
            theme,
            &card.name,
            friend_face_color(card),
            38.0,
            false,
            DevRanks::of(Some(&card.key)),
        );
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
                margin: taffy::Rect {
                    left: length(12.0),
                    top: length(0.0),
                    right: length(8.0),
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
        scene.add_node(
            words,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::verbatim(
                &card.name,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 14.0,
                    weight: 600,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            words,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                line,
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 12.5,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let actions = scene.add_node(
            row,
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
        for (lbl, primary, cb) in buttons {
            make_action_button(
                scene,
                actions,
                theme,
                lbl,
                primary,
                taffy::Rect::zero(),
                cb,
            );
        }
    }

    pub fn drain_and_step(
        &mut self,
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        theme: &HubTheme,
        add_back_offers: &mut Vec<Friend>,
        now_ms: u64,
    ) -> bool {
        let mut dirty = self.step_timers(scene, theme, now_ms);

        let evs: Vec<AddFriendUiEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for ev in evs {
            dirty = true;
            match ev {
                AddFriendUiEvent::CopyCode => {
                    if let Some(ref inv) = self.invite {
                        ctx.push_command(SocialCommand::CopyToClipboard(inv.code.clone()));
                        self.show_copy_feedback(scene, theme, "Code copied", true, now_ms);
                    }
                }
                AddFriendUiEvent::CopyMessage => {
                    if let Some(ref inv) = self.invite {
                        ctx.push_command(SocialCommand::CopyToClipboard(Self::invite_message(
                            &inv.code,
                        )));
                        self.show_copy_feedback(
                            scene,
                            theme,
                            "Message copied: paste it into any chat",
                            true,
                            now_ms,
                        );
                    }
                }
                AddFriendUiEvent::NewCode => {
                    self.load_invite(ctx, scene, theme, true);
                }
                AddFriendUiEvent::InputChanged(s) => {
                    self.set_input_text(scene, &s);
                }
                AddFriendUiEvent::SubmitAdd => {
                    self.submit_add(ctx, scene, theme);
                }
                AddFriendUiEvent::CopyLongCode => {
                    if beam_on(ctx)
                        && let Ok(me) = ctx.friends.ensure_me()
                    {
                        ctx.push_command(SocialCommand::CopyToClipboard(me.friend_code()));
                        self.show_copy_feedback(
                            scene,
                            theme,
                            "Long friend code copied",
                            true,
                            now_ms,
                        );
                    }
                }
                AddFriendUiEvent::AddBack(card) => {
                    add_back_offers.retain(|f| f.key != card.key);
                    self.render_requests(ctx, scene, theme, add_back_offers);
                    let msgs = Arc::clone(&self.async_msgs);
                    let ctx_c = Arc::clone(ctx);
                    spawn_on_ctx(ctx, async move {
                        let _ = ctx_c.friends.add_async(card, false).await;
                        msgs.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(AddFriendAsyncMsg::RequestUpdated);
                        ctx_c.push_command(SocialCommand::RefreshHubBadges);
                        ctx_c.push_command(SocialCommand::RefreshHubView);
                    });
                }
                AddFriendUiEvent::AnswerIncoming(card, req_id, accept) => {
                    let msgs = Arc::clone(&self.async_msgs);
                    let ctx_c = Arc::clone(ctx);
                    let spawned = spawn_on_ctx(ctx, async move {
                        let cancel = CancelToken::new();
                        let _ = ctx_c
                            .friends
                            .respond_to_friend_request_async(card, &req_id, accept, &cancel)
                            .await;
                        msgs.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(AddFriendAsyncMsg::RequestUpdated);
                        ctx_c.push_command(SocialCommand::RefreshHubBadges);
                        ctx_c.push_command(SocialCommand::RefreshHubView);
                    });
                    if !spawned {
                        self.render_requests(ctx, scene, theme, add_back_offers);
                    }
                }
                AddFriendUiEvent::WithdrawPending(pend) => {
                    let msgs = Arc::clone(&self.async_msgs);
                    let ctx_c = Arc::clone(ctx);
                    let spawned = spawn_on_ctx(ctx, async move {
                        ctx_c.friends.cancel_request_async(&pend).await;
                        msgs.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(AddFriendAsyncMsg::RequestUpdated);
                        ctx_c.push_command(SocialCommand::RefreshHubBadges);
                        ctx_c.push_command(SocialCommand::RefreshHubView);
                    });
                    if !spawned {
                        self.render_requests(ctx, scene, theme, add_back_offers);
                    }
                }
            }
        }

        let msgs: Vec<AddFriendAsyncMsg> = {
            let mut g = self.async_msgs.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        for m in msgs {
            dirty = true;
            match m {
                AddFriendAsyncMsg::InviteLoaded(Ok(inv)) => {
                    self.apply_invite(scene, theme, Some(inv), None);
                }
                AddFriendAsyncMsg::InviteLoaded(Err(err)) => {
                    self.apply_invite(scene, theme, None, Some(&err));
                }
                AddFriendAsyncMsg::AddFinished(ok, msg) => {
                    self.adding = false;
                    self.set_status(scene, if ok { theme.green } else { theme.red }, &msg);
                    if ok {
                        self.set_input_text(scene, "");
                    } else {
                        let enabled = self.input_text.trim().chars().count() >= 10;
                        set_button_enabled(scene, self.add_btn, enabled);
                    }
                    self.render_requests(ctx, scene, theme, add_back_offers);
                }
                AddFriendAsyncMsg::RequestUpdated => {
                    self.render_requests(ctx, scene, theme, add_back_offers);
                }
            }
        }
        dirty
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. AchievementsPageController
// ─────────────────────────────────────────────────────────────────────────────

pub struct AchievementsPageController {
    pub root: NodeId,
}

impl AchievementsPageController {
    pub fn build(
        ctx: &Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
    ) -> Self {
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
        let ctrl = Self { root };
        ctrl.render(ctx, scene, theme);
        ctrl
    }

    pub fn render(&self, ctx: &Arc<SocialContext>, scene: &mut Scene, theme: &HubTheme) {
        clear_children(scene, self.root);
        let book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
        let unlocked = book.unlocked_count();
        let total = AchievementBook::ALL.len();

        // Summary card
        let summary_card = scene.add_node(
            self.root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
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
        let trophy_tile = scene.add_node(
            summary_card,
            Style {
                size: Size {
                    width: length(56.0),
                    height: length(56.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.0,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(16.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Look::vertical_gradient(&[
                    (0xFFFF_D66B, 0.0),
                    (0xFFFF_9F0A, 1.0),
                ])),
                border: None,
                radii: [theme.round(16.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            trophy_tile,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E734}',
                size: 26.0,
                color: theme.look.ink,
            },
        );
        let words = scene.add_node(
            summary_card,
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
        scene.add_node(
            words,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                crate::l10n::L10n::format_str("{0} of {1} unlocked", &[&unlocked.to_string(), &total.to_string()]),
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 18.0,
                    weight: 600,
                    color: theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            words,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(2.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                if unlocked == total {
                    "You have them all."
                } else {
                    "Your friends see how many you have."
                },
                TextStyle {
                    font_family: theme.look.font_key().to_string(),
                    font_size: 12.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        add_progress_bar(
            scene,
            words,
            theme,
            unlocked as f64 / total.max(1) as f64,
            theme.gold,
            8.0,
            false,
        );

        // Cards grid
        let wrap = scene.add_node(
            self.root,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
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

        for ach in sorted_achievements(&book) {
            let done = book.is_unlocked(ach);
            let value = book.value(ach.counter).min(ach.goal).max(0);
            let color = Color32(ach.argb);
            let card = scene.add_node(
                wrap,
                Style {
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: length(203.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(14.0),
                        top: length(14.0),
                        right: length(14.0),
                        bottom: length(14.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(10.0),
                        bottom: length(10.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(if done {
                        Brush::Solid(theme.card_strong)
                    } else {
                        theme.card.clone()
                    }),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(if done {
                            color.with_alpha(0x55)
                        } else {
                            Color32::TRANSPARENT
                        }),
                        width: 1.0,
                    }),
                    radii: [theme.round(12.0) as f32; 4],
                    shadow: None,
                },
            );

            let top = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
            let glyph = ach.glyph.chars().next().unwrap_or('\u{E734}');
            build_icon_tile(
                scene,
                top,
                theme,
                IconTileSpec {
                    glyph,
                    color,
                    size: 42.0,
                    margin_right: 12.0,
                    dim_locked: !done,
                },
            );
            let c_words = scene.add_node(
                top,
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
            scene.add_node(
                c_words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    ach.title,
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 13.0,
                        weight: 600,
                        color: if done { theme.look.ink } else { theme.dim },
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            scene.add_node(
                c_words,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    ach.description,
                    TextStyle {
                        font_family: theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );

            let foot = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(12.0),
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
            if done {
                let text = book
                    .unlocked_at(ach)
                    .map(format_unlocked_date)
                    .unwrap_or_else(|| "Unlocked".to_string());
                scene.add_node(
                    foot,
                    Style::default(),
                    NodeKind::Text(Box::new(TextNodeData::new(
                        text,
                        TextStyle {
                            font_family: theme.look.font_key().to_string(),
                            font_size: 11.0,
                            weight: 600,
                            color,
                            ..TextStyle::default()
                        },
                    ))),
                );
            } else {
                add_progress_bar(
                    scene,
                    foot,
                    theme,
                    value as f64 / ach.goal.max(1) as f64,
                    color,
                    6.0,
                    true,
                );
                scene.add_node(
                    foot,
                    Style {
                        margin: taffy::Rect {
                            left: length(10.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        format!("{value}/{}", ach.goal),
                        TextStyle {
                            font_family: theme.look.font_key().to_string(),
                            font_size: 11.0,
                            color: theme.faint,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. Public Entrypoints for M5b-5 (`social/mod.rs`) & Tests
// ─────────────────────────────────────────────────────────────────────────────

pub fn build_account_page(ctx: &Arc<SocialContext>, scene: &mut Scene, parent: NodeId) {
    let cached = {
        let rt = runtime_for(ctx);
        let g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.last_theme.clone()
    };
    let theme = theme_from_ctx(ctx, cached.as_ref());
    build_account_page_with_theme(ctx, scene, parent, &theme);
}

pub fn build_account_page_with_theme(
    ctx: &Arc<SocialContext>,
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
) {
    let offer = {
        let rt = runtime_for(ctx);
        let g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.first_start_offer
    };
    let ctrl = AccountPageController::build(ctx, scene, parent, theme, offer);
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    g.last_theme = Some(theme.clone());
    g.account = Some(ctrl);
}

pub fn build_social_page(
    ctx: &Arc<SocialContext>,
    key: &str,
    scene: &mut Scene,
    parent: NodeId,
) -> bool {
    let cached = {
        let rt = runtime_for(ctx);
        let g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.last_theme.clone()
    };
    let theme = theme_from_ctx(ctx, cached.as_ref());
    build_social_page_with_theme(ctx, key, scene, parent, &theme)
}

pub fn build_social_page_with_theme(
    ctx: &Arc<SocialContext>,
    key: &str,
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
) -> bool {
    let norm = key.trim().to_ascii_lowercase();
    if !matches!(norm.as_str(), "activity" | "achievements" | "add") {
        return false;
    }
    let now_ms = ctx.current_now_ms();
    let (my_activity, stream_available, add_back_offers) = {
        let rt = runtime_for(ctx);
        let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.last_theme = Some(theme.clone());
        g.active_page = Some(norm.clone());
        g.activity = None;
        g.add_friend = None;
        g.achievements = None;
        (
            g.my_activity.clone(),
            g.stream_available,
            g.add_back_offers.clone(),
        )
    };

    match norm.as_str() {
        "activity" => {
            let ctrl = ActivityPageController::build(
                ctx,
                scene,
                parent,
                theme,
                my_activity.as_ref(),
                stream_available,
                now_ms,
            );
            let rt = runtime_for(ctx);
            rt.lock().unwrap_or_else(|e| e.into_inner()).activity = Some(ctrl);
        }
        "achievements" => {
            let ctrl = AchievementsPageController::build(ctx, scene, parent, theme);
            let rt = runtime_for(ctx);
            rt.lock().unwrap_or_else(|e| e.into_inner()).achievements = Some(ctrl);
        }
        "add" => {
            let ctrl =
                AddFriendPageController::build(ctx, scene, parent, theme, &add_back_offers);
            let rt = runtime_for(ctx);
            rt.lock().unwrap_or_else(|e| e.into_inner()).add_friend = Some(ctrl);
        }
        _ => return false,
    }
    true
}

pub fn on_page_shown(ctx: &Arc<SocialContext>, key: &str) {
    let norm = key.trim().to_ascii_lowercase();
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    g.active_page = Some(norm.clone());
    if norm == "activity" {
        let now_ms = ctx.current_now_ms();
        if let Some(ref mut act) = g.activity {
            act.last_asked_ms = now_ms;
        }
        drop(g);
        ctx.friends.ping_all(30);
    }
}

pub fn on_hub_closed(ctx: &Arc<SocialContext>) {
    release_runtime(ctx);
}

/// The activity page is shown: it asks and re-renders on a clock.
pub fn needs_tick(ctx: &Arc<SocialContext>) -> bool {
    let rt = runtime_for(ctx);
    let g = rt.lock().unwrap_or_else(|e| e.into_inner());
    g.activity.is_some() && g.active_page.as_deref() == Some("activity")
}

pub fn on_tick(ctx: &Arc<SocialContext>, now_ms: u64) {
    let rt = runtime_for(ctx);
    let mut should_ping = false;
    {
        let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
        let active_is_activity = g.active_page.as_deref() == Some("activity");
        if let Some(ref mut act) = g.activity
            && active_is_activity
        {
            if now_ms.saturating_sub(act.last_asked_ms) >= ACTIVITY_ASK_EVERY_MS {
                act.last_asked_ms = now_ms;
                should_ping = true;
            }
            if now_ms.saturating_sub(act.last_tick_ms) >= ACTIVITY_TICK_EVERY_MS {
                act.last_tick_ms = now_ms;
                act.needs_refresh = true;
            }
        }
    }
    if should_ping {
        ctx.friends.ping_all(30);
    }
}

/// Asks the shown friends page to re-render its lists and state in place on the next step,
/// keeping typed text, scroll position and pending results (C# re-renders, never rebuilds).
pub fn request_refresh(ctx: &Arc<SocialContext>) {
    let rt = runtime_for(ctx);
    rt.lock().unwrap_or_else(|e| e.into_inner()).refresh_requested = true;
}

pub fn drain_and_step(ctx: &Arc<SocialContext>, scene: &mut Scene, now_ms: u64) -> bool {
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    let theme = theme_from_ctx(ctx, g.last_theme.as_ref());
    let mut dirty = false;
    // Controllers of pages no longer shown keep stale nodes: only the shown page re-renders.
    let refresh = std::mem::take(&mut g.refresh_requested);
    let shown = g.active_page.clone().unwrap_or_default();
    if refresh {
        match shown.as_str() {
            "activity" => {
                if let Some(ref mut act) = g.activity {
                    act.needs_refresh = true;
                }
            }
            "achievements" => {
                if let Some(ref ach) = g.achievements {
                    ach.render(ctx, scene, &theme);
                    dirty = true;
                }
            }
            "add" => {
                if let Some(ref add) = g.add_friend {
                    add.render_requests(ctx, scene, &theme, &g.add_back_offers);
                    dirty = true;
                }
            }
            _ => {}
        }
    }

    if let Some(mut acc) = g.account.take() {
        drop(g);
        if refresh && shown == "profile" {
            acc.refresh(ctx, scene, &theme);
            dirty = true;
        }
        dirty |= acc.drain_and_step(ctx, scene, &theme);
        g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.account = Some(acc);
    }
    if let Some(mut act) = g.activity.take() {
        let my_act = g.my_activity.clone();
        let stream_avail = g.stream_available;
        let mut sel_chat = g.selected_chat_friend.take();
        let mut stream_targets = std::mem::take(&mut g.pending_stream_targets);
        drop(g);
        dirty |= act.drain_and_step(
            ctx,
            scene,
            &theme,
            &mut ActivityStepState {
                my_activity: my_act.as_ref(),
                stream_available: stream_avail,
                selected_chat_friend: &mut sel_chat,
                pending_stream_targets: &mut stream_targets,
            },
        );
        g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.activity = Some(act);
        if sel_chat.is_some() {
            g.selected_chat_friend = sel_chat;
        }
        g.pending_stream_targets.extend(stream_targets);
    }
    if let Some(mut add) = g.add_friend.take() {
        let mut offers = std::mem::take(&mut g.add_back_offers);
        drop(g);
        dirty |= add.drain_and_step(ctx, scene, &theme, &mut offers, now_ms);
        g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.add_friend = Some(add);
        g.add_back_offers = offers;
    }
    dirty
}

pub fn choose_identity(ctx: &Arc<SocialContext>, use_account: bool) {
    let Some(acc) = ctx.account.clone() else {
        return;
    };
    let ctx_c = Arc::clone(ctx);
    spawn_on_ctx(ctx, async move {
        acc.choose_identity_async(use_account).await;
        ctx_c.push_command(SocialCommand::RefreshHubView);
    });
}

pub fn sync_now(ctx: &Arc<SocialContext>) {
    let Some(acc) = ctx.account.clone() else {
        return;
    };
    let ctx_c = Arc::clone(ctx);
    spawn_on_ctx(ctx, async move {
        acc.sync_async().await;
        ctx_c.push_command(SocialCommand::RefreshHubView);
    });
}

pub fn sign_out(ctx: &Arc<SocialContext>) {
    if let Some(ref acc) = ctx.account {
        acc.sign_out();
    }
    ctx.push_command(SocialCommand::RefreshHubView);
}

pub fn delete_account(ctx: &Arc<SocialContext>) {
    let Some(acc) = ctx.account.clone() else {
        return;
    };
    let ctx_c = Arc::clone(ctx);
    spawn_on_ctx(ctx, async move {
        match acc.delete_async().await {
            Ok(()) => {
                ctx_c.push_command(SocialCommand::RefreshHubView);
            }
            Err(err) => {
                ctx_c.push_command(SocialCommand::ShowHubDialog(HubDialogRequest {
                    kind_tag: "InfoOnly".to_string(),
                    title: "Couldn't delete the account".to_string(),
                    message: err.message,
                    buttons: vec![("OK".to_string(), 0)],
                }));
            }
        }
    });
}

pub fn open_offer_account(ctx: &Arc<SocialContext>) {
    {
        let rt = runtime_for(ctx);
        let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
        g.first_start_offer = true;
    }
    ctx.push_command(SocialCommand::OpenHubPage("profile".to_string()));
}

pub fn on_files_picked(ctx: &Arc<SocialContext>, tag: &str, paths: Vec<PathBuf>) {
    if tag != "profile-picture" {
        return;
    }
    let Some(path) = paths.into_iter().next() else {
        return;
    };
    let Ok(raw) = std::fs::read(&path) else {
        return;
    };
    let Ok(encoded) = crate::windows::settings::social_shell::encode_profile_picture(&raw) else {
        return;
    };
    {
        let mut s = ctx.settings.lock().unwrap_or_else(|e| e.into_inner());
        s.profile_picture = Some(STANDARD.encode(&encoded));
        s.save();
    }
    {
        let mut book = ctx.achievements.lock().unwrap_or_else(|e| e.into_inner());
        book.set(AchievementBook::PROFILE_PICTURE, 1);
    }
    if let Some(ref acc) = ctx.account {
        acc.on_local_change();
    }
    ctx.push_command(SocialCommand::SettingsMutated);
    ctx.push_command(SocialCommand::RefreshHubView);
}

/// People who added us while the notch was busy are kept, capped (C# `MaxAddBack`).
pub const MAX_ADD_BACK: usize = 32;

pub fn record_add_back_offer(ctx: &Arc<SocialContext>, card: Friend) {
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    if !g.add_back_offers.iter().any(|f| f.key == card.key) {
        if g.add_back_offers.len() >= MAX_ADD_BACK {
            g.add_back_offers.remove(0);
        }
        g.add_back_offers.push(card);
    }
}

pub fn remove_add_back_offer(ctx: &Arc<SocialContext>, key: &str) {
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    g.add_back_offers.retain(|f| f.key != key);
}

pub fn set_my_activity(ctx: &Arc<SocialContext>, activity: Option<FriendActivity>) {
    let rt = runtime_for(ctx);
    rt.lock().unwrap_or_else(|e| e.into_inner()).my_activity = activity;
}

pub fn set_stream_available(ctx: &Arc<SocialContext>, available: bool) {
    let rt = runtime_for(ctx);
    rt.lock()
        .unwrap_or_else(|e| e.into_inner())
        .stream_available = available;
}

pub fn take_selected_chat_friend(ctx: &Arc<SocialContext>) -> Option<String> {
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    g.selected_chat_friend.take()
}

pub fn take_pending_stream_targets(ctx: &Arc<SocialContext>) -> Vec<String> {
    let rt = runtime_for(ctx);
    let mut g = rt.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut g.pending_stream_targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::settings::AppSettings;
    use holm_core::sharing::DevRanks;
    use holm_platform::PlatformServices;
    use holm_ui::QueueUiDispatcher;
    use tempfile::TempDir;

    use crate::state::AppContext;

    fn test_social_ctx(dir: &TempDir) -> Arc<SocialContext> {
        let app = AppContext::new(
            PlatformServices::none_in(dir.path()),
            Arc::new(QueueUiDispatcher::new()),
        );
        SocialContext::new_in_folder(&app, Some(dir.path().to_path_buf()))
    }

    fn collect_texts(scene: &Scene, node: NodeId, out: &mut Vec<String>) {
        if let Some(n) = scene.nodes.get(node) {
            if let NodeKind::Text(ref td) = n.kind {
                out.push(td.text.clone());
            }
            for &ch in &n.children {
                collect_texts(scene, ch, out);
            }
        }
    }

    fn count_ring_borders(scene: &Scene, node: NodeId, color: Color32) -> usize {
        let mut count = 0usize;
        if let Some(n) = scene.nodes.get(node) {
            if let NodeKind::Container {
                border: Some(ref b),
                ..
            } = n.kind
                && matches!(b.brush, Brush::Solid(c) if c == color)
            {
                count += 1;
            }
            for &ch in &n.children {
                count += count_ring_borders(scene, ch, color);
            }
        }
        count
    }

    #[test]
    fn activity_page_renders_dev_and_admin_rank_rings_and_badges() {
        let dir = TempDir::new().unwrap();
        let ctx = test_social_ctx(&dir);
        let admin_key = DevRanks::KEYS[0].0.to_string();
        let dev_key = DevRanks::KEYS[1].0.to_string();

        {
            let mut s = ctx.settings.lock().unwrap();
            s.friends = vec![
                Friend {
                    key: admin_key.clone(),
                    name: "Adem".to_string(),
                    topic: "t-adem".to_string(),
                    ..Default::default()
                },
                Friend {
                    key: dev_key.clone(),
                    name: "Ayaan".to_string(),
                    topic: "t-ayaan".to_string(),
                    ..Default::default()
                },
                Friend {
                    key: "regular-key".to_string(),
                    name: "Carl".to_string(),
                    topic: "t-carl".to_string(),
                    ..Default::default()
                },
            ];
        }
        let mut scene = Scene::new();
        let root = scene.root;
        let theme = HubTheme::from_settings(&AppSettings::default());
        assert!(build_social_page_with_theme(&ctx, "activity", &mut scene, root, &theme));

        let mut texts = Vec::new();
        collect_texts(&scene, root, &mut texts);
        assert!(texts.iter().any(|t| t == "Admin"));
        assert!(texts.iter().any(|t| t == "Dev"));
        assert_eq!(count_ring_borders(&scene, root, theme.gold), 1);
        assert_eq!(count_ring_borders(&scene, root, theme.accent), 1);

        on_hub_closed(&ctx);
    }

    #[test]
    fn add_friend_page_shows_revoke_and_renew_and_clean_crypto_error() {
        let dir = TempDir::new().unwrap();
        let mut app = AppContext::new(
            PlatformServices::none_in(dir.path()),
            Arc::new(QueueUiDispatcher::new()),
        );
        app.selftest_mode = true;
        let ctx = SocialContext::new_in_folder(&app, Some(dir.path().to_path_buf()));
        let mut scene = Scene::new();
        let root = scene.root;
        let theme = HubTheme::from_settings(&AppSettings::default());

        let mut ctrl = AddFriendPageController::build(&ctx, &mut scene, root, &theme, &[]);
        let mut texts = Vec::new();
        collect_texts(&scene, root, &mut texts);
        assert!(texts.iter().any(|t| t == "Revoke and renew"));

        ctrl.apply_invite(
            &mut scene,
            &theme,
            None,
            Some("Your friend identity couldn't be used. Try again or add a new long friend code."),
        );
        assert_eq!(
            ctrl.saved_code_note,
            "Your friend identity couldn't be used. Try again or add a new long friend code."
        );

        let future = Timestamp::now().as_second() + 3600;
        ctrl.apply_invite(
            &mut scene,
            &theme,
            Some(OwnInvite {
                code: "HOLM-AAAA-BBBB-CCCC-DDDD".to_string(),
                proof: "p".to_string(),
                expires: future,
            }),
            None,
        );
        assert!(
            ctrl.saved_code_note
                .starts_with("Adds one friend automatically, then stops working here")
        );
        let mut texts_after = Vec::new();
        collect_texts(&scene, root, &mut texts_after);
        assert!(texts_after.iter().any(|t| t == "Revoke and renew"));

        on_hub_closed(&ctx);
    }
}

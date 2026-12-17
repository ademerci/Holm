//! Encrypted Chat (`ChatPage`), Quick Reaction Bar, 64-Emoji Picker, GIPHY Picker
//! (`ChatExtras`), and `GifPlayer`/`GifCache`/`GifSearch` lifecycle (`M5b-3`).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::settings::{AppSettings, Friend};
use holm_core::sharing::{
    CancelToken, ChatCrypto, ChatGroup, ChatMessageMeta, ChatReaction, ChatState, ChatStore,
    ChatText, DevRank, DevRanks, FriendMessage, FriendProfile, FriendsService, clean_gif_url,
    from_typed_gif_url, new_guid_n,
};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::{GifResult, GifSearch, GifSearchError};
use holm_ui::display_list::{BoxShadow, Brush, Color32, GradientStop, Rect, TextureFilter, TextureId};
use holm_ui::text::{TextAlign, TextStyle, TextTrimming};
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, GifPlayer, HubTheme, ImageNodeData, KeyCode, Look, NodeId,
    NodeKind, NodeTransform, PointerButton, Scene, ScrollData, TextInputState, TextNodeData,
    TextureStore,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;
use url::Url;

use crate::assets;
use crate::image_security::ImageSecurity;
use crate::social::SocialContext;
use crate::state::SocialCommand;
use crate::windows::notch::home::clear_children;
use crate::windows::settings::social_shell::initials_of;
use crate::windows::settings::start_page::{make_action_button, make_checkbox_row, set_button_enabled, set_checkbox_visual};

pub const GROUP_SECONDS: i64 = 180;
pub const TIME_GAP_SECONDS: i64 = 900;
pub const SHOWN_AT_FIRST: usize = 80;
pub const SHOW_MORE_STEP: usize = 160;
pub const MAX_RECENT_GIFS: usize = 24;
pub const DOUBLE_CLICK_MS: u64 = 450;
pub const GIPHY_DEBOUNCE_MS: u64 = 400;
pub const SEND_TIMEOUT_SECS: u64 = 30;
pub const REACTION_RETRY_DELAY_MS: u64 = 5_000;
pub const BUBBLE_MAX_WIDTH: f32 = 380.0;

pub const AVATAR_COLORS: [u32; 6] = [
    0xFFFF_7A59,
    0xFF34_C759,
    0xFF5E_5CE6,
    0xFFFF_2D55,
    0xFF32_ADE6,
    0xFFFF_9F0A,
];

static NEXT_AVATAR_TEXTURE_ID: AtomicU64 = AtomicU64::new(0x6000_0000_0000_0001);

pub type StreamRequestCallback = Arc<dyn Fn(&Friend) + Send + Sync>;

/// Outcome of waving at a friend from the chat header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveOutcome {
    Sent,
    CooldownSeconds(u64),
}

// ---------------------------------------------------------------------------
// Pure Helpers (Avatar, Timestamps, Big Emoji, Reactions, GIPHY)
// ---------------------------------------------------------------------------

/// Matches C# `NotchWindow.Beam.cs:490-495` (`FaceBrush` / `AvatarColor`).
pub fn avatar_color(name: &str, custom_color: Option<&str>) -> Color32 {
    if let Some(clean) = FriendProfile::clean_color(custom_color)
        && let Ok(rgb) = u32::from_str_radix(&clean[1..], 16)
    {
        return Color32(0xFF00_0000 | rgb);
    }
    let mut h: i32 = 0;
    for u in name.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(u));
    }
    Color32(AVATAR_COLORS[((h & 0x7FFF_FFFF) as usize) % AVATAR_COLORS.len()])
}

fn short_weekday(w: jiff::civil::Weekday) -> &'static str {
    match w {
        jiff::civil::Weekday::Monday => "Mon",
        jiff::civil::Weekday::Tuesday => "Tue",
        jiff::civil::Weekday::Wednesday => "Wed",
        jiff::civil::Weekday::Thursday => "Thu",
        jiff::civil::Weekday::Friday => "Fri",
        jiff::civil::Weekday::Saturday => "Sat",
        jiff::civil::Weekday::Sunday => "Sun",
    }
}

fn short_month(m: i8) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

fn zoned_local(unix_secs: i64, tz: &TimeZone) -> jiff::Zoned {
    Timestamp::from_second(unix_secs)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned(tz.clone())
}

/// Formats left-pane timestamp (`ChatPage.cs:405-408`):
/// today -> `HH:mm`, within last 7 days -> `ddd`, older -> `d MMM`.
pub fn format_list_time(sent: i64, now_ts: i64, tz: &TimeZone) -> String {
    let dt = zoned_local(sent, tz);
    let now = zoned_local(now_ts, tz);
    let d = dt.date();
    let today = now.date();
    if d == today {
        format!("{:02}:{:02}", dt.hour(), dt.minute())
    } else if let Ok(week_ago) = today.checked_sub(SignedDuration::from_hours(7 * 24))
        && d > week_ago
    {
        short_weekday(d.weekday()).to_string()
    } else {
        format!("{} {}", d.day(), short_month(d.month()))
    }
}

/// Formats conversation time-gap header (`ChatPage.cs:481-485`).
pub fn format_time_header(sent: i64, now_ts: i64, tz: &TimeZone) -> String {
    let dt = zoned_local(sent, tz);
    let now = zoned_local(now_ts, tz);
    let d = dt.date();
    let today = now.date();
    let time_part = format!("{:02}:{:02}", dt.hour(), dt.minute());
    if d == today {
        format!("Today {time_part}")
    } else if let Ok(yesterday) = today.checked_sub(SignedDuration::from_hours(24))
        && d == yesterday
    {
        format!("Yesterday {time_part}")
    } else {
        format!(
            "{} {} {} {time_part}",
            short_weekday(d.weekday()),
            d.day(),
            short_month(d.month())
        )
    }
}

/// Formats local date-time tooltip (`ChatPage.cs:622`).
pub fn format_full_tooltip(sent: i64, tz: &TimeZone) -> String {
    let dt = zoned_local(sent, tz);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    )
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_skin_tone(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

fn is_variation_selector(c: char) -> bool {
    c == '\u{FE0E}' || c == '\u{FE0F}'
}

fn is_tag_char(c: char) -> bool {
    ('\u{E0020}'..='\u{E007F}').contains(&c)
}

/// Zero-dependency emoji cluster splitter for `IsBigEmoji` (`ChatPage.cs:575-589`).
/// Handles whitespace separation, ZWJ (`U+200D`), variation selectors (`U+FE0E`/`U+FE0F`),
/// skin-tone modifiers (`U+1F3FB..=U+1F3FF`), keycap (`U+20E3`), tag sequences, and RI pairs.
fn split_non_ws_emoji_clusters(trimmed: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (start, first) = chars[i];
        if first.is_whitespace() {
            i += 1;
            continue;
        }
        i += 1;
        // Regional indicator pair (flags)
        if is_regional_indicator(first) && i < chars.len() && is_regional_indicator(chars[i].1) {
            i += 1;
        }
        loop {
            if i >= chars.len() {
                break;
            }
            let c = chars[i].1;
            if is_variation_selector(c) || is_skin_tone(c) || c == '\u{20E3}' || is_tag_char(c) {
                i += 1;
                continue;
            }
            if c == '\u{200D}' && i + 1 < chars.len() && !chars[i + 1].1.is_whitespace() {
                i += 2;
                continue;
            }
            break;
        }
        let end = if i < chars.len() {
            chars[i].0
        } else {
            trimmed.len()
        };
        out.push(&trimmed[start..end]);
    }
    out
}

/// Returns `true` for 1..=3 standalone emoji rendered at 40pt without a bubble (`ChatPage.cs:575-589`).
pub fn is_big_emoji(text: &str) -> bool {
    let trimmed = text.trim();
    let utf16 = trimmed.encode_utf16().count();
    if utf16 == 0 || utf16 > 40 {
        return false;
    }
    let parts = split_non_ws_emoji_clusters(trimmed);
    if parts.is_empty() || parts.len() > 3 {
        return false;
    }
    parts.iter().all(|p| {
        ChatReaction::clean(Some(p)).is_some()
            && p.chars().next().is_some_and(|ch| ch >= '\u{2190}')
    })
}

/// Distinct reaction emojis (`their_reaction` first, then `my_reaction` if distinct) + total count.
pub fn reaction_pill_emojis(
    my_reaction: Option<&str>,
    their_reaction: Option<&str>,
) -> (Vec<String>, usize) {
    let mut distinct = Vec::new();
    let mut total = 0usize;
    for item in [their_reaction, my_reaction].into_iter().flatten() {
        let t = item.trim();
        if t.is_empty() {
            continue;
        }
        total += 1;
        if !distinct.iter().any(|e| e == t) {
            distinct.push(t.to_string());
        }
    }
    (distinct, total)
}

/// Resolves effective GIPHY key: user `settings.gif_search_key`, else `GifSearch::built_in_key()`,
/// else `assets::builtin_giphy_key()`.
pub fn effective_giphy_key(settings: &AppSettings) -> Option<String> {
    if let Some(k) = GifSearch::key(settings) {
        return Some(k);
    }
    let builtin = assets::builtin_giphy_key();
    if builtin.is_empty() {
        None
    } else {
        Some(builtin.to_string())
    }
}

/// Clamps GIPHY tile height at `width = 117` to `60..=160` (`ChatExtras.cs:222`).
#[inline]
pub fn clamp_gif_tile_height(width: f64, height: f64) -> f32 {
    let w = if width.is_finite() && width > 0.0 {
        width
    } else {
        1.0
    };
    let h = if height.is_finite() && height > 0.0 {
        height
    } else {
        100.0
    };
    (117.0 * h / w).clamp(60.0, 160.0) as f32
}

/// Conversation pane backdrop (`ChatPage.cs:27` + light-design contrast guard).
pub fn conversation_back_color(theme: &HubTheme) -> Color32 {
    if theme.look.current.is_dark() {
        Color32::from_argb(0x40, 0, 0, 0)
    } else {
        theme.look.ink_a(0x06)
    }
}

/// Reaction pill grouping helper accounting for group reactions and sender keys (`ChatPage.cs`).
pub fn messages_group_together_with_meta(
    a: &FriendMessage,
    meta_a: Option<&ChatMessageMeta>,
    b: &FriendMessage,
    meta_b: Option<&ChatMessageMeta>,
) -> bool {
    let same_sender = match (meta_a.and_then(|m| m.sender_key.as_deref()), meta_b.and_then(|m| m.sender_key.as_deref())) {
        (Some(ka), Some(kb)) => ka == kb,
        (None, None) => true,
        _ => a.mine == b.mine,
    };
    let no_group_reactions = meta_a
        .and_then(|m| m.group_reactions.as_ref())
        .is_none_or(BTreeMap::is_empty);
    a.mine == b.mine
        && same_sender
        && b.sent.saturating_sub(a.sent) < GROUP_SECONDS
        && a.my_reaction.is_none()
        && a.their_reaction.is_none()
        && no_group_reactions
}

/// Distinct reaction emojis and total count from either group reactions map or 1:1 reaction fields.
pub fn reaction_pill_from_meta(
    msg: &FriendMessage,
    meta: Option<&ChatMessageMeta>,
) -> (Vec<String>, usize) {
    if let Some(gr) = meta.and_then(|m| m.group_reactions.as_ref())
        && !gr.is_empty()
    {
        let mut distinct = Vec::new();
        for emoji in gr.values() {
            let t = emoji.trim();
            if !t.is_empty() && !distinct.iter().any(|e| e == t) {
                distinct.push(t.to_string());
            }
        }
        return (distinct, gr.len());
    }
    reaction_pill_emojis(msg.my_reaction.as_deref(), msg.their_reaction.as_deref())
}

pub fn rank_brush_color(theme: &HubTheme, rank: DevRank) -> Color32 {
    match rank {
        DevRank::Admin => theme.gold,
        DevRank::Dev | DevRank::None => theme.accent,
    }
}

pub fn rank_border_style(theme: &HubTheme, rank: DevRank, size: f32) -> Option<BorderStyle> {
    if rank == DevRank::None {
        return None;
    }
    Some(BorderStyle {
        brush: Brush::Solid(rank_brush_color(theme, rank)),
        width: (size / 20.0).max(2.0),
    })
}

pub fn add_rank_badge(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    rank: DevRank,
) -> Option<NodeId> {
    if rank == DevRank::None {
        return None;
    }
    let fill = rank_brush_color(theme, rank);
    let label = match rank {
        DevRank::Admin => "Admin",
        DevRank::Dev => "Dev",
        DevRank::None => return None,
    };
    let corner = theme.look.pick(2.0, theme.round(8.0) as f32);
    let badge = scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(6.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            padding: taffy::Rect {
                left: length(6.0),
                top: length(1.0),
                right: length(6.0),
                bottom: length(1.0),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(fill)),
            border: None,
            radii: [corner; 4],
            shadow: None,
        },
    );
    let txt = scene.add_node(
        badge,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label,
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 10.0,
                weight: 700,
                color: Look::ink_on_color(fill),
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(txt) {
        n.handlers.transparent_to_hit = true;
    }
    Some(badge)
}

/// Bubble grouping rule (`ChatPage.cs:518-522`).
pub fn messages_group_together(a: &FriendMessage, b: &FriendMessage) -> bool {
    a.mine == b.mine
        && b.sent.saturating_sub(a.sent) < GROUP_SECONDS
        && a.my_reaction.is_none()
        && a.their_reaction.is_none()
}

/// Computes `[tl, tr, br, bl]` bubble corner radii (`ChatPage.cs:602-607`).
pub fn bubble_corner_radii(mine: bool, joins_prev: bool, joins_next: bool) -> [f32; 4] {
    let round = 18.0_f32;
    let joined = 5.0_f32;
    if mine {
        [
            round,
            if joins_prev { joined } else { round },
            if joins_next { joined } else { round },
            round,
        ]
    } else {
        [
            if joins_prev { joined } else { round },
            round,
            round,
            if joins_next { joined } else { round },
        ]
    }
}

/// Sorts friends for the left list: `chats.last(key).sent` desc, then `name` asc (`ChatPage.cs:325`).
pub fn sort_friends_for_list(friends: &mut [Friend], chats: &ChatStore) {
    friends.sort_by(|a, b| {
        let ta = chats.last(&a.key).map_or(0, |m| m.sent);
        let tb = chats.last(&b.key).map_or(0, |m| m.sent);
        tb.cmp(&ta)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.key.cmp(&b.key))
    });
}

/// Picks initial friend when none is selected: `unread` desc, then `last.sent` desc (`ChatPage.cs:223`).
pub fn pick_initial_friend(friends: &[Friend], chats: &ChatStore) -> Option<Friend> {
    friends
        .iter()
        .max_by(|a, b| {
            let ua = chats.unread(&a.key);
            let ub = chats.unread(&b.key);
            let ta = chats.last(&a.key).map_or(0, |m| m.sent);
            let tb = chats.last(&b.key).map_or(0, |m| m.sent);
            ua.cmp(&ub)
                .then_with(|| ta.cmp(&tb))
                .then_with(|| b.name.to_lowercase().cmp(&a.name.to_lowercase()))
        })
        .cloned()
}

/// Remembers a GIF URL in `settings.recent_gifs` (deduped case-insensitively, front-inserted, 24 cap).
pub fn remember_gif_in_settings(settings: &mut AppSettings, clean_url: &str) -> bool {
    let Some(clean) = clean_gif_url(Some(clean_url)) else {
        return false;
    };
    settings
        .recent_gifs
        .retain(|u| !u.eq_ignore_ascii_case(&clean));
    settings.recent_gifs.insert(0, clean);
    if settings.recent_gifs.len() > MAX_RECENT_GIFS {
        settings.recent_gifs.truncate(MAX_RECENT_GIFS);
    }
    true
}


// ---------------------------------------------------------------------------
// Internal Events & Overlays
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum ChatUiEvent {
    SearchChanged(String),
    AddFriend,
    OpenCreateGroup,
    CreateGroupNameChanged(String),
    ToggleCreateGroupMember(String),
    SubmitCreateGroup,
    SelectFriend(String),
    SelectGroup(String),
    SelectFriendKeyExternal(Option<String>),
    SelectGroupIdExternal(Option<String>),
    FriendRightClick {
        friend_key: String,
        x: f32,
        y: f32,
    },
    GroupRightClick {
        group_id: String,
        x: f32,
        y: f32,
    },
    Wave,
    VideoCall,
    Stream,
    ShowSafetyDialog,
    OpenGroupMembers,
    AddGroupMember(String),
    OpenLeaveGroupConfirm(String),
    ConfirmLeaveGroup(String),
    BeginEdit(String),
    CancelEdit,
    ShowEarlier,
    SayHi,
    AttachFiles,
    ComposerChanged(String),
    SubmitComposer,
    OpenGifPicker,
    BubbleLeftClick(String),
    BubbleRightClick {
        msg_id: String,
        x: f32,
        y: f32,
    },
    HoverReactClick {
        msg_id: String,
        x: f32,
        y: f32,
    },
    ReactionPillClick(String),
    RetryMessage(String),
    OpenReactionBarFromMenu(String, f32, f32),
    CopyText(String),
    OpenRemoveConfirm(String),
    ConfirmRemoveFriend(String),
    OpenBlockConfirm(String),
    ConfirmBlockFriend(String),
    MarkSafetyVerified(String),
    RemoveFriendFinished {
        name: String,
        notified: bool,
    },
    DismissOverlay,
    PickQuickOrPickerEmoji {
        msg_id: String,
        emoji: String,
    },
    OpenEmojiPicker {
        msg_id: String,
        x: f32,
        y: f32,
    },
    ToggleEmojiCustomize,
    SelectCustomizeSlot(usize),
    ResetQuickReactions,
    GifSearchChanged(String),
    GifApiKeyDraftChanged(String),
    SaveGifApiKey,
    PickGifResult(String),
    GifSearchFinished {
        request_id: u64,
        result: Result<Vec<GifResult>, GifSearchErrorKind>,
    },
    GifLoaded(NodeId, bool),
    DeliveryUpdated,
    RefreshExternal,
    SetNodeBg {
        node: NodeId,
        bg: Option<Brush>,
    },
    SetNodeTransform {
        node: NodeId,
        transform: NodeTransform,
    },
}

#[derive(Debug, Clone)]
enum GifSearchErrorKind {
    InvalidKey,
    Other(String),
}

#[derive(Debug, Clone)]
enum ChatOverlay {
    None,
    FriendMenu {
        friend: Friend,
        x: f32,
        y: f32,
    },
    GroupMenu {
        group: ChatGroup,
        x: f32,
        y: f32,
    },
    BubbleMenu {
        msg: FriendMessage,
        x: f32,
        y: f32,
    },
    RemoveConfirm {
        friend: Friend,
    },
    BlockConfirm {
        friend: Friend,
    },
    LeaveGroupConfirm {
        group: ChatGroup,
    },
    RemoveFailedInfo {
        friend_name: String,
    },
    SafetyDialog {
        title: String,
        body: String,
        copy_text: Option<String>,
        /// The friend whose safety number can still be marked as verified.
        verify_key: Option<String>,
    },
    CreateGroup {
        name_draft: String,
        selected_keys: HashSet<String>,
    },
    GroupMembers {
        group_id: String,
    },
    ReactionBar {
        msg: FriendMessage,
        x: f32,
        y: f32,
    },
    EmojiPicker {
        msg: FriendMessage,
        customizing: bool,
        slot: Option<usize>,
        x: f32,
        y: f32,
    },
    GifPicker {
        query: String,
        results: Vec<GifResult>,
        error_note: Option<String>,
        ask_key: bool,
        loading: bool,
        debounce_deadline_ms: Option<u64>,
        api_key_draft: String,
        request_id: u64,
        x: f32,
        y: f32,
    },
}

struct RegisteredPlayer {
    player: GifPlayer,
    node_id: NodeId,
    fit_height: bool,
    section: PlayerSection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerSection {
    List,
    Messages,
    Picker,
}

struct PendingAvatarUpload {
    face_node: NodeId,
    initials_node: NodeId,
    image_node: NodeId,
    cache_key: String,
    width: u32,
    height: u32,
    rgba_premul: Vec<u8>,
}

// ---------------------------------------------------------------------------
// ChatUiState (Preserves M5b-1 SocialContext contract + adds M5b-5 hooks)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct GifPickerNodes {
    search_input: NodeId,
    error_label: NodeId,
    ask_key_box: NodeId,
    results_body: NodeId,
}

#[derive(Default)]
pub struct ChatUiState {
    players: Vec<GifPlayer>,
    retired_players: Vec<GifPlayer>,
    controller: Option<ChatPageController>,
    hub_active: bool,
    last_now_ms: u64,
    selected_friend_key: Option<String>,
    selected_group_id: Option<String>,
    pending_file_friend: Option<Friend>,
    retired_textures: Vec<TextureId>,
}

impl ChatUiState {
    /// M5b-1 contract: returns all tracked `GifPlayer` handles (`WindowRegistry` timer gating & release).
    pub fn active_gif_players(&self) -> Vec<GifPlayer> {
        let mut out = self.players.clone();
        out.extend(self.retired_players.iter().cloned());
        if let Some(ref ctrl) = self.controller {
            out.extend(ctrl.active_gif_players());
        }
        out
    }

    /// M5b-1 contract: advances all GIF players and uploads freshly decoded frame 0s.
    pub fn tick_gifs(&mut self, now_ms: u64, textures: &mut TextureStore) -> bool {
        self.last_now_ms = now_ms;
        let mut changed = false;
        for tid in self.retired_textures.drain(..) {
            textures.remove(tid);
            changed = true;
        }
        for p in self.retired_players.drain(..) {
            p.release_textures(textures);
            changed = true;
        }
        for player in &self.players {
            if player.uploaded_frame_count() == 0 && player.upload_current_frame(textures).is_some()
            {
                changed = true;
            }
            if player.tick(now_ms, textures) {
                changed = true;
            }
        }
        if let Some(ref mut ctrl) = self.controller
            && ctrl.tick_gifs(now_ms, textures)
        {
            changed = true;
        }
        changed
    }

    /// M5b-1 contract: propagates Hub focus state to all GIF players and marks visible chat as read.
    pub fn set_hub_active(&mut self, active: bool, now_ms: u64) {
        self.hub_active = active;
        self.last_now_ms = now_ms;
        for player in &self.players {
            player.set_window_active(active, now_ms);
        }
        if let Some(ref mut ctrl) = self.controller {
            ctrl.set_hub_active(active, now_ms);
        }
    }

    /// M5b-1 contract: drops tracked players when Hub closes (`GifPlayer::release_decoded` already called by caller).
    pub fn on_hub_closed(&mut self) {
        self.hub_active = false;
        self.players.clear();
        self.retired_players.clear();
        self.pending_file_friend = None;
        if let Some(mut ctrl) = self.controller.take() {
            ctrl.on_hub_closed();
            self.retired_textures.extend(ctrl.take_retired_textures());
        }
    }

    /// M5b-1 contract: registers a standalone `GifPlayer`.
    pub fn register_player(&mut self, player: GifPlayer) {
        self.players.push(player);
    }

    /// Builds `ChatPage` inside `parent` backed by `SocialContext` (M5b-5 wiring).
    pub fn build_with_social(
        &mut self,
        social: Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        on_stream: Option<StreamRequestCallback>,
    ) {
        let initial_group = self
            .selected_group_id
            .as_deref()
            .and_then(|id| social.groups().into_iter().find(|g| g.id == id));
        let initial_friend = if initial_group.is_some() {
            None
        } else {
            self.selected_friend_key
                .as_deref()
                .and_then(|k| social.friends.find(k))
        };
        if let Some(mut old_ctrl) = self.controller.take() {
            for reg in old_ctrl.players.drain(..) {
                reg.player.set_attached(false, self.last_now_ms);
                self.retired_players.push(reg.player);
            }
            self.retired_players.append(&mut old_ctrl.retired_players);
            old_ctrl.on_hub_closed();
            self.retired_textures.extend(old_ctrl.take_retired_textures());
        }
        let mut ctrl = ChatPageController::build_with_group(
            social,
            scene,
            parent,
            theme,
            initial_friend,
            initial_group,
            on_stream,
        );
        ctrl.set_hub_active(self.hub_active, self.last_now_ms);
        self.selected_friend_key = ctrl.selected_friend().map(|f| f.key.clone());
        self.selected_group_id = ctrl.selected_group_id();
        self.controller = Some(ctrl);
    }

    pub fn build_with_social_and_friend(
        &mut self,
        social: Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        friend: Option<Friend>,
        on_stream: Option<StreamRequestCallback>,
    ) {
        self.selected_group_id = None;
        if let Some(ref f) = friend {
            self.selected_friend_key = Some(f.key.clone());
        }
        if let Some(mut old_ctrl) = self.controller.take() {
            for reg in old_ctrl.players.drain(..) {
                reg.player.set_attached(false, self.last_now_ms);
                self.retired_players.push(reg.player);
            }
            self.retired_players.append(&mut old_ctrl.retired_players);
            old_ctrl.on_hub_closed();
            self.retired_textures.extend(old_ctrl.take_retired_textures());
        }
        let mut ctrl = ChatPageController::build(social, scene, parent, theme, friend, on_stream);
        ctrl.set_hub_active(self.hub_active, self.last_now_ms);
        self.selected_friend_key = ctrl.selected_friend().map(|f| f.key.clone());
        self.selected_group_id = ctrl.selected_group_id();
        self.controller = Some(ctrl);
    }

    /// Steps scene events, async callbacks, GIF debounces, scroll restoration, and avatar uploads.
    pub fn sync_scene(
        &mut self,
        scene: &mut Scene,
        mut textures: Option<&mut TextureStore>,
        now_ms: u64,
    ) -> bool {
        self.last_now_ms = now_ms;
        let mut dirty = false;
        if let Some(tex) = textures.as_deref_mut() {
            for tid in self.retired_textures.drain(..) {
                tex.remove(tid);
                dirty = true;
            }
            for p in self.retired_players.drain(..) {
                p.release_textures(tex);
                dirty = true;
            }
        }
        let Some(ref mut ctrl) = self.controller else {
            return dirty;
        };
        if ctrl.sync_scene(scene, textures, now_ms) {
            dirty = true;
        }
        self.selected_friend_key = ctrl.selected_friend().map(|f| f.key.clone());
        self.selected_group_id = ctrl.selected_group_id();
        dirty
    }

    pub fn on_tick(&mut self, now_ms: u64) {
        self.last_now_ms = now_ms;
        if let Some(ref mut ctrl) = self.controller {
            ctrl.on_tick(now_ms);
        }
    }

    /// The GIF search waits for its typing pause.
    pub fn needs_tick(&self) -> bool {
        self.controller.as_ref().is_some_and(ChatPageController::needs_tick)
    }

    pub fn on_hub_page_shown(&mut self, key: &str) {
        if key == "chat"
            && let Some(ref mut ctrl) = self.controller
        {
            ctrl.seen();
        }
    }

    pub fn open_chat(&mut self, friend_key: Option<&str>) {
        if let Some(k) = friend_key {
            self.selected_friend_key = Some(k.to_string());
            self.selected_group_id = None;
        }
        if let Some(ref mut ctrl) = self.controller {
            ctrl.queue_select_friend_key(friend_key.map(str::to_string));
        }
    }

    pub fn open_group(&mut self, group_id: &str) {
        self.selected_group_id = Some(group_id.to_string());
        self.selected_friend_key = None;
        if let Some(ref mut ctrl) = self.controller {
            ctrl.queue_select_group_id(Some(group_id.to_string()));
        }
    }

    pub fn set_pending_file_friend(&mut self, friend: Option<Friend>) {
        self.pending_file_friend = friend;
    }

    pub fn on_files_picked(&mut self, tag: &str, paths: Vec<PathBuf>) {
        if !tag.starts_with("chat:") || paths.is_empty() {
            return;
        }
        let key = &tag["chat:".len()..];
        if let Some(ref mut ctrl) = self.controller {
            let friend = ctrl
                .effective_friends()
                .find(key)
                .or_else(|| self.pending_file_friend.clone());
            if let Some(f) = friend {
                ctrl.send_files(&f, &paths);
            }
        }
    }

    pub fn seen(&mut self) {
        if let Some(ref mut ctrl) = self.controller {
            ctrl.seen();
        }
    }

    pub fn refresh_from_social(&mut self) {
        if let Some(ref ctrl) = self.controller {
            ctrl.queue_refresh();
        }
    }

    pub fn controller(&self) -> Option<&ChatPageController> {
        self.controller.as_ref()
    }

    pub fn controller_mut(&mut self) -> Option<&mut ChatPageController> {
        self.controller.as_mut()
    }
}

// ---------------------------------------------------------------------------
// ChatPageController
// ---------------------------------------------------------------------------

pub struct ChatPageController {
    pub root: NodeId,
    pub empty_view: NodeId,
    pub split_view: NodeId,
    pub search_input: NodeId,
    pub new_group_btn: NodeId,
    pub add_friend_btn: NodeId,
    pub list_scroll: NodeId,
    pub list_container: NodeId,
    pub header_node: NodeId,
    pub header_avatar: NodeId,
    pub header_name_row: NodeId,
    pub header_name: NodeId,
    pub header_rank_host: NodeId,
    pub header_status: NodeId,
    pub lock_btn: NodeId,
    pub wave_btn: NodeId,
    pub call_btn: NodeId,
    pub stream_btn: NodeId,
    pub members_btn: NodeId,
    pub messages_scroll: NodeId,
    pub messages_container: NodeId,
    pub edit_bar: NodeId,
    pub edit_preview_label: NodeId,
    pub cancel_edit_btn: NodeId,
    pub composer_box: NodeId,
    pub attach_btn: NodeId,
    pub composer_input: NodeId,
    pub counter_label: NodeId,
    pub gif_btn: NodeId,
    pub send_btn: NodeId,
    pub overlay_layer: NodeId,
    pub overlay_scrim: NodeId,
    pub overlay_host: NodeId,

    social: Arc<SocialContext>,
    theme: HubTheme,
    events: Arc<Mutex<VecDeque<ChatUiEvent>>>,
    players: Vec<RegisteredPlayer>,
    retired_players: Vec<GifPlayer>,
    needs_layout_nodes: Vec<NodeId>,
    avatar_textures: HashMap<String, TextureId>,
    /// Pictures that failed the safe decode, so a list rebuild doesn't decode them again.
    bad_avatars: HashSet<String>,
    pending_avatars: Vec<PendingAvatarUpload>,
    retired_textures: Vec<TextureId>,

    selected_friend: Option<Friend>,
    selected_group: Option<ChatGroup>,
    editing_msg_id: Option<String>,
    editing_active: Arc<AtomicBool>,
    search_filter: String,
    shown_count: usize,
    composer_text: String,
    overlay: ChatOverlay,
    overlay_active: Arc<AtomicBool>,
    gif_picker_nodes: Option<GifPickerNodes>,
    last_click: Option<(String, u64)>,
    pending_scroll_to_end: bool,
    pending_keep_from_end: Option<f32>,
    hub_active: bool,
    last_now_ms: u64,
    now_ms_shared: Arc<AtomicU64>,
    next_gif_req_id: u64,
    stream_enabled: bool,
    on_stream: Option<StreamRequestCallback>,

    // Optional test overrides (production defaults are None / 5_000 / 30_000)
    friends_override: Option<FriendsService>,
    gif_search_base_url: Option<String>,
    reaction_retry_delay_ms: u64,
    send_timeout_ms: u64,
    now_ts_override: Option<i64>,
    sent_files_log: Vec<(String, Vec<PathBuf>)>,
}

impl ChatPageController {
    pub fn build(
        social: Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        initial_friend: Option<Friend>,
        on_stream: Option<StreamRequestCallback>,
    ) -> Self {
        Self::build_with_group(social, scene, parent, theme, initial_friend, None, on_stream)
    }

    pub fn build_with_group(
        social: Arc<SocialContext>,
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        initial_friend: Option<Friend>,
        initial_group: Option<ChatGroup>,
        on_stream: Option<StreamRequestCallback>,
    ) -> Self {
        // Override `social_shell.rs` host container `height: auto()` -> `percent(1.0), flex_grow: 1.0`
        // when nested inside `page_host` (`ScrollView`) so left & right chat panes scroll independently.
        let nested_in_scroll = scene
            .nodes
            .get(parent)
            .and_then(|p| p.parent)
            .and_then(|gp| scene.nodes.get(gp))
            .is_some_and(|gp| matches!(gp.kind, NodeKind::ScrollView(_)));
        if nested_in_scroll && let Some(pnode) = scene.nodes.get(parent) {
            let mut st = pnode.style.clone();
            if st.size.height == auto() {
                st.size.height = percent(1.0);
                st.flex_grow = 1.0;
                scene.set_style(parent, st);
            }
        }

        let events = Arc::new(Mutex::new(VecDeque::new()));
        let overlay_active = Arc::new(AtomicBool::new(false));
        let editing_active = Arc::new(AtomicBool::new(false));
        let now_ms_shared = Arc::new(AtomicU64::new(0));
        let look = &theme.look;
        let list_back = look.ink_a(0x0E);
        let conv_back = conversation_back_color(theme);

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                flex_grow: 1.0,
                position: Position::Relative,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(root) {
            let ev_esc = Arc::clone(&events);
            let ov_esc = Arc::clone(&overlay_active);
            n.handlers.on_key_down = Some(Arc::new(move |_, ev| {
                if ev.key == KeyCode::Escape && ov_esc.load(Ordering::Relaxed) {
                    ev.handled = true;
                    ev_esc
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::DismissOverlay);
                }
            }));
        }

        // Empty friends view (`EmptyWithAdd`: U+E8BD, "No friends yet", "Add a friend")
        let empty_view = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                flex_grow: 1.0,
                padding: taffy::Rect {
                    left: length(24.0),
                    top: length(24.0),
                    right: length(24.0),
                    bottom: length(24.0),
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
        let empty_inner = scene.add_node(
            empty_view,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                max_size: Size {
                    width: length(380.0),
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
        let empty_circle = scene.add_node(
            empty_inner,
            Style {
                size: Size {
                    width: length(64.0),
                    height: length(64.0),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(16.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [32.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            empty_circle,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E8BD}',
                size: 26.0,
                color: theme.dim,
            },
        );
        scene.add_node(
            empty_inner,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "No friends yet",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 17.0,
                    weight: 600,
                    color: look.ink,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            empty_inner,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Send a friend your invite code, or type in theirs. Then chat here.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
        let ev_empty_add = Arc::clone(&events);
        make_action_button(
            scene,
            empty_inner,
            theme,
            "Add a friend",
            true,
            taffy::Rect {
                left: length(0.0),
                top: length(16.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_empty_add
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::AddFriend);
            }),
        );

        // Main "272, 1, *" split container (`CornerRadius(14)`, `HubTheme.Line` border)
        let split_view = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                flex_grow: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.line),
                    width: 1.0,
                }),
                radii: [14.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(split_view) {
            n.clip_to_bounds = true;
        }

        // Left pane (`272px`)
        let left_pane = scene.add_node(
            split_view,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(272.0),
                    height: percent(1.0),
                },
                flex_shrink: 0.0,
                min_size: Size {
                    width: length(272.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(list_back)),
                border: None,
                radii: [14.0, 0.0, 0.0, 14.0],
                shadow: None,
            },
        );

        let search_row = scene.add_node(
            left_pane,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(12.0),
                    top: length(12.0),
                    right: length(12.0),
                    bottom: length(8.0),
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

        let search_host = scene.add_node(
            search_row,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: length(32.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(0.0),
                    right: length(8.0),
                    bottom: length(0.0),
                },
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.ink_a(0x14))),
                border: None,
                radii: [theme.round(8.0) as f32; 4],
                shadow: None,
            },
        );
        let mag_icon = scene.add_node(
            search_host,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E721}',
                size: 12.0,
                color: theme.faint,
            },
        );
        if let Some(n) = scene.nodes.get_mut(mag_icon) {
            n.handlers.transparent_to_hit = true;
        }
        let search_input = scene.add_node(
            search_host,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: String::new(),
                placeholder: "Search".to_string(),
                multiline: false,
                submit_on_enter: false,
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(theme.accent),
                selection_color: Some(theme.field_tokens().selection),
                ..Default::default()
            }),
        );
        if let Some(n) = scene.nodes.get_mut(search_input) {
            let ev_sc = Arc::clone(&events);
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_sc
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SearchChanged(txt.to_string()));
            }));
        }

        let new_group_btn = make_round_icon_button(
            scene,
            search_row,
            theme,
            34.0,
            '\u{E716}',
            14.0,
            look.ink,
            theme.card.clone(),
            theme.selected.clone(),
            taffy::Rect {
                left: length(6.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::OpenCreateGroup);
                }
            }),
        );
        scene.set_tooltip(new_group_btn, Some("New group chat"));

        let add_friend_btn = make_round_icon_button(
            scene,
            search_row,
            theme,
            34.0,
            '\u{E710}',
            14.0,
            look.ink,
            theme.card.clone(),
            theme.selected.clone(),
            taffy::Rect {
                left: length(6.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::AddFriend);
                }
            }),
        );
        scene.set_tooltip(add_friend_btn, Some("Add a friend"));

        let list_scroll = scene.add_node(
            left_pane,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: auto(),
                    height: auto(),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(8.0),
                    top: length(0.0),
                    right: length(2.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let list_container = scene.add_node(
            list_scroll,
            Style {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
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

        // 1px Divider
        scene.add_node(
            split_view,
            Style {
                size: Size {
                    width: length(1.0),
                    height: percent(1.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.line)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        // Right pane (`*`)
        let right_pane = scene.add_node(
            split_view,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(conv_back)),
                border: None,
                radii: [0.0, 14.0, 14.0, 0.0],
                shadow: None,
            },
        );

        // Conversation header
        let header_node = scene.add_node(
            right_pane,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(10.0),
                    right: length(12.0),
                    bottom: length(10.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(list_back)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let header_avatar = scene.add_node(
            header_node,
            Style {
                size: Size {
                    width: length(38.0),
                    height: length(38.0),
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
        let header_mid = scene.add_node(
            header_node,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(11.0),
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
        let header_name_row = scene.add_node(
            header_mid,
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
        let header_name = scene.add_node(
            header_name_row,
            Style {
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 15.0,
                    weight: 600,
                    color: look.ink,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let header_rank_host = scene.add_node(
            header_name_row,
            Style {
                flex_direction: FlexDirection::Row,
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
        let header_status = scene.add_node(
            header_mid,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(1.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.5,
                    color: theme.dim,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );

        let header_actions = scene.add_node(
            header_node,
            Style {
                flex_direction: FlexDirection::Row,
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
        let lock_btn = make_round_icon_button(
            scene,
            header_actions,
            theme,
            34.0,
            '\u{E72E}',
            13.0,
            theme.green,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.card_strong),
            taffy::Rect::zero(),
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::ShowSafetyDialog);
                }
            }),
        );
        let wave_btn = make_round_text_button(
            scene,
            header_actions,
            theme,
            34.0,
            "\u{1F44B}",
            15.0,
            look.ink,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.card_strong),
            taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::Wave);
                }
            }),
        );
        let call_btn = make_round_icon_button(
            scene,
            header_actions,
            theme,
            34.0,
            '\u{E714}',
            15.0,
            look.ink,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.card_strong),
            taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::VideoCall);
                }
            }),
        );
        if !social.is_call_supported() {
            scene.set_visible(call_btn, false);
        }
        let stream_btn = make_round_icon_button(
            scene,
            header_actions,
            theme,
            34.0,
            '\u{E7F4}',
            14.0,
            look.ink,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.card_strong),
            taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::Stream);
                }
            }),
        );
        let members_btn = make_round_icon_button(
            scene,
            header_actions,
            theme,
            34.0,
            '\u{E716}',
            14.0,
            look.ink,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.card_strong),
            taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::OpenGroupMembers);
                }
            }),
        );
        scene.set_tooltip(members_btn, Some("Group members"));
        scene.set_visible(members_btn, false);

        // Header bottom 1px line
        scene.add_node(
            right_pane,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(1.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.line)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );

        // Messages ScrollView
        let messages_scroll = scene.add_node(
            right_pane,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: auto(),
                    height: auto(),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(14.0),
                    top: length(6.0),
                    right: length(12.0),
                    bottom: length(10.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let messages_container = scene.add_node(
            messages_scroll,
            Style {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(8.0),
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

        // Edit preview bar (visible above composer only when editing an own sent text message)
        let edit_bar = scene.add_node(
            right_pane,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(12.0),
                    top: length(6.0),
                    right: length(12.0),
                    bottom: length(6.0),
                },
                margin: taffy::Rect {
                    left: length(14.0),
                    top: length(4.0),
                    right: length(14.0),
                    bottom: length(0.0),
                },
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: Some(BorderStyle {
                    brush: Brush::Solid(theme.line),
                    width: 1.0,
                }),
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );
        scene.add_node(
            edit_bar,
            Style {
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Icon {
                codepoint: '\u{EDC6}',
                size: 12.0,
                color: theme.accent,
            },
        );
        let edit_col = scene.add_node(
            edit_bar,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(8.0),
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
            edit_col,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "Editing message",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.5,
                    weight: 600,
                    color: theme.accent,
                    ..TextStyle::default()
                },
            ))),
        );
        let edit_preview_label = scene.add_node(
            edit_col,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 11.5,
                    color: theme.dim,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let cancel_edit_btn = make_round_icon_button(
            scene,
            edit_bar,
            theme,
            24.0,
            '\u{E711}',
            10.0,
            theme.dim,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.hover),
            taffy::Rect::zero(),
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::CancelEdit);
                }
            }),
        );
        scene.set_tooltip(cancel_edit_btn, Some("Cancel edit (Esc)"));

        // Composer pill (`CornerRadius 21`, `MinHeight 42`, `CardStrong`, `InkA(0x1C)`)
        let composer_box = scene.add_node(
            right_pane,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                min_size: Size {
                    width: length(0.0),
                    height: length(42.0),
                },
                margin: taffy::Rect {
                    left: length(14.0),
                    top: length(6.0),
                    right: length(14.0),
                    bottom: length(14.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(theme.card_strong)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(look.ink_a(0x1C)),
                    width: 1.0,
                }),
                radii: [21.0; 4],
                shadow: None,
            },
        );
        let attach_btn = make_round_icon_button(
            scene,
            composer_box,
            theme,
            30.0,
            '\u{E710}',
            14.0,
            theme.dim,
            Brush::Solid(Color32::TRANSPARENT),
            Brush::Solid(theme.hover),
            taffy::Rect {
                left: length(5.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::AttachFiles);
                }
            }),
        );
        scene.set_tooltip(attach_btn, Some("Send files"));

        let input_host = scene.add_node(
            composer_box,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                position: Position::Relative,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let counter_label = scene.add_node(
            input_host,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: auto(),
                    top: length(-16.0),
                    right: length(6.0),
                    bottom: auto(),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 10.5,
                    color: theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(counter_label) {
            n.handlers.transparent_to_hit = true;
        }
        let composer_input = scene.add_node(
            input_host,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(120.0),
                },
                padding: taffy::Rect {
                    left: length(6.0),
                    top: length(9.0),
                    right: length(6.0),
                    bottom: length(9.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: String::new(),
                placeholder: "Message…".to_string(),
                multiline: true,
                submit_on_enter: true,
                style: TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.5,
                    color: look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(theme.accent),
                selection_color: Some(theme.field_tokens().selection),
                ..Default::default()
            }),
        );
        if let Some(n) = scene.nodes.get_mut(composer_input) {
            n.clip_to_bounds = true;
            let ev_ch = Arc::clone(&events);
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_ch
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::ComposerChanged(txt.to_string()));
            }));
            let ev_sub = Arc::clone(&events);
            n.handlers.on_submit = Some(Arc::new(move |_, _| {
                ev_sub
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SubmitComposer);
            }));
            let ev_esc_edit = Arc::clone(&events);
            let edit_flag = Arc::clone(&editing_active);
            let ov_flag = Arc::clone(&overlay_active);
            n.handlers.on_key_down = Some(Arc::new(move |_, ev| {
                if ev.key == KeyCode::Escape
                    && !ov_flag.load(Ordering::Relaxed)
                    && edit_flag.load(Ordering::Relaxed)
                {
                    ev.handled = true;
                    ev_esc_edit
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::CancelEdit);
                }
            }));
        }

        let gif_btn = make_chip(
            scene,
            composer_box,
            theme,
            "GIF",
            taffy::Rect {
                left: length(2.0),
                top: length(0.0),
                right: length(2.0),
                bottom: length(0.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::OpenGifPicker);
                }
            }),
        );

        let send_btn = make_round_icon_button(
            scene,
            composer_box,
            theme,
            32.0,
            '\u{E724}',
            13.0,
            theme.on_accent,
            Brush::Solid(theme.accent),
            Brush::Solid(theme.accent),
            taffy::Rect {
                left: length(4.0),
                top: length(4.0),
                right: length(5.0),
                bottom: length(4.0),
            },
            &events,
            Arc::new({
                let ev = Arc::clone(&events);
                move || {
                    ev.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SubmitComposer);
                }
            }),
        );
        scene.set_tooltip(send_btn, Some("Send (Enter)"));
        scene.set_transform(
            send_btn,
            NodeTransform {
                opacity: 0.35,
                ..Default::default()
            },
        );

        // Overlay layer (always Display::Flex so taffy prunes hoisted_children cleanly after clear_children;
        // click-through via transparent_to_hit while overlay_scrim is hidden; focusable for Esc dismissal).
        let overlay_layer = scene.add_node(
            root,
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
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(overlay_layer) {
            n.focusable = true;
            n.handlers.transparent_to_hit = true;
            let ev_esc = Arc::clone(&events);
            let ov_esc = Arc::clone(&overlay_active);
            n.handlers.on_key_down = Some(Arc::new(move |_, ev| {
                if ev.key == KeyCode::Escape && ov_esc.load(Ordering::Relaxed) {
                    ev.handled = true;
                    ev_esc
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::DismissOverlay);
                }
            }));
        }
        let overlay_scrim = scene.add_node(
            overlay_layer,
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
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        scene.set_visible(overlay_scrim, false);
        if let Some(n) = scene.nodes.get_mut(overlay_scrim) {
            let ev_bg = Arc::clone(&events);
            n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_bg
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::DismissOverlay);
            }));
        }
        let overlay_host = scene.add_node(
            overlay_layer,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FLEX_START,
                justify_content: JustifyContent::FLEX_START,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(overlay_host) {
            n.handlers.transparent_to_hit = true;
        }

        let mut ctrl = Self {
            root,
            empty_view,
            split_view,
            search_input,
            new_group_btn,
            add_friend_btn,
            list_scroll,
            list_container,
            header_node,
            header_avatar,
            header_name_row,
            header_name,
            header_rank_host,
            header_status,
            lock_btn,
            wave_btn,
            call_btn,
            stream_btn,
            members_btn,
            messages_scroll,
            messages_container,
            edit_bar,
            edit_preview_label,
            cancel_edit_btn,
            composer_box,
            attach_btn,
            composer_input,
            counter_label,
            gif_btn,
            send_btn,
            overlay_layer,
            overlay_scrim,
            overlay_host,
            social,
            theme: theme.clone(),
            events,
            players: Vec::new(),
            retired_players: Vec::new(),
            needs_layout_nodes: Vec::new(),
            avatar_textures: HashMap::new(),
            bad_avatars: HashSet::new(),
            pending_avatars: Vec::new(),
            retired_textures: Vec::new(),
            selected_friend: None,
            selected_group: initial_group.clone(),
            editing_msg_id: None,
            editing_active,
            search_filter: String::new(),
            shown_count: SHOWN_AT_FIRST,
            composer_text: String::new(),
            overlay: ChatOverlay::None,
            overlay_active,
            gif_picker_nodes: None,
            last_click: None,
            pending_scroll_to_end: false,
            pending_keep_from_end: None,
            hub_active: false,
            last_now_ms: 0,
            now_ms_shared,
            next_gif_req_id: 1,
            stream_enabled: true,
            on_stream,
            friends_override: None,
            gif_search_base_url: None,
            reaction_retry_delay_ms: REACTION_RETRY_DELAY_MS,
            send_timeout_ms: SEND_TIMEOUT_SECS * 1000,
            now_ts_override: None,
            sent_files_log: Vec::new(),
        };

        if let Some(grp) = initial_group {
            ctrl.refresh_conversations(scene, None, Some(grp));
        } else {
            ctrl.refresh_friends(scene, initial_friend);
        }
        ctrl
    }

    pub fn set_friends_override(&mut self, friends: Option<FriendsService>) {
        self.friends_override = friends;
    }

    pub fn set_gif_search_base_url(&mut self, base_url: Option<String>) {
        self.gif_search_base_url = base_url;
    }

    pub fn set_reaction_retry_delay_ms(&mut self, delay_ms: u64) {
        self.reaction_retry_delay_ms = delay_ms;
    }

    pub fn set_send_timeout_ms(&mut self, timeout_ms: u64) {
        self.send_timeout_ms = timeout_ms;
    }

    pub fn set_now_ts_override(&mut self, now_ts: Option<i64>) {
        self.now_ts_override = now_ts;
    }

    pub fn set_stream_enabled(&mut self, scene: &mut Scene, enabled: bool) {
        self.stream_enabled = enabled;
        scene.set_visible(self.stream_btn, enabled && self.selected_group.is_none());
    }

    pub fn sent_files_log(&self) -> &[(String, Vec<PathBuf>)] {
        &self.sent_files_log
    }

    pub fn selected_friend(&self) -> Option<&Friend> {
        self.selected_friend.as_ref()
    }

    pub fn selected_group(&self) -> Option<&ChatGroup> {
        self.selected_group.as_ref()
    }

    pub fn selected_group_id(&self) -> Option<String> {
        self.selected_group.as_ref().map(|g| g.id.clone())
    }

    pub fn editing_message_id(&self) -> Option<&str> {
        self.editing_msg_id.as_deref()
    }

    fn conversation_key(&self) -> Option<String> {
        if let Some(ref g) = self.selected_group {
            Some(ChatStore::group_key(&g.id))
        } else {
            self.selected_friend.as_ref().map(|f| f.key.clone())
        }
    }

    pub fn shown_count(&self) -> usize {
        self.shown_count
    }

    pub fn overlay_kind(&self) -> &'static str {
        match self.overlay {
            ChatOverlay::None => "none",
            ChatOverlay::FriendMenu { .. } => "friend_menu",
            ChatOverlay::GroupMenu { .. } => "group_menu",
            ChatOverlay::BubbleMenu { .. } => "bubble_menu",
            ChatOverlay::RemoveConfirm { .. } => "remove_confirm",
            ChatOverlay::BlockConfirm { .. } => "block_confirm",
            ChatOverlay::LeaveGroupConfirm { .. } => "leave_group_confirm",
            ChatOverlay::RemoveFailedInfo { .. } => "remove_failed_info",
            ChatOverlay::SafetyDialog { .. } => "safety_dialog",
            ChatOverlay::CreateGroup { .. } => "create_group",
            ChatOverlay::GroupMembers { .. } => "group_members",
            ChatOverlay::ReactionBar { .. } => "reaction_bar",
            ChatOverlay::EmojiPicker { .. } => "emoji_picker",
            ChatOverlay::GifPicker { .. } => "gif_picker",
        }
    }

    fn effective_friends(&self) -> &FriendsService {
        self.friends_override.as_ref().unwrap_or(&self.social.friends)
    }

    fn current_ts(&self) -> i64 {
        self.now_ts_override
            .unwrap_or_else(|| Timestamp::now().as_second())
    }

    pub fn active_gif_players(&self) -> Vec<GifPlayer> {
        let mut out: Vec<GifPlayer> = self.players.iter().map(|r| r.player.clone()).collect();
        out.extend(self.retired_players.iter().cloned());
        out
    }

    pub fn set_hub_active(&mut self, active: bool, now_ms: u64) {
        self.hub_active = active;
        self.last_now_ms = now_ms;
        self.now_ms_shared.store(now_ms, Ordering::Relaxed);
        for reg in &self.players {
            reg.player.set_window_active(active, now_ms);
        }
        if active {
            self.seen();
        }
    }

    pub fn on_hub_closed(&mut self) {
        self.hub_active = false;
        self.players.clear();
        self.retired_players.clear();
        self.pending_avatars.clear();
        self.retired_textures.extend(self.avatar_textures.drain().map(|(_, id)| id));
    }

    pub fn take_retired_textures(&mut self) -> Vec<TextureId> {
        std::mem::take(&mut self.retired_textures)
    }

    pub fn seen(&mut self) {
        if !self.hub_active {
            return;
        }
        if let Some(key) = self.conversation_key() {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.mark_read(&key);
        }
    }

    pub fn queue_select_friend_key(&self, friend_key: Option<String>) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(ChatUiEvent::SelectFriendKeyExternal(friend_key));
        self.social.dispatcher.post(Box::new(|| {}));
    }

    pub fn queue_select_group_id(&self, group_id: Option<String>) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(ChatUiEvent::SelectGroupIdExternal(group_id));
        self.social.dispatcher.post(Box::new(|| {}));
    }

    pub fn queue_refresh(&self) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(ChatUiEvent::RefreshExternal);
        self.social.dispatcher.post(Box::new(|| {}));
    }

    pub fn needs_tick(&self) -> bool {
        matches!(
            self.overlay,
            ChatOverlay::GifPicker { debounce_deadline_ms: Some(d), .. } if d != 0
        )
    }

    pub fn on_tick(&mut self, now_ms: u64) {
        self.last_now_ms = now_ms;
        self.now_ms_shared.store(now_ms, Ordering::Relaxed);
        if let ChatOverlay::GifPicker {
            debounce_deadline_ms: Some(deadline),
            query,
            ask_key,
            ..
        } = &mut self.overlay
            && now_ms >= *deadline
        {
            *deadline = 0;
            let q = query.clone();
            let has_key = !*ask_key && {
                let s = self
                    .social
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                effective_giphy_key(&s).is_some()
            };
            self.overlay = match std::mem::replace(&mut self.overlay, ChatOverlay::None) {
                ChatOverlay::GifPicker {
                    query,
                    results,
                    error_note,
                    ask_key,
                    api_key_draft,
                    x,
                    y,
                    ..
                } => ChatOverlay::GifPicker {
                    query,
                    results,
                    error_note,
                    ask_key,
                    loading: has_key,
                    debounce_deadline_ms: None,
                    api_key_draft,
                    request_id: self.next_gif_req_id,
                    x,
                    y,
                },
                other => other,
            };
            if has_key {
                self.spawn_gif_search(&q);
            }
        }
    }

    pub fn tick_gifs(&mut self, now_ms: u64, textures: &mut TextureStore) -> bool {
        self.last_now_ms = now_ms;
        self.now_ms_shared.store(now_ms, Ordering::Relaxed);
        let mut changed = false;

        for tid in self.retired_textures.drain(..) {
            textures.remove(tid);
            changed = true;
        }
        for p in self.retired_players.drain(..) {
            p.release_textures(textures);
        }

        for reg in &self.players {
            if reg.player.uploaded_frame_count() == 0
                && reg.player.upload_current_frame(textures).is_some()
            {
                changed = true;
                if reg.fit_height {
                    self.needs_layout_nodes.push(reg.node_id);
                }
            }
            if reg.player.tick(now_ms, textures) {
                changed = true;
            }
        }
        changed
    }

    fn flush_textures_and_avatars(&mut self, scene: &mut Scene, textures: &mut TextureStore) -> bool {
        let mut changed = false;
        for tid in self.retired_textures.drain(..) {
            textures.remove(tid);
            changed = true;
        }
        for p in self.retired_players.drain(..) {
            p.release_textures(textures);
        }
        for pending in self.pending_avatars.drain(..) {
            let tex_id = if let Some(&existing) = self.avatar_textures.get(&pending.cache_key)
                && textures.get(existing).is_some()
            {
                existing
            } else {
                let id = TextureId(NEXT_AVATAR_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
                textures.insert_rgba_premul(id, pending.width, pending.height, pending.rgba_premul);
                self.avatar_textures.insert(pending.cache_key, id);
                id
            };
            if let Some(node) = scene.nodes.get_mut(pending.image_node)
                && let NodeKind::Image(ref mut img) = node.kind
            {
                img.texture = tex_id;
            }
            scene.set_visible(pending.image_node, true);
            scene.set_visible(pending.initials_node, false);
            if let Some(face) = scene.nodes.get_mut(pending.face_node)
                && let NodeKind::Container { ref mut bg, .. } = face.kind
            {
                *bg = Some(Brush::Solid(Color32::TRANSPARENT));
            }
            scene.mark_dirty(pending.face_node, DirtyFlags::PAINT);
            changed = true;
        }
        for reg in &self.players {
            if reg.player.uploaded_frame_count() == 0
                && reg.player.upload_current_frame(textures).is_some()
            {
                changed = true;
                let flags = if reg.fit_height {
                    DirtyFlags::LAYOUT | DirtyFlags::PAINT
                } else {
                    DirtyFlags::PAINT
                };
                scene.mark_dirty(reg.node_id, flags);
            }
        }
        for nid in self.needs_layout_nodes.drain(..) {
            scene.mark_dirty(nid, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
            changed = true;
        }
        changed
    }

    pub fn sync_scene(
        &mut self,
        scene: &mut Scene,
        textures: Option<&mut TextureStore>,
        now_ms: u64,
    ) -> bool {
        self.last_now_ms = now_ms;
        self.now_ms_shared.store(now_ms, Ordering::Relaxed);
        let mut dirty = false;

        // Check GIPHY debounce timer
        if let ChatOverlay::GifPicker {
            debounce_deadline_ms: Some(deadline),
            query,
            ask_key,
            ..
        } = &self.overlay
            && now_ms >= *deadline
        {
            let q = query.clone();
            let has_key = !*ask_key && {
                let s = self
                    .social
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                effective_giphy_key(&s).is_some()
            };
            if let ChatOverlay::GifPicker {
                ref mut debounce_deadline_ms,
                ref mut loading,
                ref mut request_id,
                ..
            } = self.overlay
            {
                *debounce_deadline_ms = None;
                *loading = has_key;
                *request_id = self.next_gif_req_id;
            }
            if has_key {
                self.spawn_gif_search(&q);
                self.update_gif_picker_ui(scene, false);
                dirty = true;
            }
        }

        // Apply deferred scroll-offset restoration after Taffy computed new content_height
        if let Some(from_end) = self.pending_keep_from_end.take()
            && let Some(NodeKind::ScrollView(sv)) =
                scene.nodes.get(self.messages_scroll).map(|n| &n.kind)
        {
            let target_y = (sv.content_height - from_end).max(0.0);
            if scene.set_scroll_offset(self.messages_scroll, 0.0, target_y) {
                dirty = true;
            }
        }
        if self.pending_scroll_to_end {
            if let Some(NodeKind::ScrollView(sv)) =
                scene.nodes.get(self.messages_scroll).map(|n| &n.kind)
            {
                let vh = scene
                    .nodes
                    .get(self.messages_scroll)
                    .map_or(0.0, |n| n.layout.height.max(0.0));
                if sv.content_height > 0.0 || vh > 0.0 {
                    self.pending_scroll_to_end = false;
                    if sv.offset_y >= 999_000.0 {
                        let target_y = (sv.content_height - vh).max(0.0);
                        let _ = scene.set_scroll_offset(self.messages_scroll, 0.0, target_y);
                        dirty = true;
                    }
                }
            } else {
                self.pending_scroll_to_end = false;
            }
        }

        let drained: Vec<ChatUiEvent> = {
            let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
            q.drain(..).collect()
        };

        for ev in drained {
            dirty = true;
            match ev {
                ChatUiEvent::SearchChanged(txt) => {
                    self.search_filter = txt;
                    self.show_list(scene);
                }
                ChatUiEvent::AddFriend => {
                    self.dismiss_overlay(scene);
                    self.social
                        .push_command(SocialCommand::OpenHubPage("add".to_string()));
                }
                ChatUiEvent::OpenCreateGroup => {
                    self.overlay = ChatOverlay::CreateGroup {
                        name_draft: String::new(),
                        selected_keys: HashSet::new(),
                    };
                    self.render_overlay(scene);
                }
                ChatUiEvent::CreateGroupNameChanged(txt) => {
                    if let ChatOverlay::CreateGroup {
                        ref mut name_draft,
                        ..
                    } = self.overlay
                    {
                        *name_draft = txt.chars().take(ChatGroup::MAX_NAME).collect();
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::ToggleCreateGroupMember(key) => {
                    if let ChatOverlay::CreateGroup {
                        ref mut selected_keys,
                        ..
                    } = self.overlay
                    {
                        if selected_keys.contains(&key) {
                            selected_keys.remove(&key);
                        } else if selected_keys.len() < ChatGroup::MAX_MEMBERS - 1 {
                            selected_keys.insert(key);
                        }
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::SubmitCreateGroup => {
                    let params = match &self.overlay {
                        ChatOverlay::CreateGroup {
                            name_draft,
                            selected_keys,
                        } => Some((name_draft.clone(), selected_keys.clone())),
                        _ => None,
                    };
                    if let Some((name, keys)) = params {
                        let chosen: Vec<Friend> = self
                            .effective_friends()
                            .friends()
                            .into_iter()
                            .filter(|f| keys.contains(&f.key))
                            .collect();
                        if !name.trim().is_empty() && !chosen.is_empty() {
                            self.dismiss_overlay(scene);
                            if let Some(grp) = self.social.create_group(&name, &chosen) {
                                scene.set_visible(self.empty_view, false);
                                scene.set_visible(self.split_view, true);
                                self.select_group(scene, grp);
                            }
                        }
                    }
                }
                ChatUiEvent::SelectFriend(key) => {
                    self.dismiss_overlay(scene);
                    if let Some(friend) = self.effective_friends().find(&key) {
                        self.select_friend(scene, friend);
                    }
                }
                ChatUiEvent::SelectGroup(group_id) => {
                    self.dismiss_overlay(scene);
                    if let Some(group) = self
                        .social
                        .groups()
                        .into_iter()
                        .find(|g| g.id == group_id)
                    {
                        self.select_group(scene, group);
                    }
                }
                ChatUiEvent::SelectFriendKeyExternal(maybe_key) => {
                    self.dismiss_overlay(scene);
                    let target = maybe_key.and_then(|k| self.effective_friends().find(&k));
                    if let Some(friend) = target {
                        let friends = self.effective_friends().friends();
                        if friends.is_empty() {
                            self.refresh_friends(scene, None);
                        } else {
                            scene.set_visible(self.empty_view, false);
                            scene.set_visible(self.split_view, true);
                            let same = self.selected_group.is_none()
                                && self
                                    .selected_friend
                                    .as_ref()
                                    .is_some_and(|cur| cur.key == friend.key);
                            if same {
                                self.selected_friend = Some(friend);
                                self.seen();
                                self.show_header(scene);
                                self.show_list(scene);
                                if matches!(self.overlay, ChatOverlay::None) {
                                    scene.set_focus(Some(self.composer_input));
                                }
                            } else {
                                self.composer_text.clear();
                                self.set_composer_input_text(scene, "");
                                self.select_friend(scene, friend);
                            }
                        }
                    } else {
                        self.refresh_friends(scene, None);
                    }
                }
                ChatUiEvent::SelectGroupIdExternal(maybe_id) => {
                    self.dismiss_overlay(scene);
                    let target = maybe_id.and_then(|id| {
                        self.social.groups().into_iter().find(|g| g.id == id)
                    });
                    if let Some(group) = target {
                        scene.set_visible(self.empty_view, false);
                        scene.set_visible(self.split_view, true);
                        let same = self
                            .selected_group
                            .as_ref()
                            .is_some_and(|cur| cur.id == group.id);
                        if same {
                            self.selected_group = Some(group);
                            self.seen();
                            self.show_header(scene);
                            self.show_list(scene);
                            if matches!(self.overlay, ChatOverlay::None) {
                                scene.set_focus(Some(self.composer_input));
                            }
                        } else {
                            self.composer_text.clear();
                            self.set_composer_input_text(scene, "");
                            self.select_group(scene, group);
                        }
                    } else {
                        self.refresh_friends(scene, None);
                    }
                }
                ChatUiEvent::FriendRightClick { friend_key, x, y } => {
                    if let Some(friend) = self.effective_friends().find(&friend_key) {
                        let (lx, ly) = self.window_to_overlay_local(scene, x, y, 180.0, 48.0);
                        self.overlay = ChatOverlay::FriendMenu { friend, x: lx, y: ly };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::GroupRightClick { group_id, x, y } => {
                    if let Some(group) = self
                        .social
                        .groups()
                        .into_iter()
                        .find(|g| g.id == group_id)
                    {
                        let (lx, ly) = self.window_to_overlay_local(scene, x, y, 180.0, 48.0);
                        self.overlay = ChatOverlay::GroupMenu { group, x: lx, y: ly };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::Wave => {
                    if let Some(friend) = self.selected_friend.clone() {
                        let _ = self.wave_at(&friend);
                    }
                }
                ChatUiEvent::VideoCall => {
                    if let Some(friend) = self.selected_friend.clone() {
                        self.social.call_friend(friend);
                    }
                }
                ChatUiEvent::Stream => {
                    if let Some(friend) = self.selected_friend.clone() {
                        if let Some(ref cb) = self.on_stream {
                            cb(&friend);
                        } else {
                            self.social.push_command(SocialCommand::ShowPeek {
                                glyph: Some("\u{E7F4}".to_string()),
                                title: format!("Stream to {}", friend.name),
                                subtitle: "Starting screen share…".to_string(),
                                duration_s: 2.5,
                            });
                        }
                    }
                }
                ChatUiEvent::ShowSafetyDialog => {
                    if let Some(ref group) = self.selected_group {
                        let safety = ChatCrypto::group_safety_number(
                            &group.id,
                            group.members.iter().map(|m| m.key.as_str()),
                        );
                        let body = format!(
                            "Messages in “{}” are end-to-end encrypted pair by pair (ECDH P-256 + AES-256-GCM) and encrypted locally on disk.\n\nCompare this group safety number with the other members to verify everyone's keys:\n\n{safety}",
                            group.name
                        );
                        self.overlay = ChatOverlay::SafetyDialog {
                            title: "End-to-end encrypted group".to_string(),
                            body,
                            copy_text: Some(safety),
                            verify_key: None,
                        };
                        self.render_overlay(scene);
                    } else if let Some(friend) = self
                        .selected_friend
                        .as_ref()
                        .map(|f| self.effective_friends().find(&f.key).unwrap_or_else(|| f.clone()))
                    {
                        let one_to_one = self
                            .social
                            .my_public_key()
                            .map(|my_k| ChatCrypto::safety_number(&my_k, &friend.key));
                        let verified = self.effective_friends().is_safety_number_verified(&friend);
                        let body = if let Some(ref code) = one_to_one {
                            let verify_note = match friend.key_pinned_at {
                                _ if !verified => String::new(),
                                Some(pinned) => {
                                    let day = zoned_local(pinned, &TimeZone::system());
                                    format!(
                                        "\n\nVerified on {:04}-{:02}-{:02}.",
                                        day.year(),
                                        day.month(),
                                        day.day()
                                    )
                                }
                                None => "\n\nSafety number verified.".to_string(),
                            };
                            format!(
                                "Messages with {} are encrypted with ECDH P-256 + AES-256-GCM in transit and encrypted locally on disk.\n\nCompare this safety number with {} to verify your connection:\n\n{code}{verify_note}",
                                friend.name, friend.name
                            )
                        } else {
                            format!(
                                "Messages with {} are encrypted with ECDH P-256 + AES-256-GCM in transit and encrypted locally on disk.",
                                friend.name
                            )
                        };
                        self.overlay = ChatOverlay::SafetyDialog {
                            title: "End-to-end encrypted chat".to_string(),
                            body,
                            verify_key: (one_to_one.is_some() && !verified).then(|| friend.key.clone()),
                            copy_text: one_to_one,
                        };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::OpenGroupMembers => {
                    if let Some(ref group) = self.selected_group {
                        self.overlay = ChatOverlay::GroupMembers {
                            group_id: group.id.clone(),
                        };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::AddGroupMember(friend_key) => {
                    if let Some(group) = self.selected_group.clone()
                        && let Some(friend) = self.effective_friends().find(&friend_key)
                    {
                        self.dismiss_overlay(scene);
                        if let Some(updated) = self.social.add_group_member(&group, &friend) {
                            self.selected_group = Some(updated);
                            self.show_header(scene);
                            self.show_list(scene);
                        }
                    }
                }
                ChatUiEvent::OpenLeaveGroupConfirm(group_id) => {
                    if let Some(group) = self
                        .social
                        .groups()
                        .into_iter()
                        .find(|g| g.id == group_id)
                    {
                        self.overlay = ChatOverlay::LeaveGroupConfirm { group };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::ConfirmLeaveGroup(group_id) => {
                    self.dismiss_overlay(scene);
                    if let Some(group) = self
                        .social
                        .groups()
                        .into_iter()
                        .find(|g| g.id == group_id)
                    {
                        self.social.leave_group(&group);
                        if self.selected_group.as_ref().is_some_and(|g| g.id == group_id) {
                            self.selected_group = None;
                        }
                        self.refresh_friends(scene, None);
                    }
                }
                ChatUiEvent::BeginEdit(msg_id) => {
                    self.dismiss_overlay(scene);
                    if let Some(key) = self.conversation_key() {
                        let msg_opt = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .cloned();
                        if let Some(msg) = msg_opt {
                            self.begin_edit(scene, &msg);
                        }
                    }
                }
                ChatUiEvent::CancelEdit => {
                    self.cancel_edit(scene);
                }
                ChatUiEvent::ShowEarlier => {
                    let from_end = scene
                        .nodes
                        .get(self.messages_scroll)
                        .and_then(|n| match n.kind {
                            NodeKind::ScrollView(sv) => {
                                Some((sv.content_height - sv.offset_y).max(0.0))
                            }
                            _ => None,
                        });
                    self.pending_scroll_to_end = false;
                    self.shown_count = self.shown_count.saturating_add(SHOW_MORE_STEP);
                    self.show_messages(scene, false);
                    self.pending_keep_from_end = from_end;
                }
                ChatUiEvent::SayHi => {
                    if let Some(friend) = self.selected_friend.clone() {
                        self.send_chat(&friend, "\u{1F44B}");
                        self.show_list(scene);
                        self.show_messages(scene, true);
                    }
                }
                ChatUiEvent::AttachFiles => {
                    if let Some(friend) = self.selected_friend.clone() {
                        self.social.push_command(SocialCommand::PickFiles {
                            title: "Choose files to send".to_string(),
                            multiple: true,
                            tag: format!("chat:{}", friend.key),
                        });
                        scene.set_focus(Some(self.composer_input));
                    }
                }
                ChatUiEvent::ComposerChanged(txt) => {
                    self.composer_text = txt;
                    self.update_composer_chrome(scene);
                }
                ChatUiEvent::SubmitComposer => {
                    self.send_input(scene);
                }
                ChatUiEvent::OpenGifPicker => {
                    self.open_gif_picker(scene);
                }
                ChatUiEvent::BubbleLeftClick(msg_id) => {
                    let is_double = self.last_click.as_ref().is_some_and(|(prev_id, prev_ms)| {
                        prev_id == &msg_id
                            && now_ms.saturating_sub(*prev_ms) <= DOUBLE_CLICK_MS
                    });
                    if is_double {
                        self.last_click = None;
                        if let Some(key) = self.conversation_key() {
                            let cur = self
                                .social
                                .chats
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .find(&key, &msg_id)
                                .cloned();
                            if let Some(msg) = cur {
                                let next = if msg.my_reaction.as_deref()
                                    == Some(ChatReaction::DOUBLE_CLICK)
                                {
                                    None
                                } else {
                                    Some(ChatReaction::DOUBLE_CLICK)
                                };
                                self.react_active(&msg.id, next);
                                self.show_messages(scene, false);
                            }
                        }
                    } else {
                        self.last_click = Some((msg_id, now_ms));
                    }
                }
                ChatUiEvent::BubbleRightClick { msg_id, x, y } => {
                    if let Some(key) = self.conversation_key() {
                        let msg = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .cloned();
                        if let Some(msg) = msg {
                            let h = if msg.mine && msg.gif.is_none() && msg.state == ChatState::Sent {
                                122.0
                            } else {
                                86.0
                            };
                            let (lx, ly) = self.window_to_overlay_local(scene, x, y, 180.0, h);
                            self.overlay = ChatOverlay::BubbleMenu {
                                msg,
                                x: lx,
                                y: ly,
                            };
                            self.render_overlay(scene);
                        }
                    }
                }
                ChatUiEvent::HoverReactClick { msg_id, x, y } => {
                    if let Some(key) = self.conversation_key() {
                        let msg = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .cloned();
                        if let Some(msg) = msg {
                            let (lx, ly) = self.window_to_overlay_local(scene, x, y, 272.0, 52.0);
                            self.overlay = ChatOverlay::ReactionBar {
                                msg,
                                x: lx,
                                y: ly,
                            };
                            self.render_overlay(scene);
                        }
                    }
                }
                ChatUiEvent::ReactionPillClick(msg_id) => {
                    if let Some(key) = self.conversation_key() {
                        let has_mine = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .is_some_and(|m| m.my_reaction.is_some());
                        if has_mine {
                            self.react_active(&msg_id, None);
                            self.show_messages(scene, false);
                        }
                    }
                }
                ChatUiEvent::RetryMessage(msg_id) => {
                    if let Some(group) = self.selected_group.clone() {
                        let msg_opt = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&ChatStore::group_key(&group.id), &msg_id)
                            .cloned();
                        if let Some(msg) = msg_opt {
                            self.social.retry_group(&group, &msg);
                            self.show_messages(scene, false);
                        }
                    } else if let Some(friend) = self.selected_friend.clone() {
                        self.retry_chat(&friend, &msg_id);
                        self.show_messages(scene, false);
                    }
                }
                ChatUiEvent::OpenReactionBarFromMenu(msg_id, x, y) => {
                    if let Some(key) = self.conversation_key() {
                        let msg = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .cloned();
                        if let Some(msg) = msg {
                            let (lx, ly) = self.clamp_overlay_local(scene, x, y, 272.0, 52.0);
                            self.overlay = ChatOverlay::ReactionBar {
                                msg,
                                x: lx,
                                y: ly,
                            };
                            self.render_overlay(scene);
                        }
                    }
                }
                ChatUiEvent::CopyText(txt) => {
                    self.dismiss_overlay(scene);
                    self.social
                        .push_command(SocialCommand::CopyToClipboard(txt));
                }
                ChatUiEvent::OpenRemoveConfirm(key) => {
                    if let Some(friend) = self.effective_friends().find(&key) {
                        self.overlay = ChatOverlay::RemoveConfirm { friend };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::ConfirmRemoveFriend(key) => {
                    if let Some(friend) = self.effective_friends().find(&key) {
                        self.dismiss_overlay(scene);
                        self.remove_friend(scene, &friend);
                    }
                }
                ChatUiEvent::OpenBlockConfirm(key) => {
                    if let Some(friend) = self.effective_friends().find(&key) {
                        self.overlay = ChatOverlay::BlockConfirm { friend };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::ConfirmBlockFriend(key) => {
                    if let Some(friend) = self.effective_friends().find(&key) {
                        self.dismiss_overlay(scene);
                        self.block_friend(scene, &friend);
                    }
                }
                ChatUiEvent::MarkSafetyVerified(key) => {
                    self.dismiss_overlay(scene);
                    if let Some(friend) = self.effective_friends().find(&key)
                        && self.effective_friends().verify_safety_number(&friend)
                    {
                        if self.selected_friend.as_ref().is_some_and(|f| f.key == key) {
                            self.selected_friend = self.effective_friends().find(&key);
                        }
                        self.show_header(scene);
                    }
                }
                ChatUiEvent::RemoveFriendFinished { name, notified } => {
                    self.refresh_friends(scene, None);
                    if !notified {
                        self.overlay = ChatOverlay::RemoveFailedInfo { friend_name: name };
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::DismissOverlay => {
                    self.dismiss_overlay(scene);
                }
                ChatUiEvent::PickQuickOrPickerEmoji { msg_id, emoji } => {
                    let custom_slot = match &self.overlay {
                        ChatOverlay::EmojiPicker {
                            customizing: true,
                            slot,
                            ..
                        } => Some(*slot),
                        _ => None,
                    };
                    if let Some(slot_opt) = custom_slot {
                        if let Some(idx) = slot_opt {
                            self.set_quick_reaction_slot(idx, &emoji);
                            if let ChatOverlay::EmojiPicker { ref mut slot, .. } = self.overlay {
                                *slot = None;
                            }
                            self.render_overlay(scene);
                        }
                    } else {
                        let conv_key = self.conversation_key();
                        self.dismiss_overlay(scene);
                        if let Some(key) = conv_key {
                            let cur = self
                                .social
                                .chats
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .find(&key, &msg_id)
                                .and_then(|m| m.my_reaction.clone());
                            let next = if cur.as_deref() == Some(emoji.as_str()) {
                                None
                            } else {
                                Some(emoji.as_str())
                            };
                            self.react_active(&msg_id, next);
                            self.show_messages(scene, false);
                        }
                    }
                }
                ChatUiEvent::OpenEmojiPicker { msg_id, x, y } => {
                    if let Some(key) = self.conversation_key() {
                        let msg = self
                            .social
                            .chats
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .find(&key, &msg_id)
                            .cloned();
                        if let Some(msg) = msg {
                            let (lx, ly) = self.clamp_overlay_local(scene, x, y, 340.0, 348.0);
                            self.overlay = ChatOverlay::EmojiPicker {
                                msg,
                                customizing: false,
                                slot: None,
                                x: lx,
                                y: ly,
                            };
                            self.render_overlay(scene);
                        }
                    }
                }
                ChatUiEvent::ToggleEmojiCustomize => {
                    let mut reclamp_pos = None;
                    if let ChatOverlay::EmojiPicker {
                        ref mut customizing,
                        ref mut slot,
                        x,
                        y,
                        ..
                    } = self.overlay
                    {
                        *customizing = !*customizing;
                        *slot = None;
                        if *customizing {
                            reclamp_pos = Some((x, y));
                        }
                    }
                    if let Some((ox, oy)) = reclamp_pos {
                        let (cx, cy) = self.clamp_overlay_local(scene, ox, oy, 340.0, 348.0);
                        if let ChatOverlay::EmojiPicker {
                            ref mut x,
                            ref mut y,
                            ..
                        } = self.overlay
                        {
                            *x = cx;
                            *y = cy;
                        }
                    }
                    if matches!(self.overlay, ChatOverlay::EmojiPicker { .. }) {
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::SelectCustomizeSlot(idx) => {
                    if let ChatOverlay::EmojiPicker {
                        customizing: true,
                        ref mut slot,
                        ..
                    } = self.overlay
                    {
                        *slot = Some(idx);
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::ResetQuickReactions => {
                    self.reset_quick_reactions();
                    if let ChatOverlay::EmojiPicker { ref mut slot, .. } = self.overlay {
                        *slot = None;
                        self.render_overlay(scene);
                    }
                }
                ChatUiEvent::GifSearchChanged(q) => {
                    let has_key = {
                        let s = self
                            .social
                            .settings
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        effective_giphy_key(&s).is_some()
                    };
                    if let ChatOverlay::GifPicker {
                        ref mut query,
                        ref mut debounce_deadline_ms,
                        ask_key,
                        ..
                    } = self.overlay
                    {
                        *query = q;
                        *debounce_deadline_ms = if has_key && !ask_key {
                            Some(now_ms.saturating_add(GIPHY_DEBOUNCE_MS))
                        } else {
                            None
                        };
                    }
                }
                ChatUiEvent::GifApiKeyDraftChanged(draft) => {
                    if let ChatOverlay::GifPicker {
                        ref mut api_key_draft,
                        ..
                    } = self.overlay
                    {
                        *api_key_draft = draft;
                    }
                }
                ChatUiEvent::SaveGifApiKey => {
                    let key_to_save = match &self.overlay {
                        ChatOverlay::GifPicker { api_key_draft, .. } => {
                            let t = api_key_draft.trim().to_string();
                            if t.is_empty() { None } else { Some(t) }
                        }
                        _ => None,
                    };
                    if let Some(k) = key_to_save {
                        {
                            let mut s = self.social.settings.lock().unwrap_or_else(|e| e.into_inner());
                            s.gif_search_key = Some(k);
                            s.save();
                        }
                        self.social.push_command(SocialCommand::SettingsMutated);
                        let mut pending_query = None;
                        if let ChatOverlay::GifPicker {
                            ref query,
                            ref mut ask_key,
                            ref mut error_note,
                            ref mut loading,
                            ref mut request_id,
                            ..
                        } = self.overlay
                        {
                            *ask_key = false;
                            *error_note = None;
                            *loading = true;
                            *request_id = self.next_gif_req_id;
                            pending_query = Some(query.clone());
                        }
                        if let Some(q) = pending_query {
                            self.spawn_gif_search(&q);
                        }
                        self.update_gif_picker_ui(scene, true);
                    }
                }
                ChatUiEvent::PickGifResult(url) => {
                    self.dismiss_overlay(scene);
                    if let Some(group) = self.selected_group.clone() {
                        self.social.send_group_gif(&group, &url);
                        self.show_list(scene);
                        self.show_messages(scene, true);
                    } else if let Some(friend) = self.selected_friend.clone() {
                        self.send_gif(&friend, &url);
                        self.show_list(scene);
                        self.show_messages(scene, true);
                    }
                }
                ChatUiEvent::GifSearchFinished {
                    request_id,
                    result,
                } => {
                    if let ChatOverlay::GifPicker {
                        request_id: cur_id,
                        ref mut results,
                        ref mut error_note,
                        ref mut ask_key,
                        ref mut loading,
                        ..
                    } = self.overlay
                        && cur_id == request_id
                    {
                        *loading = false;
                        match result {
                            Ok(list) => {
                                *results = list;
                                *error_note = None;
                                *ask_key = false;
                            }
                            Err(GifSearchErrorKind::InvalidKey) => {
                                results.clear();
                                {
                                    let mut s = self
                                        .social
                                        .settings
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    s.gif_search_key = None;
                                    s.save();
                                }
                                self.social.push_command(SocialCommand::SettingsMutated);
                                *error_note = Some("GIPHY didn't accept the key.".to_string());
                                *ask_key = true;
                            }
                            Err(GifSearchErrorKind::Other(msg)) => {
                                results.clear();
                                *error_note = Some(format!("{msg}."));
                            }
                        }
                        self.update_gif_picker_ui(scene, false);
                    }
                }
                ChatUiEvent::GifLoaded(nid, fit_height) => {
                    let flags = if fit_height {
                        DirtyFlags::LAYOUT | DirtyFlags::PAINT
                    } else {
                        DirtyFlags::PAINT
                    };
                    scene.mark_dirty(nid, flags);
                    if fit_height {
                        self.needs_layout_nodes.push(nid);
                    }
                }
                ChatUiEvent::DeliveryUpdated => {
                    self.show_messages(scene, false);
                    self.show_list(scene);
                }
                ChatUiEvent::RefreshExternal => {
                    self.catch_up(scene);
                }
                ChatUiEvent::SetNodeBg { node, bg } => {
                    if let Some(n) = scene.nodes.get_mut(node)
                        && let NodeKind::Container { bg: ref mut cur, .. } = n.kind
                    {
                        *cur = bg;
                        scene.mark_dirty(node, DirtyFlags::PAINT);
                    }
                }
                ChatUiEvent::SetNodeTransform { node, transform } => {
                    if scene.nodes.contains_key(node) {
                        scene.set_transform(node, transform);
                    }
                }
            }
        }

        if let Some(tex) = textures
            && self.flush_textures_and_avatars(scene, tex)
        {
            dirty = true;
        }

        dirty
    }

    // -----------------------------------------------------------------------
    // Friends & Messages Rendering
    // -----------------------------------------------------------------------

    pub fn refresh_friends(&mut self, scene: &mut Scene, preferred: Option<Friend>) {
        self.refresh_conversations(scene, preferred, None);
    }

    pub fn refresh_conversations(
        &mut self,
        scene: &mut Scene,
        preferred_friend: Option<Friend>,
        preferred_group: Option<ChatGroup>,
    ) {
        let friends = self.effective_friends().friends();
        let groups = self.social.groups();
        if friends.is_empty() && groups.is_empty() {
            self.cancel_edit(scene);
            self.selected_friend = None;
            self.selected_group = None;
            self.shown_count = SHOWN_AT_FIRST;
            self.composer_text.clear();
            self.set_composer_input_text(scene, "");
            self.retire_section_players(PlayerSection::List);
            self.retire_section_players(PlayerSection::Messages);
            clear_children(scene, self.list_container);
            clear_children(scene, self.messages_container);
            scene.set_visible(self.empty_view, true);
            scene.set_visible(self.split_view, false);
            return;
        }

        scene.set_visible(self.empty_view, false);
        scene.set_visible(self.split_view, true);

        if let Some(pg) = preferred_group
            && let Some(target) = groups.iter().find(|g| g.id == pg.id).cloned()
        {
            let same = self
                .selected_group
                .as_ref()
                .is_some_and(|cur| cur.id == target.id);
            if same {
                self.selected_group = Some(target);
                self.show_header(scene);
                self.show_list(scene);
            } else {
                self.composer_text.clear();
                self.set_composer_input_text(scene, "");
                self.select_group(scene, target);
            }
            return;
        }

        let preferred_match =
            preferred_friend.and_then(|p| friends.iter().find(|f| f.key == p.key).cloned());
        if let Some(target) = preferred_match {
            let same = self.selected_group.is_none()
                && self
                    .selected_friend
                    .as_ref()
                    .is_some_and(|cur| cur.key == target.key);
            if same {
                self.selected_friend = Some(target);
                self.show_header(scene);
                self.show_list(scene);
            } else {
                self.composer_text.clear();
                self.set_composer_input_text(scene, "");
                self.select_friend(scene, target);
            }
            return;
        }

        if let Some(ref cur_g) = self.selected_group
            && let Some(updated_g) = groups.iter().find(|g| g.id == cur_g.id).cloned()
        {
            self.selected_group = Some(updated_g);
            self.show_header(scene);
            self.show_list(scene);
            return;
        }

        let keep = self
            .selected_friend
            .as_ref()
            .and_then(|cur| friends.iter().find(|f| f.key == cur.key).cloned());
        if let Some(updated) = keep {
            self.selected_group = None;
            self.selected_friend = Some(updated);
            self.show_header(scene);
            self.show_list(scene);
            return;
        }

        let (best_friend, best_group, pick_group) = {
            let chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            let bf = pick_initial_friend(&friends, &chats);
            let bg = groups
                .iter()
                .max_by(|a, b| {
                    let ua = chats.unread(&ChatStore::group_key(&a.id));
                    let ub = chats.unread(&ChatStore::group_key(&b.id));
                    let ta = chats.last(&ChatStore::group_key(&a.id)).map_or(a.created, |m| m.sent);
                    let tb = chats.last(&ChatStore::group_key(&b.id)).map_or(b.created, |m| m.sent);
                    ua.cmp(&ub)
                        .then_with(|| ta.cmp(&tb))
                        .then_with(|| b.name.to_lowercase().cmp(&a.name.to_lowercase()))
                })
                .cloned();
            let prefer_grp = match (&bf, &bg) {
                (None, Some(_)) => true,
                (Some(f), Some(g)) => {
                    let uf = chats.unread(&f.key);
                    let ug = chats.unread(&ChatStore::group_key(&g.id));
                    let tf = chats.last(&f.key).map_or(0, |m| m.sent);
                    let tg = chats
                        .last(&ChatStore::group_key(&g.id))
                        .map_or(g.created, |m| m.sent);
                    ug > uf || (ug == uf && tg > tf)
                }
                _ => false,
            };
            (bf, bg, prefer_grp)
        };

        self.composer_text.clear();
        self.set_composer_input_text(scene, "");
        if pick_group && let Some(g) = best_group {
            self.select_group(scene, g);
        } else if let Some(f) = best_friend {
            self.select_friend(scene, f);
        } else if let Some(g) = best_group {
            self.select_group(scene, g);
        } else {
            self.show_list(scene);
        }
    }

    pub fn catch_up(&mut self, scene: &mut Scene) {
        let friends = self.effective_friends().friends();
        let groups = self.social.groups();
        if friends.is_empty() && groups.is_empty() {
            self.refresh_friends(scene, None);
            return;
        }
        if let Some(ref cur_g) = self.selected_group {
            if let Some(updated_g) = groups.iter().find(|g| g.id == cur_g.id).cloned() {
                self.selected_group = Some(updated_g);
            } else {
                self.selected_group = None;
                self.refresh_friends(scene, None);
                return;
            }
        } else if let Some(ref cur) = self.selected_friend
            && let Some(updated) = friends.iter().find(|f| f.key == cur.key).cloned()
        {
            self.selected_friend = Some(updated);
        } else {
            self.refresh_friends(scene, None);
            return;
        }

        let at_end = scene
            .nodes
            .get(self.messages_scroll)
            .map(|n| match n.kind {
                NodeKind::ScrollView(sv) => {
                    let vh = n.layout.height.max(0.0);
                    sv.offset_y >= (sv.content_height - vh - 24.0).max(0.0)
                }
                _ => true,
            })
            .unwrap_or(true);

        self.show_header(scene);
        self.show_list(scene);
        self.show_messages(scene, at_end);
        self.seen();
    }

    pub fn select_friend(&mut self, scene: &mut Scene, friend: Friend) {
        let switched = self.selected_group.is_some()
            || self
                .selected_friend
                .as_ref()
                .is_none_or(|f| f.key != friend.key);
        if switched {
            self.cancel_edit(scene);
            self.shown_count = SHOWN_AT_FIRST;
        }
        self.selected_group = None;
        self.selected_friend = Some(friend);
        scene.set_visible(self.attach_btn, true);
        self.seen();
        self.show_header(scene);
        self.show_list(scene);
        self.show_messages(scene, true);
        if matches!(self.overlay, ChatOverlay::None) {
            scene.set_focus(Some(self.composer_input));
        }
    }

    pub fn select_group(&mut self, scene: &mut Scene, group: ChatGroup) {
        let switched = self.selected_friend.is_some()
            || self
                .selected_group
                .as_ref()
                .is_none_or(|g| g.id != group.id);
        if switched {
            self.cancel_edit(scene);
            self.shown_count = SHOWN_AT_FIRST;
        }
        self.selected_friend = None;
        self.selected_group = Some(group);
        scene.set_visible(self.attach_btn, false);
        self.seen();
        self.show_header(scene);
        self.show_list(scene);
        self.show_messages(scene, true);
        if matches!(self.overlay, ChatOverlay::None) {
            scene.set_focus(Some(self.composer_input));
        }
    }

    /// Who reacted with what, one per line; ours says a click removes it (C# `Reactions`).
    fn reaction_tooltip(
        &self,
        friend: Option<&Friend>,
        group: Option<&ChatGroup>,
        msg: &FriendMessage,
        meta: Option<&ChatMessageMeta>,
    ) -> String {
        let mine = |e: &str| crate::l10n::L10n::format_str("You {0} · click to remove", &[e]);
        let mut who = Vec::new();
        if let (Some(grp), Some(gr)) = (group, meta.and_then(|m| m.group_reactions.as_ref()))
            && !gr.is_empty()
        {
            let my_key = self.social.my_public_key();
            for (k, e) in gr {
                if my_key.as_deref() == Some(k.as_str()) {
                    who.push(mine(e));
                } else {
                    who.push(format!("{} {e}", self.group_member_name(grp, Some(k), None)));
                }
            }
        } else {
            if let Some(e) = msg.my_reaction.as_deref() {
                who.push(mine(e));
            }
            if let Some(e) = msg.their_reaction.as_deref() {
                who.push(format!("{} {e}", friend.map_or("", |f| f.name.as_str())));
            }
        }
        who.join("\n")
    }

    fn group_member_name(&self, group: &ChatGroup, key: Option<&str>, fallback: Option<&str>) -> String {
        if let Some(k) = key {
            if self.social.my_public_key().as_deref() == Some(k) {
                return "You".to_string();
            }
            if let Some(known) = self.effective_friends().find(k) {
                return known.name;
            }
            if let Some(m) = group.member(k) {
                return m.name.clone();
            }
        }
        fallback
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| "Member".to_string())
    }

    fn show_list(&mut self, scene: &mut Scene) {
        self.retire_section_players(PlayerSection::List);
        clear_children(scene, self.list_container);

        let filter = self.search_filter.trim().to_lowercase();
        let all_friends = self.effective_friends().friends();
        let all_groups = self.social.groups();
        let has_any_groups = !all_groups.is_empty();

        enum ListEntry {
            Friend(Friend),
            Group(ChatGroup),
        }

        let mut items: Vec<(i64, String, ListEntry)> = Vec::new();
        {
            let chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            for g in all_groups {
                if !filter.is_empty() && !g.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let sent = chats
                    .last(&ChatStore::group_key(&g.id))
                    .map_or(g.created, |m| m.sent);
                items.push((sent, g.name.clone(), ListEntry::Group(g)));
            }
            for f in all_friends {
                if !filter.is_empty() && !f.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let sent = chats.last(&f.key).map_or(0, |m| m.sent);
                items.push((sent, f.name.clone(), ListEntry::Friend(f)));
            }
        }
        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });

        if items.is_empty() {
            let msg = if filter.is_empty() {
                "No friends yet".to_string()
            } else if has_any_groups {
                format!("No chat called “{}”", self.search_filter.trim())
            } else {
                format!("No one called “{}”", self.search_filter.trim())
            };
            scene.add_node(
                self.list_container,
                Style {
                    margin: taffy::Rect {
                        left: length(10.0),
                        top: length(12.0),
                        right: length(10.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    msg,
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: self.theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            return;
        }

        let now_ts = self.current_ts();
        let tz = TimeZone::system();
        let selected_fkey = if self.selected_group.is_none() {
            self.selected_friend.as_ref().map(|f| f.key.clone())
        } else {
            None
        };
        let selected_gid = self.selected_group.as_ref().map(|g| g.id.clone());

        for (_, _, entry) in items {
            match entry {
                ListEntry::Friend(friend) => {
                    let online = self.effective_friends().is_online(&friend);
                    let (unread, last) = {
                        let chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
                        (chats.unread(&friend.key), chats.last(&friend.key).cloned())
                    };
                    let selected = selected_fkey.as_deref() == Some(friend.key.as_str());
                    self.build_friend_row(
                        scene,
                        &friend,
                        online,
                        unread,
                        last.as_ref(),
                        selected,
                        now_ts,
                        &tz,
                    );
                }
                ListEntry::Group(group) => {
                    let gkey = ChatStore::group_key(&group.id);
                    let (unread, last, sender_meta) = {
                        let chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
                        let last = chats.last(&gkey).cloned();
                        let meta = last
                            .as_ref()
                            .and_then(|m| chats.message_meta(&gkey, &m.id).cloned());
                        (chats.unread(&gkey), last, meta)
                    };
                    let selected = selected_gid.as_deref() == Some(group.id.as_str());
                    self.build_group_row(
                        scene,
                        &group,
                        unread,
                        last.as_ref(),
                        sender_meta.as_ref(),
                        selected,
                        now_ts,
                        &tz,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_friend_row(
        &mut self,
        scene: &mut Scene,
        friend: &Friend,
        online: bool,
        unread: i32,
        last: Option<&FriendMessage>,
        selected: bool,
        now_ts: i64,
        tz: &TimeZone,
    ) {
        let theme = self.theme.clone();
        let look = theme.look.clone();
        let rest_bg = if selected {
            Some(theme.selected.clone())
        } else {
            None
        };
        let hover_bg = if selected {
            theme.selected.clone()
        } else {
            Brush::Solid(theme.hover)
        };

        let row = scene.add_node(
            self.list_container,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(8.0),
                    top: length(7.0),
                    right: length(8.0),
                    bottom: length(7.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(1.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: rest_bg.clone(),
                border: None,
                radii: [10.0; 4],
                shadow: None,
            },
        );

        let face_wrap = scene.add_node(
            row,
            Style {
                size: Size {
                    width: length(44.0),
                    height: length(44.0),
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
        self.build_face_with_dot(scene, face_wrap, friend, 44.0, online);

        let right_col = scene.add_node(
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
                    left: length(11.0),
                    top: length(0.0),
                    right: length(2.0),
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

        let top_line = scene.add_node(
            right_col,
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
        let name_node = scene.add_node(
            top_line,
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
                friend.name.clone(),
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.5,
                    weight: if unread > 0 { 700 } else { 600 },
                    color: look.ink,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(name_node) {
            n.handlers.transparent_to_hit = true;
        }
        if let Some(m) = last {
            let time_str = format_list_time(m.sent, now_ts, tz);
            let time_node = scene.add_node(
                top_line,
                Style {
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(1.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    time_str,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: if unread > 0 { theme.accent } else { theme.faint },
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(time_node) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let bottom_line = scene.add_node(
            right_col,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(3.0),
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
        let preview_color = if unread > 0 { look.ink } else { theme.dim };

        if let Some(m) = last
            && let Some(ref gif_url) = m.gif
        {
            let gif_row = scene.add_node(
                bottom_line,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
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
            let thumb = GifPlayer::new(24.0, 16.0, 4.0, theme.card_strong, theme.faint)
                .with_options(false, false, false);
            thumb.set_attached(true, self.last_now_ms);
            thumb.set_visible(true, self.last_now_ms);
            thumb.set_window_active(self.hub_active, self.last_now_ms);
            let thumb_node = scene.add_node(
                gif_row,
                Style {
                    size: Size {
                        width: length(24.0),
                        height: length(16.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(thumb.clone())),
            );
            self.register_internal_player(
                thumb.clone(),
                thumb_node,
                false,
                PlayerSection::List,
                gif_url,
                48,
                1,
            );
            let lbl = if m.mine { "You: GIF" } else { "GIF" };
            let lbl_node = scene.add_node(
                gif_row,
                Style {
                    margin: taffy::Rect {
                        left: length(6.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    lbl,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: preview_color,
                        max_lines: Some(1),
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(lbl_node) {
                n.handlers.transparent_to_hit = true;
            }
        } else {
            let preview_text = match last {
                None => friend
                    .status
                    .clone()
                    .unwrap_or_else(|| if online { "Active now" } else { "Say hi 👋" }.to_string()),
                Some(m) => {
                    let body = m.text.replace('\n', " ");
                    if m.mine {
                        format!("You: {body}")
                    } else {
                        body
                    }
                }
            };
            let pnode = scene.add_node(
                bottom_line,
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
                    preview_text,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: preview_color,
                        max_lines: Some(1),
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(pnode) {
                n.handlers.transparent_to_hit = true;
            }
        }

        if unread > 0 {
            let badge_txt = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            let badge = scene.add_node(
                bottom_line,
                Style {
                    min_size: Size {
                        width: length(18.0),
                        height: length(18.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(5.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.accent)),
                    border: None,
                    radii: [9.0; 4],
                    shadow: None,
                },
            );
            let bt = scene.add_node(
                badge,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    badge_txt,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 10.5,
                        weight: 700,
                        color: theme.on_accent,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(bt) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let key_click = friend.key.clone();
        let key_rc = friend.key.clone();
        self.finish_conversation_row_handlers(
            scene,
            row,
            selected,
            rest_bg,
            hover_bg,
            ChatUiEvent::SelectFriend(key_click),
            ChatUiEvent::FriendRightClick {
                friend_key: key_rc,
                x: 0.0,
                y: 0.0,
            },
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn build_group_row(
        &mut self,
        scene: &mut Scene,
        group: &ChatGroup,
        unread: i32,
        last: Option<&FriendMessage>,
        last_meta: Option<&ChatMessageMeta>,
        selected: bool,
        now_ts: i64,
        tz: &TimeZone,
    ) {
        let theme = self.theme.clone();
        let look = theme.look.clone();
        let rest_bg = selected.then(|| theme.selected.clone());
        let hover_bg = if selected {
            theme.selected.clone()
        } else {
            Brush::Solid(theme.hover)
        };

        let row = scene.add_node(
            self.list_container,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(8.0),
                    top: length(7.0),
                    right: length(8.0),
                    bottom: length(7.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(1.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: rest_bg.clone(),
                border: None,
                radii: [10.0; 4],
                shadow: None,
            },
        );
        self.build_group_face(scene, row, group, 44.0);

        let right_col = scene.add_node(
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
                    left: length(11.0),
                    top: length(0.0),
                    right: length(2.0),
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

        let top_line = scene.add_node(
            right_col,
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
        let name_node = scene.add_node(
            top_line,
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
                group.name.clone(),
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.5,
                    weight: if unread > 0 { 700 } else { 600 },
                    color: look.ink,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(name_node) {
            n.handlers.transparent_to_hit = true;
        }
        if let Some(m) = last {
            let time_str = format_list_time(m.sent, now_ts, tz);
            let time_node = scene.add_node(
                top_line,
                Style {
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(1.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    time_str,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: if unread > 0 { theme.accent } else { theme.faint },
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(time_node) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let bottom_line = scene.add_node(
            right_col,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(3.0),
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
        let preview_color = if unread > 0 { look.ink } else { theme.dim };
        let sender_prefix = match last {
            None => String::new(),
            Some(m) if m.mine => "You: ".to_string(),
            Some(_) => format!(
                "{}: ",
                self.group_member_name(
                    group,
                    last_meta.and_then(|x| x.sender_key.as_deref()),
                    last_meta.and_then(|x| x.sender_name.as_deref()),
                )
            ),
        };
        if let Some(m) = last
            && let Some(ref gif_url) = m.gif
        {
            let gif_row = scene.add_node(
                bottom_line,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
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
            let thumb = GifPlayer::new(24.0, 16.0, 4.0, theme.card_strong, theme.faint)
                .with_options(false, false, false);
            thumb.set_attached(true, self.last_now_ms);
            thumb.set_visible(true, self.last_now_ms);
            thumb.set_window_active(self.hub_active, self.last_now_ms);
            let thumb_node = scene.add_node(
                gif_row,
                Style {
                    size: Size {
                        width: length(24.0),
                        height: length(16.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(thumb.clone())),
            );
            self.register_internal_player(
                thumb,
                thumb_node,
                false,
                PlayerSection::List,
                gif_url,
                48,
                1,
            );
            let lbl_node = scene.add_node(
                gif_row,
                Style {
                    margin: taffy::Rect {
                        left: length(6.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    format!("{sender_prefix}GIF"),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: preview_color,
                        max_lines: Some(1),
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(lbl_node) {
                n.handlers.transparent_to_hit = true;
            }
        } else {
            let preview_text = match last {
                None => format!("{} members · End-to-end encrypted", group.members.len()),
                Some(m) => format!("{sender_prefix}{}", m.text.replace('\n', " ")),
            };
            let pnode = scene.add_node(
                bottom_line,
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
                    preview_text,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 12.0,
                        weight: if unread > 0 { 600 } else { 400 },
                        color: preview_color,
                        max_lines: Some(1),
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(pnode) {
                n.handlers.transparent_to_hit = true;
            }
        }
        if unread > 0 {
            let badge_txt = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            let badge = scene.add_node(
                bottom_line,
                Style {
                    min_size: Size {
                        width: length(18.0),
                        height: length(18.0),
                    },
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(5.0),
                        top: length(0.0),
                        right: length(5.0),
                        bottom: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(8.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.accent)),
                    border: None,
                    radii: [9.0; 4],
                    shadow: None,
                },
            );
            let bt = scene.add_node(
                badge,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    badge_txt,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 10.5,
                        weight: 700,
                        color: theme.on_accent,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(bt) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let gid_click = group.id.clone();
        let gid_rc = group.id.clone();
        self.finish_conversation_row_handlers(
            scene,
            row,
            selected,
            rest_bg,
            hover_bg,
            ChatUiEvent::SelectGroup(gid_click),
            ChatUiEvent::GroupRightClick {
                group_id: gid_rc,
                x: 0.0,
                y: 0.0,
            },
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_conversation_row_handlers(
        &self,
        scene: &mut Scene,
        row: NodeId,
        selected: bool,
        rest_bg: Option<Brush>,
        hover_bg: Brush,
        left_event: ChatUiEvent,
        right_event_template: ChatUiEvent,
        _is_friend: bool,
    ) {
        let ev_click = Arc::clone(&self.events);
        let ev_rc = Arc::clone(&self.events);
        if let Some(n) = scene.nodes.get_mut(row) {
            n.cursor = CursorKind::Pointer;
            if !selected {
                let ev_enter = Arc::clone(&self.events);
                let ev_exit = Arc::clone(&self.events);
                let h_bg = hover_bg;
                let r_bg = rest_bg;
                n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
                    ev_enter
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SetNodeBg {
                            node: nid,
                            bg: Some(h_bg.clone()),
                        });
                }));
                n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
                    ev_exit
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SetNodeBg {
                            node: nid,
                            bg: r_bg.clone(),
                        });
                }));
            }
            n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                if ev.button == Some(PointerButton::Right) {
                    ev.handled = true;
                    let pushed = match &right_event_template {
                        ChatUiEvent::FriendRightClick { friend_key, .. } => {
                            ChatUiEvent::FriendRightClick {
                                friend_key: friend_key.clone(),
                                x: ev.x,
                                y: ev.y,
                            }
                        }
                        ChatUiEvent::GroupRightClick { group_id, .. } => {
                            ChatUiEvent::GroupRightClick {
                                group_id: group_id.clone(),
                                x: ev.x,
                                y: ev.y,
                            }
                        }
                        other => other.clone(),
                    };
                    ev_rc
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(pushed);
                }
            }));
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_click
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(left_event.clone());
            }));
        }
    }

    fn build_group_face(&self, scene: &mut Scene, parent: NodeId, group: &ChatGroup, size: f32) {
        let fill = group
            .color
            .as_deref()
            .and_then(|c| FriendProfile::clean_color(Some(c)))
            .and_then(|hex| holm_core::design::Designs::try_color(&hex))
            .map(Color32)
            .unwrap_or(self.theme.accent);
        let wrap = scene.add_node(
            parent,
            Style {
                size: Size {
                    width: length(size),
                    height: length(size),
                },
                position: Position::Relative,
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
                bg: Some(Brush::Solid(fill)),
                border: None,
                radii: [size * 0.5; 4],
                shadow: None,
            },
        );
        let ini = scene.add_node(
            circle,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                initials_of(&group.name),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: size * 0.38,
                    weight: 600,
                    color: Look::ink_on_color(fill),
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(ini) {
            n.handlers.transparent_to_hit = true;
        }
        let dot_sz = size * 0.42;
        let dot_edge = Color32(self.theme.look.current.panel | 0xFF00_0000);
        let badge = scene.add_node(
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
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(dot_edge),
                    width: 1.5,
                }),
                radii: [dot_sz * 0.5; 4],
                shadow: None,
            },
        );
        let ic = scene.add_node(
            badge,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E716}',
                size: (size * 0.21).max(8.0),
                color: self.theme.look.ink,
            },
        );
        if let Some(n) = scene.nodes.get_mut(ic) {
            n.handlers.transparent_to_hit = true;
        }
    }

    fn show_header(&mut self, scene: &mut Scene) {
        clear_children(scene, self.header_avatar);
        clear_children(scene, self.header_rank_host);

        if let Some(group) = self.selected_group.clone() {
            self.build_group_face(scene, self.header_avatar, &group, 38.0);
            scene.set_text(self.header_name, group.name.clone());
            let member_names: Vec<String> = group
                .members
                .iter()
                .map(|m| self.group_member_name(&group, Some(&m.key), Some(&m.name)))
                .collect();
            let status_line = format!(
                "{} members · {}",
                group.members.len(),
                member_names.join(", ")
            );
            scene.set_text(self.header_status, status_line);
            if let Some(n) = scene.nodes.get_mut(self.header_status)
                && let NodeKind::Text(ref mut td) = n.kind
            {
                td.style.color = self.theme.dim;
                td.cached_layout = None;
                scene.mark_dirty(self.header_status, DirtyFlags::PAINT);
            }
            scene.set_visible(self.lock_btn, true);
            self.set_lock_color(scene, self.theme.green);
            scene.set_tooltip(self.lock_btn, Some("End-to-end encrypted · Click to verify"));
            scene.set_visible(self.wave_btn, false);
            scene.set_visible(self.call_btn, false);
            scene.set_visible(self.stream_btn, false);
            scene.set_visible(self.members_btn, true);

            if let Some(n) = scene.nodes.get_mut(self.header_node) {
                let gid_rc = group.id.clone();
                let ev_rc = Arc::clone(&self.events);
                n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                    if ev.button == Some(PointerButton::Right) {
                        ev.handled = true;
                        ev_rc
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ChatUiEvent::GroupRightClick {
                                group_id: gid_rc.clone(),
                                x: ev.x,
                                y: ev.y,
                            });
                    }
                }));
            }
            return;
        }

        let Some(friend) = self.selected_friend.clone() else {
            return;
        };
        let online = self.effective_friends().is_online(&friend);
        self.build_face_with_dot(scene, self.header_avatar, &friend, 38.0, online);
        scene.set_text(self.header_name, friend.name.clone());
        let rank = DevRanks::of(Some(&friend.key));
        let theme_c = self.theme.clone();
        add_rank_badge(scene, self.header_rank_host, &theme_c, rank);

        scene.set_visible(self.lock_btn, true);
        scene.set_visible(self.wave_btn, true);
        scene.set_visible(self.call_btn, self.social.is_call_supported());
        scene.set_visible(self.stream_btn, self.stream_enabled);
        scene.set_visible(self.members_btn, false);

        let base_status = if online {
            "Active now"
        } else {
            "Offline · messages wait about 12 hours"
        };
        let mut status_line = match friend.status.as_deref() {
            Some(st) if !st.trim().is_empty() => format!("{base_status} · {}", st.trim()),
            _ => base_status.to_string(),
        };
        if self
            .effective_friends()
            .has_name_collision(Some(&friend.name), Some(&friend.key))
        {
            status_line.push_str(" · Duplicate name — check safety number");
        }
        scene.set_text(self.header_status, status_line);
        // The lock is green once the safety number was compared and marked as verified.
        let verified = self
            .effective_friends()
            .find(&friend.key)
            .is_some_and(|stored| self.effective_friends().is_safety_number_verified(&stored));
        self.set_lock_color(scene, if verified { self.theme.green } else { self.theme.dim });
        scene.set_tooltip(
            self.lock_btn,
            Some(if verified {
                "End-to-end encrypted · Safety number verified"
            } else {
                "End-to-end encrypted · Click to verify safety number"
            }),
        );
        for (button, template) in [
            (self.wave_btn, "Wave at {0}"),
            (self.call_btn, "Video call with {0}"),
            (self.stream_btn, "Share your screen with {0}"),
        ] {
            let tip = crate::l10n::L10n::format_str(template, &[&friend.name]);
            scene.set_tooltip(button, Some(&tip));
        }
        if let Some(n) = scene.nodes.get_mut(self.header_status)
            && let NodeKind::Text(ref mut td) = n.kind
        {
            td.style.color = if online {
                self.theme.green
            } else {
                self.theme.dim
            };
            td.cached_layout = None;
            scene.mark_dirty(self.header_status, DirtyFlags::PAINT);
        }

        if let Some(n) = scene.nodes.get_mut(self.header_node) {
            let key_rc = friend.key.clone();
            let ev_rc = Arc::clone(&self.events);
            n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                if ev.button == Some(PointerButton::Right) {
                    ev.handled = true;
                    ev_rc
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::FriendRightClick {
                            friend_key: key_rc.clone(),
                            x: ev.x,
                            y: ev.y,
                        });
                }
            }));
        }
    }

    fn set_lock_color(&self, scene: &mut Scene, color: Color32) {
        let Some(icon) = scene
            .nodes
            .get(self.lock_btn)
            .and_then(|n| n.children.first().copied())
        else {
            return;
        };
        if let Some(n) = scene.nodes.get_mut(icon)
            && let NodeKind::Icon { color: ref mut current, .. } = n.kind
        {
            *current = color;
            scene.mark_dirty(icon, DirtyFlags::PAINT);
        }
    }

    fn build_face_with_dot(
        &mut self,
        scene: &mut Scene,
        host: NodeId,
        friend: &Friend,
        size: f32,
        online: bool,
    ) {
        let wrap = scene.add_node(
            host,
            Style {
                size: Size {
                    width: length(size),
                    height: length(size),
                },
                position: Position::Relative,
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
        self.build_face(scene, wrap, friend, size);

        if online {
            let dot_size = size * 0.3;
            let border_w = (size / 22.0).max(2.0);
            let dot_edge = Color32(self.theme.look.current.panel | 0xFF00_0000);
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
                        width: length(dot_size),
                        height: length(dot_size),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(self.theme.green)),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(dot_edge),
                        width: border_w,
                    }),
                    radii: [dot_size * 0.5; 4],
                    shadow: None,
                },
            );
        }
    }

    fn build_face(&mut self, scene: &mut Scene, parent: NodeId, friend: &Friend, size: f32) {
        let fill = avatar_color(&friend.name, friend.color.as_deref());
        let rank_border = rank_border_style(&self.theme, DevRanks::of(Some(&friend.key)), size);
        let picture = friend.picture.as_deref().filter(|p| !p.is_empty());
        let cached_tex = picture.and_then(|b64| self.avatar_textures.get(b64).copied());
        // Decoded only once per picture, through the bounded header-first path.
        let decoded = match picture {
            Some(b64) if cached_tex.is_none() && !self.bad_avatars.contains(b64) => {
                let img = ImageSecurity::avatar(Some(b64));
                if img.is_none() {
                    self.bad_avatars.insert(b64.to_string());
                }
                img.map(|img| (b64.to_string(), img))
            }
            _ => None,
        };

        let face = scene.add_node(
            parent,
            Style {
                size: Size {
                    width: length(size),
                    height: length(size),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                position: Position::Relative,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(if cached_tex.is_some() {
                    Color32::TRANSPARENT
                } else {
                    fill
                })),
                border: rank_border,
                radii: [size * 0.5; 4],
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(face) {
            n.clip_to_bounds = true;
            n.handlers.transparent_to_hit = true;
        }

        let initials_node = scene.add_node(
            face,
            Style {
                display: if cached_tex.is_some() {
                    Display::None
                } else {
                    Display::Flex
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                initials_of(&friend.name),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: size * 0.38,
                    weight: 600,
                    color: Look::ink_on_color(fill),
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(initials_node) {
            n.handlers.transparent_to_hit = true;
        }

        let image_node = scene.add_node(
            face,
            Style {
                position: Position::Absolute,
                inset: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                size: Size {
                    width: length(size),
                    height: length(size),
                },
                display: if cached_tex.is_some() {
                    Display::Flex
                } else {
                    Display::None
                },
                ..Default::default()
            },
            NodeKind::Image(ImageNodeData {
                texture: cached_tex.unwrap_or(TextureId(0)),
                intrinsic_size: [size, size],
                uv: Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [size * 0.5; 4],
            }),
        );
        if let Some(n) = scene.nodes.get_mut(image_node) {
            n.handlers.transparent_to_hit = true;
        }

        if let Some((cache_key, img)) = decoded {
            self.pending_avatars.push(PendingAvatarUpload {
                face_node: face,
                initials_node,
                image_node,
                cache_key,
                width: img.width,
                height: img.height,
                rgba_premul: img.rgba_premul,
            });
        }
    }

    fn show_messages(&mut self, scene: &mut Scene, scroll_to_end: bool) {
        self.retire_section_players(PlayerSection::Messages);
        clear_children(scene, self.messages_container);

        let Some(conv_key) = self.conversation_key() else {
            return;
        };
        let friend_opt = self.selected_friend.clone();
        let group_opt = self.selected_group.clone();

        let (messages, metas): (Vec<FriendMessage>, Vec<Option<ChatMessageMeta>>) = {
            let chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            let msgs = chats.with(&conv_key).to_vec();
            let metas = msgs
                .iter()
                .map(|m| chats.message_meta(&conv_key, &m.id).cloned())
                .collect();
            (msgs, metas)
        };

        if messages.is_empty() {
            if let Some(ref group) = group_opt {
                self.build_group_welcome(scene, group, false);
            } else if let Some(ref friend) = friend_opt {
                self.build_welcome(scene, friend, false);
            }
            if scroll_to_end {
                self.pending_scroll_to_end = true;
            }
            return;
        }

        let first = messages.len().saturating_sub(self.shown_count);
        if first > 0 {
            let earlier_wrap = scene.add_node(
                self.messages_container,
                Style {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(14.0),
                        right: length(0.0),
                        bottom: length(4.0),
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
            let ev_earlier = Arc::clone(&self.events);
            make_chip(
                scene,
                earlier_wrap,
                &self.theme,
                "Show earlier messages",
                taffy::Rect::zero(),
                &self.events,
                Arc::new(move || {
                    ev_earlier
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::ShowEarlier);
                }),
            );
        } else if let Some(ref group) = group_opt {
            self.build_group_welcome(scene, group, true);
        } else if let Some(ref friend) = friend_opt {
            self.build_welcome(scene, friend, true);
        }

        let now_ts = self.current_ts();
        let tz = TimeZone::system();

        for i in first..messages.len() {
            let msg = &messages[i];
            let meta = metas[i].as_ref();
            let prev = if i > first {
                Some((&messages[i - 1], metas[i - 1].as_ref()))
            } else {
                None
            };
            let next = messages
                .get(i + 1)
                .map(|m| (m, metas.get(i + 1).and_then(|x| x.as_ref())));

            let new_time = match prev {
                None => true,
                Some((p, _)) => {
                    msg.sent.saturating_sub(p.sent) >= TIME_GAP_SECONDS
                        || zoned_local(p.sent, &tz).date() != zoned_local(msg.sent, &tz).date()
                }
            };
            if new_time {
                let header_txt = format_time_header(msg.sent, now_ts, &tz);
                scene.add_node(
                    self.messages_container,
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: auto(),
                        },
                        margin: taffy::Rect {
                            left: length(0.0),
                            top: length(14.0),
                            right: length(0.0),
                            bottom: length(6.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        header_txt,
                        TextStyle {
                            font_family: self.theme.look.font_key().to_string(),
                            font_size: 11.0,
                            weight: 600,
                            color: self.theme.faint,
                            align: TextAlign::Center,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }

            let joins_prev = !new_time
                && prev.is_some_and(|(p, pm)| messages_group_together_with_meta(p, pm, msg, meta));
            let next_new_time = next.is_some_and(|(n, _)| {
                n.sent.saturating_sub(msg.sent) >= TIME_GAP_SECONDS
                    || zoned_local(msg.sent, &tz).date() != zoned_local(n.sent, &tz).date()
            });
            let joins_next = !next_new_time
                && next.is_some_and(|(n, nm)| messages_group_together_with_meta(msg, meta, n, nm));
            let last_of_mine = msg.mine && next.is_none();

            self.build_bubble_row(
                scene,
                friend_opt.as_ref(),
                group_opt.as_ref(),
                msg,
                meta,
                joins_prev,
                joins_next,
                last_of_mine,
            );
        }

        if scroll_to_end {
            if let Some(n) = scene.nodes.get_mut(self.messages_scroll)
                && let NodeKind::ScrollView(ref mut sv) = n.kind
            {
                sv.offset_y = 1_000_000.0;
            }
            self.pending_scroll_to_end = true;
        }
    }

    fn build_welcome(&mut self, scene: &mut Scene, friend: &Friend, small: bool) {
        let top = if small { 18.0 } else { 40.0 };
        let bottom = if small { 10.0 } else { 0.0 };
        let face_size = if small { 56.0 } else { 84.0 };
        let name_size = if small { 15.0 } else { 18.0 };

        let wrap = scene.add_node(
            self.messages_container,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(20.0),
                    top: length(top),
                    right: length(20.0),
                    bottom: length(bottom),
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

        let face_host = scene.add_node(
            wrap,
            Style {
                size: Size {
                    width: length(face_size),
                    height: length(face_size),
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
        self.build_face(scene, face_host, friend, face_size);

        scene.add_node(
            wrap,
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
                friend.name.clone(),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: name_size,
                    weight: 600,
                    color: self.theme.look.ink,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
        let e2e_row = scene.add_node(
            wrap,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(5.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                max_size: Size {
                    width: length(360.0),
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
            e2e_row,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E72E}',
                size: 11.0,
                color: self.theme.green,
            },
        );
        scene.add_node(
            e2e_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "Messages are sealed so only the two of you can read them.",
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 11.5,
                    color: self.theme.faint,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );

        if !small {
            let ev_hi = Arc::clone(&self.events);
            make_chip(
                scene,
                wrap,
                &self.theme,
                "Say hi 👋",
                taffy::Rect {
                    left: length(0.0),
                    top: length(16.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                &self.events,
                Arc::new(move || {
                    ev_hi
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SayHi);
                }),
            );
        }
    }

    fn build_group_welcome(&mut self, scene: &mut Scene, group: &ChatGroup, small: bool) {
        let top = if small { 18.0 } else { 40.0 };
        let bottom = if small { 10.0 } else { 0.0 };
        let face_size = if small { 56.0 } else { 84.0 };
        let name_size = if small { 15.0 } else { 18.0 };

        let wrap = scene.add_node(
            self.messages_container,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(20.0),
                    top: length(top),
                    right: length(20.0),
                    bottom: length(bottom),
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
        self.build_group_face(scene, wrap, group, face_size);
        scene.add_node(
            wrap,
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
                group.name.clone(),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: name_size,
                    weight: 600,
                    color: self.theme.look.ink,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
        let e2e_row = scene.add_node(
            wrap,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                gap: Size {
                    width: length(5.0),
                    height: length(0.0),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(4.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                max_size: Size {
                    width: length(360.0),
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
            e2e_row,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E72E}',
                size: 11.0,
                color: self.theme.green,
            },
        );
        scene.add_node(
            e2e_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                format!(
                    "End-to-end encrypted group · {} members",
                    group.members.len()
                ),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 11.5,
                    color: self.theme.faint,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn build_bubble_row(
        &mut self,
        scene: &mut Scene,
        friend: Option<&Friend>,
        group: Option<&ChatGroup>,
        msg: &FriendMessage,
        meta: Option<&ChatMessageMeta>,
        joins_prev: bool,
        joins_next: bool,
        last_of_mine: bool,
    ) {
        let theme = self.theme.clone();
        let look = theme.look.clone();
        let is_gif = msg.gif.is_some();
        let is_big = !is_gif && is_big_emoji(&msg.text);
        let can_edit = msg.mine && !is_gif && msg.state == ChatState::Sent;
        let is_edited = meta.is_some_and(|m| m.edited);
        let (pill_emojis, pill_count) = reaction_pill_from_meta(msg, meta);
        let has_pill = !pill_emojis.is_empty();

        let outer = scene.add_node(
            self.messages_container,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: if msg.mine {
                    AlignItems::FLEX_END
                } else {
                    AlignItems::FLEX_START
                },
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(if joins_prev { 2.0 } else { 8.0 }),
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

        if let Some(grp) = group
            && !msg.mine
            && !joins_prev
        {
            let sender_display = self.group_member_name(
                grp,
                meta.and_then(|m| m.sender_key.as_deref()),
                meta.and_then(|m| m.sender_name.as_deref()),
            );
            scene.add_node(
                outer,
                Style {
                    margin: taffy::Rect {
                        left: length(38.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(2.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    sender_display,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        weight: 600,
                        color: theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        let row = scene.add_node(
            outer,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FLEX_END,
                justify_content: if msg.mine {
                    JustifyContent::FLEX_END
                } else {
                    JustifyContent::FLEX_START
                },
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

        if !msg.mine {
            let avatar_slot = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: length(28.0),
                        height: length(28.0),
                    },
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(8.0),
                        bottom: length(if has_pill { 14.0 } else { 0.0 }),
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
            if !joins_next {
                if let Some(grp) = group {
                    let sname = self.group_member_name(
                        grp,
                        meta.and_then(|m| m.sender_key.as_deref()),
                        meta.and_then(|m| m.sender_name.as_deref()),
                    );
                    // A member who is a friend shows the face we know them by.
                    let known = meta
                        .and_then(|m| m.sender_key.as_deref())
                        .and_then(|k| self.effective_friends().find(k));
                    let face = known.unwrap_or_else(|| Friend {
                        key: meta.and_then(|m| m.sender_key.clone()).unwrap_or_default(),
                        name: sname,
                        color: Some(format!("#{:06X}", self.theme.accent.0 & 0x00FF_FFFF)),
                        ..Default::default()
                    });
                    self.build_face(scene, avatar_slot, &face, 28.0);
                } else if let Some(fr) = friend {
                    self.build_face(scene, avatar_slot, fr, 28.0);
                }
            }
        }

        let make_hover_actions = |sc: &mut Scene, msg_id: String, ev_q: Arc<Mutex<VecDeque<ChatUiEvent>>>| {
            let bar = sc.add_node(
                row,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    gap: Size {
                        width: length(4.0),
                        height: length(0.0),
                    },
                    margin: taffy::Rect {
                        left: length(6.0),
                        top: length(0.0),
                        right: length(6.0),
                        bottom: length(if has_pill { 14.0 } else { 2.0 }),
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
            sc.set_transform(
                bar,
                NodeTransform {
                    opacity: 0.0,
                    ..Default::default()
                },
            );
            let btn = sc.add_node(
                bar,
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
                    bg: Some(theme.card.clone()),
                    border: None,
                    radii: [13.0; 4],
                    shadow: None,
                },
            );
            let ic = sc.add_node(
                btn,
                Style::default(),
                NodeKind::Icon {
                    codepoint: '\u{E76E}',
                    size: 13.0,
                    color: theme.dim,
                },
            );
            if let Some(n) = sc.nodes.get_mut(ic) {
                n.handlers.transparent_to_hit = true;
            }
            if let Some(n) = sc.nodes.get_mut(btn) {
                n.cursor = CursorKind::Pointer;
                n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                    ev.handled = true;
                }));
                let ev_r = Arc::clone(&ev_q);
                let id_r = msg_id.clone();
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_r.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::HoverReactClick {
                            msg_id: id_r.clone(),
                            x: ev.x,
                            y: ev.y,
                        });
                }));
            }
            if can_edit {
                let edit_btn = sc.add_node(
                    bar,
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
                        bg: Some(theme.card.clone()),
                        border: None,
                        radii: [13.0; 4],
                        shadow: None,
                    },
                );
                let eic = sc.add_node(
                    edit_btn,
                    Style::default(),
                    NodeKind::Icon {
                        codepoint: '\u{EDC6}',
                        size: 12.0,
                        color: theme.dim,
                    },
                );
                if let Some(n) = sc.nodes.get_mut(eic) {
                    n.handlers.transparent_to_hit = true;
                }
                if let Some(n) = sc.nodes.get_mut(edit_btn) {
                    n.cursor = CursorKind::Pointer;
                    n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                        ev.handled = true;
                    }));
                    n.handlers.on_click = Some(Arc::new(move |_, ev| {
                        ev.handled = true;
                        ev_q.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ChatUiEvent::BeginEdit(msg_id.clone()));
                    }));
                }
            }
            bar
        };

        let mut hover_btn_id = None;
        if msg.mine {
            hover_btn_id = Some(make_hover_actions(scene, msg.id.clone(), Arc::clone(&self.events)));
        }

        let body_col = scene.add_node(
            row,
            Style {
                flex_direction: FlexDirection::Column,
                align_items: if msg.mine {
                    AlignItems::FLEX_END
                } else {
                    AlignItems::FLEX_START
                },
                max_size: Size {
                    width: length(BUBBLE_MAX_WIDTH),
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

        let radii = bubble_corner_radii(msg.mine, joins_prev, joins_next);
        let bubble_bg = if is_gif || is_big {
            None
        } else if msg.mine {
            Some(Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [1.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color32(0xFF2E_7BFF),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color32(0xFF7B_4DFF),
                    },
                ],
            })
        } else {
            Some(Brush::Solid(theme.card_strong))
        };

        let pad_h = if is_gif || is_big { 0.0 } else { 13.0 };
        let pad_t = if is_gif || is_big { 0.0 } else { 8.0 };
        let pad_b = if is_gif || is_big { 0.0 } else { 9.0 };

        let bubble = scene.add_node(
            body_col,
            Style {
                max_size: Size {
                    width: length(BUBBLE_MAX_WIDTH),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(pad_h),
                    top: length(pad_t),
                    right: length(pad_h),
                    bottom: length(pad_b),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: bubble_bg,
                border: None,
                radii,
                shadow: None,
            },
        );
        if let Some(n) = scene.nodes.get_mut(bubble) {
            n.clip_to_bounds = is_gif;
            if msg.state == ChatState::Sending {
                n.transform = NodeTransform {
                    opacity: 0.6,
                    ..Default::default()
                };
            }
            let msg_id_click = msg.id.clone();
            let msg_id_rc = msg.id.clone();
            let ev_click = Arc::clone(&self.events);
            let ev_rc = Arc::clone(&self.events);
            n.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
                if ev.button == Some(PointerButton::Right) {
                    ev.handled = true;
                    ev_rc
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::BubbleRightClick {
                            msg_id: msg_id_rc.clone(),
                            x: ev.x,
                            y: ev.y,
                        });
                }
            }));
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_click
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::BubbleLeftClick(msg_id_click.clone()));
            }));
        }

        if let Some(ref gif_url) = msg.gif {
            let animate = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .animations;
            let player = GifPlayer::new(220.0, 160.0, 0.0, theme.card_strong, theme.faint)
                .with_options(animate, true, false);
            player.set_attached(true, self.last_now_ms);
            player.set_visible(true, self.last_now_ms);
            player.set_window_active(self.hub_active, self.last_now_ms);
            let gif_node = scene.add_node(
                bubble,
                Style::default(),
                NodeKind::Custom(Box::new(player.clone())),
            );
            if let Some(n) = scene.nodes.get_mut(gif_node) {
                n.handlers.transparent_to_hit = true;
            }
            self.register_internal_player(
                player,
                gif_node,
                true,
                PlayerSection::Messages,
                gif_url,
                320,
                120,
            );
        } else if is_big {
            let txt = scene.add_node(
                bubble,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    msg.text.trim().to_string(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 40.0,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(txt) {
                n.handlers.transparent_to_hit = true;
            }
        } else {
            let fg = if msg.mine { Color32::WHITE } else { look.ink };
            let txt = scene.add_node(
                bubble,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    msg.text.clone(),
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.5,
                        color: fg,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(txt) {
                n.handlers.transparent_to_hit = true;
            }
        }

        if has_pill {
            let panel_border = if look.current.is_dark() {
                Color32(0xFF18_181A)
            } else {
                Color32(look.current.panel | 0xFF00_0000)
            };
            let pill = scene.add_node(
                body_col,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    padding: taffy::Rect {
                        left: length(5.0),
                        top: length(1.0),
                        right: length(6.0),
                        bottom: length(2.0),
                    },
                    margin: taffy::Rect {
                        left: length(if msg.mine { 0.0 } else { 10.0 }),
                        top: length(-8.0),
                        right: length(if msg.mine { 10.0 } else { 0.0 }),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: Some(Brush::Solid(theme.card_strong)),
                    border: Some(BorderStyle {
                        brush: Brush::Solid(panel_border),
                        width: 2.0,
                    }),
                    radii: [11.0; 4],
                    shadow: None,
                },
            );
            let emoji_str = pill_emojis.join("");
            let et = scene.add_node(
                pill,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    emoji_str,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 13.0,
                        color: look.ink,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(et) {
                n.handlers.transparent_to_hit = true;
            }
            if pill_count > 1 {
                let ct = scene.add_node(
                    pill,
                    Style {
                        margin: taffy::Rect {
                            left: length(3.0),
                            top: length(0.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        pill_count.to_string(),
                        TextStyle {
                            font_family: look.font_key().to_string(),
                            font_size: 11.0,
                            color: theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
                if let Some(n) = scene.nodes.get_mut(ct) {
                    n.handlers.transparent_to_hit = true;
                }
            }
            let tip = self.reaction_tooltip(friend, group, msg, meta);
            scene.set_tooltip(pill, Some(&tip));
            if msg.my_reaction.is_some()
                && let Some(n) = scene.nodes.get_mut(pill)
            {
                n.cursor = CursorKind::Pointer;
                let msg_id_pill = msg.id.clone();
                let ev_pill = Arc::clone(&self.events);
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_pill
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::ReactionPillClick(msg_id_pill.clone()));
                }));
            }
        }

        if !msg.mine {
            hover_btn_id = Some(make_hover_actions(scene, msg.id.clone(), Arc::clone(&self.events)));
        }

        // Row hover toggles hover action bar visibility
        if let Some(hbtn) = hover_btn_id
            && let Some(n) = scene.nodes.get_mut(row)
        {
            let ev_enter = Arc::clone(&self.events);
            let ev_exit = Arc::clone(&self.events);
            n.handlers.on_pointer_enter = Some(Arc::new(move |_| {
                ev_enter
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SetNodeTransform {
                        node: hbtn,
                        transform: NodeTransform {
                            opacity: 1.0,
                            ..Default::default()
                        },
                    });
            }));
            n.handlers.on_pointer_exit = Some(Arc::new(move |_| {
                ev_exit
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SetNodeTransform {
                        node: hbtn,
                        transform: NodeTransform {
                            opacity: 0.0,
                            ..Default::default()
                        },
                    });
            }));
        }

        // Delivery & edit status footer (`Failed`, `Sending…`, `Edited · Sent`, `Edited`, or `Sent`)
        if msg.mine && msg.state == ChatState::Failed {
            let retry_node = scene.add_node(
                outer,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(3.0),
                        right: length(6.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Not sent · Click to try again",
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 11.0,
                        color: theme.red,
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(retry_node) {
                n.cursor = CursorKind::Pointer;
                let msg_id_retry = msg.id.clone();
                let ev_retry = Arc::clone(&self.events);
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_retry
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::RetryMessage(msg_id_retry.clone()));
                }));
            }
        } else if (msg.mine && (msg.state == ChatState::Sending || last_of_mine)) || is_edited {
            let state_label = if msg.mine && msg.state == ChatState::Sending {
                "Sending…"
            } else if is_edited && last_of_mine {
                "Edited · Sent"
            } else if is_edited {
                "Edited"
            } else {
                "Sent"
            };
            scene.add_node(
                outer,
                Style {
                    margin: if msg.mine {
                        taffy::Rect {
                            left: length(0.0),
                            top: length(3.0),
                            right: length(6.0),
                            bottom: length(0.0),
                        }
                    } else {
                        taffy::Rect {
                            left: length(38.0),
                            top: length(3.0),
                            right: length(0.0),
                            bottom: length(0.0),
                        }
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    state_label,
                    TextStyle {
                        font_family: look.font_key().to_string(),
                        font_size: 10.5,
                        color: theme.faint,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
    }

    fn begin_edit(&mut self, scene: &mut Scene, msg: &FriendMessage) {
        if !msg.mine || msg.gif.is_some() || msg.state != ChatState::Sent {
            return;
        }
        self.editing_msg_id = Some(msg.id.clone());
        self.editing_active.store(true, Ordering::Release);
        scene.set_text(self.edit_preview_label, msg.text.replace('\n', " "));
        scene.set_visible(self.edit_bar, true);
        self.composer_text = msg.text.clone();
        self.set_composer_input_text(scene, &msg.text);
        scene.set_focus(Some(self.composer_input));
    }

    fn cancel_edit(&mut self, scene: &mut Scene) {
        if self.editing_msg_id.take().is_none() {
            self.editing_active.store(false, Ordering::Release);
            return;
        }
        self.editing_active.store(false, Ordering::Release);
        scene.set_visible(self.edit_bar, false);
        scene.set_text(self.edit_preview_label, "");
        self.composer_text.clear();
        self.set_composer_input_text(scene, "");
    }

    fn react_active(&self, message_id: &str, emoji: Option<&str>) {
        if let Some(ref group) = self.selected_group {
            self.social.react_group(group, message_id, emoji);
        } else if let Some(ref friend) = self.selected_friend {
            self.react_to(friend, message_id, emoji);
        }
    }

    // -----------------------------------------------------------------------
    // Composer, Messaging, Reactions, Wave & Friend Removal
    // -----------------------------------------------------------------------

    fn set_composer_input_text(&mut self, scene: &mut Scene, text: &str) {
        if let Some(n) = scene.nodes.get_mut(self.composer_input)
            && let NodeKind::TextInput(ref mut ti) = n.kind
        {
            ti.text = text.to_string();
            ti.caret_index = ti.text.len();
            ti.selection_anchor = None;
            ti.cached_layout = None;
            scene.mark_dirty(self.composer_input, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
        }
        self.update_composer_chrome(scene);
    }

    fn update_composer_chrome(&self, scene: &mut Scene) {
        let trimmed = self.composer_text.trim();
        let non_empty = !trimmed.is_empty();
        if self.editing_msg_id.is_some() {
            let fits = non_empty && trimmed.len() <= ChatText::MAX_BYTES;
            scene.set_transform(
                self.send_btn,
                NodeTransform {
                    opacity: if fits { 1.0 } else { 0.35 },
                    ..Default::default()
                },
            );
            if let Some(n) = scene.nodes.get_mut(self.counter_label)
                && let NodeKind::Text(ref mut td) = n.kind
            {
                td.style.color = if fits { self.theme.faint } else { self.theme.red };
                td.cached_layout = None;
            }
            if non_empty && !fits {
                scene.set_text(self.counter_label, "Too long");
                scene.set_visible(self.counter_label, true);
            } else {
                scene.set_text(self.counter_label, "");
                scene.set_visible(self.counter_label, false);
            }
            return;
        }
        if let Some(n) = scene.nodes.get_mut(self.counter_label)
            && let NodeKind::Text(ref mut td) = n.kind
        {
            td.style.color = self.theme.faint;
            td.cached_layout = None;
        }
        scene.set_transform(
            self.send_btn,
            NodeTransform {
                opacity: if non_empty { 1.0 } else { 0.35 },
                ..Default::default()
            },
        );
        let parts = if non_empty {
            ChatText::split(&self.composer_text).len()
        } else {
            0
        };
        if parts > 1 {
            scene.set_text(self.counter_label, format!("{parts} messages"));
            scene.set_visible(self.counter_label, true);
        } else {
            scene.set_text(self.counter_label, "");
            scene.set_visible(self.counter_label, false);
        }
    }

    pub fn send_input(&mut self, scene: &mut Scene) {
        let raw = scene
            .nodes
            .get(self.composer_input)
            .and_then(|n| match &n.kind {
                NodeKind::TextInput(ti) => Some(ti.text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| self.composer_text.clone());

        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }

        if let Some(edit_id) = self.editing_msg_id.clone() {
            let Some(clean) = ChatText::clean(Some(&raw)) else {
                return;
            };
            if let Some(group) = self.selected_group.clone() {
                self.social.edit_group_chat(&group, &edit_id, &clean);
            } else if let Some(friend) = self.selected_friend.clone() {
                self.social.edit_chat(&friend, &edit_id, &clean);
            }
            self.cancel_edit(scene);
            self.show_list(scene);
            self.show_messages(scene, false);
            return;
        }

        if let Some(group) = self.selected_group.clone() {
            self.composer_text.clear();
            self.set_composer_input_text(scene, "");
            self.social.send_group(&group, trimmed);
            self.show_list(scene);
            self.show_messages(scene, true);
            return;
        }

        let Some(friend) = self.selected_friend.clone() else {
            return;
        };

        self.composer_text.clear();
        self.set_composer_input_text(scene, "");

        self.send_chat(&friend, trimmed);
        self.show_list(scene);
        self.show_messages(scene, true);
    }

    /// Sends text or a typed GIPHY/Tenor URL (`NotchWindow.Hub.cs:363-376`).
    pub fn send_chat(&self, friend: &Friend, text: &str) {
        if let Some(gif_url) = from_typed_gif_url(Some(text)) {
            self.send_gif(friend, &gif_url);
            return;
        }
        let now = self.current_ts();
        let parts = ChatText::split(text);
        if parts.is_empty() {
            return;
        }
        for part in parts {
            let msg = FriendMessage {
                id: new_guid_n(),
                mine: true,
                text: part,
                sent: now,
                state: ChatState::Sending,
                my_reaction: None,
                their_reaction: None,
                gif: None,
            };
            {
                let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
                chats.add(&friend.key, msg.clone(), false);
            }
            self.spawn_deliver_chat(friend.clone(), msg);
            let mut ach = self
                .social
                .achievements
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let _ = ach.add(AchievementBook::MESSAGES, 1);
        }
    }

    /// Sends a validated GIF URL and remembers it in `settings.recent_gifs` (`NotchWindow.Hub.cs:378-393`).
    pub fn send_gif(&self, friend: &Friend, url: &str) {
        let Some(clean) = clean_gif_url(Some(url)) else {
            return;
        };
        let msg = FriendMessage {
            id: new_guid_n(),
            mine: true,
            text: clean.clone(),
            sent: self.current_ts(),
            state: ChatState::Sending,
            my_reaction: None,
            their_reaction: None,
            gif: Some(clean.clone()),
        };
        {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.add(&friend.key, msg.clone(), false);
        }
        {
            let mut settings = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if remember_gif_in_settings(&mut settings, &clean) {
                settings.save();
            }
        }
        self.social.push_command(SocialCommand::SettingsMutated);
        self.spawn_deliver_chat(friend.clone(), msg);
        let mut ach = self
            .social
            .achievements
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = ach.add(AchievementBook::MESSAGES, 1);
    }

    /// Retries a `Failed` message (`NotchWindow.Hub.cs:395-399`).
    pub fn retry_chat(&self, friend: &Friend, message_id: &str) {
        let msg = {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.set_state(&friend.key, message_id, ChatState::Sending);
            chats.find(&friend.key, message_id).cloned()
        };
        if let Some(msg) = msg {
            self.spawn_deliver_chat(friend.clone(), msg);
        }
    }

    fn spawn_deliver_chat(&self, friend: Friend, msg: FriendMessage) {
        let friends = self.effective_friends().clone();
        let chats = Arc::clone(&self.social.chats);
        let events = Arc::clone(&self.events);
        let dispatcher = Arc::clone(&self.social.dispatcher);
        let timeout_ms = self.send_timeout_ms;

        let friend_key = friend.key.clone();
        let msg_id = msg.id.clone();

        let fut = async move {
            let cancel = CancelToken::new();
            let res = tokio::time::timeout(
                Duration::from_millis(timeout_ms),
                friends.send_chat_async(
                    &friend,
                    &msg.id,
                    &msg.text,
                    msg.sent,
                    msg.gif.as_deref(),
                    &cancel,
                ),
            )
            .await;
            let next_state = match res {
                Ok(Ok(())) => ChatState::Sent,
                _ => {
                    cancel.cancel();
                    ChatState::Failed
                }
            };
            {
                let mut store = chats.lock().unwrap_or_else(|e| e.into_inner());
                store.set_state(&friend.key, &msg.id, next_state);
            }
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::DeliveryUpdated);
            dispatcher.post(Box::new(|| {}));
        };

        if let Some(ref rt) = self.social.runtime_handle {
            rt.spawn(fut);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(fut);
        } else {
            let mut store = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            store.set_state(&friend_key, &msg_id, ChatState::Failed);
        }
    }

    /// Updates local reaction immediately and delivers via 2 attempts (`NotchWindow.Hub.cs:321-344`).
    pub fn react_to(&self, friend: &Friend, message_id: &str, emoji: Option<&str>) {
        let clean = ChatReaction::clean(emoji);
        {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.set_reaction(&friend.key, message_id, true, clean.as_deref());
        }
        let friends = self.effective_friends().clone();
        let friend = friend.clone();
        let msg_id = message_id.to_string();
        let timeout_ms = self.send_timeout_ms;
        let retry_delay_ms = self.reaction_retry_delay_ms;

        let fut = async move {
            for attempt in 0..2 {
                let cancel = CancelToken::new();
                let res = tokio::time::timeout(
                    Duration::from_millis(timeout_ms),
                    friends.send_reaction_async(&friend, &msg_id, clean.as_deref(), &cancel),
                )
                .await;
                if matches!(res, Ok(Ok(()))) {
                    return;
                }
                cancel.cancel();
                if attempt == 0 && retry_delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(retry_delay_ms)).await;
                }
            }
        };

        if let Some(ref rt) = self.social.runtime_handle {
            rt.spawn(fut);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(fut);
        }
    }

    pub fn wave_at(&self, friend: &Friend) -> WaveOutcome {
        let _guard = self.social.runtime_handle.as_ref().map(|h| h.enter());
        if self.effective_friends().wave(friend) {
            let mut ach = self
                .social
                .achievements
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let _ = ach.add(AchievementBook::WAVES, 1);
            WaveOutcome::Sent
        } else {
            let wait = self.effective_friends().wave_wait(friend);
            let secs = wait.as_secs().max(1);
            self.social.push_command(SocialCommand::ShowPeek {
                glyph: Some("\u{1F44B}".to_string()),
                title: "Easy there".to_string(),
                subtitle: format!("Wait {secs}s before waving at {} again", friend.name),
                duration_s: 2.5,
            });
            WaveOutcome::CooldownSeconds(secs)
        }
    }

    pub fn send_files(&mut self, friend: &Friend, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        // The Beam task card says what happens next (C# SendChatFiles shows no peek).
        self.sent_files_log
            .push((friend.key.clone(), paths.to_vec()));
    }

    /// Removes the friend, forgets the conversation and drops everything their key sends from now on
    /// (`NotchWindow.Hub.BlockFriendFromChat`).
    pub fn block_friend(&mut self, scene: &mut Scene, friend: &Friend) {
        self.effective_friends().block_friend(friend);
        {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.forget(&friend.key);
        }
        // UI settings take the new block list before their next save, or it would be lost.
        self.social.push_command(SocialCommand::SettingsMutated);
        self.refresh_friends(scene, None);
    }

    pub fn remove_friend(&mut self, scene: &mut Scene, friend: &Friend) {
        {
            let mut chats = self.social.chats.lock().unwrap_or_else(|e| e.into_inner());
            chats.forget(&friend.key);
        }
        let friends = self.effective_friends().clone();
        let friend_owned = friend.clone();
        let events = Arc::clone(&self.events);
        let dispatcher = Arc::clone(&self.social.dispatcher);

        let fut = async move {
            let notified = friends.remove_async(&friend_owned).await;
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::RemoveFriendFinished {
                    name: friend_owned.name,
                    notified,
                });
            dispatcher.post(Box::new(|| {}));
        };

        if let Some(ref rt) = self.social.runtime_handle {
            rt.spawn(fut);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(fut);
        } else {
            // Synchronous fallback when no runtime handle is attached
            {
                let mut s = self
                    .social
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                s.friends.retain(|f| f.key != friend.key);
                s.save();
            }
            self.refresh_friends(scene, None);
        }
    }

    // -----------------------------------------------------------------------
    // Quick Reactions Persistence
    // -----------------------------------------------------------------------

    fn current_quick_reactions(&self) -> Vec<String> {
        let s = self
            .social
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        ChatReaction::quick(Some(&s.quick_reactions))
    }

    pub fn set_quick_reaction_slot(&self, slot: usize, emoji: &str) {
        let Some(clean) = ChatReaction::clean(Some(emoji)) else {
            return;
        };
        let mut quick = self.current_quick_reactions();
        if slot >= quick.len() {
            return;
        }
        if let Some(existing) = quick.iter().position(|e| e == &clean)
            && existing != slot
        {
            quick[existing] = quick[slot].clone();
        }
        quick[slot] = clean;
        {
            let mut s = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            s.quick_reactions = quick;
            s.save();
        }
        self.social.push_command(SocialCommand::SettingsMutated);
    }

    pub fn reset_quick_reactions(&self) {
        {
            let mut s = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            s.quick_reactions = ChatReaction::DEFAULTS
                .iter()
                .map(|s| (*s).to_string())
                .collect();
            s.save();
        }
        self.social.push_command(SocialCommand::SettingsMutated);
    }

    // -----------------------------------------------------------------------
    // Overlays (`ChatExtras`: Reaction Bar, 64-Emoji Picker, GIPHY Picker, Menus, Confirm)
    // -----------------------------------------------------------------------

    fn window_to_overlay_local(
        &self,
        scene: &Scene,
        wx: f32,
        wy: f32,
        flyout_w: f32,
        flyout_h: f32,
    ) -> (f32, f32) {
        let root_wr = scene
            .nodes
            .get(self.root)
            .map(|n| n.window_rect)
            .unwrap_or(Rect::ZERO);
        self.clamp_overlay_local(scene, wx - root_wr.x, wy - root_wr.y, flyout_w, flyout_h)
    }

    fn clamp_overlay_local(
        &self,
        scene: &Scene,
        lx: f32,
        ly: f32,
        flyout_w: f32,
        flyout_h: f32,
    ) -> (f32, f32) {
        let root_rect = scene
            .nodes
            .get(self.root)
            .map(|n| n.layout)
            .unwrap_or(Rect::ZERO);
        let max_x = if root_rect.width > 0.0 {
            (root_rect.width - flyout_w - 8.0).max(8.0)
        } else {
            lx.max(8.0)
        };
        let max_y = if root_rect.height > 0.0 {
            (root_rect.height - flyout_h - 8.0).max(8.0)
        } else {
            ly.max(8.0)
        };
        (lx.clamp(8.0, max_x), ly.clamp(8.0, max_y))
    }

    fn dismiss_overlay(&mut self, scene: &mut Scene) {
        if matches!(self.overlay, ChatOverlay::None) {
            return;
        }
        self.retire_section_players(PlayerSection::Picker);
        clear_children(scene, self.overlay_host);
        self.gif_picker_nodes = None;
        scene.set_visible(self.overlay_scrim, false);
        self.overlay_active.store(false, Ordering::Relaxed);
        if scene.focused_node == Some(self.overlay_layer) {
            scene.set_focus(None);
        }
        self.overlay = ChatOverlay::None;
    }

    pub fn open_gif_picker(&mut self, scene: &mut Scene) {
        let root_rect = scene
            .nodes
            .get(self.root)
            .map(|n| n.layout)
            .unwrap_or(Rect::ZERO);
        let raw_x = if root_rect.width > 0.0 {
            root_rect.width - 396.0
        } else {
            280.0
        };
        let raw_y = if root_rect.height > 0.0 {
            root_rect.height - 446.0
        } else {
            160.0
        };
        let (x, y) = self.clamp_overlay_local(scene, raw_x, raw_y, 380.0, 380.0);
        let key = {
            let s = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            effective_giphy_key(&s)
        };
        let ask_key = key.is_none();
        self.next_gif_req_id = self.next_gif_req_id.wrapping_add(1);
        let req_id = self.next_gif_req_id;
        self.overlay = ChatOverlay::GifPicker {
            query: String::new(),
            results: Vec::new(),
            error_note: None,
            ask_key,
            loading: key.is_some(),
            debounce_deadline_ms: None,
            api_key_draft: String::new(),
            request_id: req_id,
            x,
            y,
        };
        self.render_overlay(scene);
        if key.is_some() {
            self.spawn_gif_search("");
        }
    }

    fn spawn_gif_search(&mut self, query: &str) {
        let key = {
            let s = self
                .social
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            effective_giphy_key(&s)
        };
        let Some(api_key) = key else {
            return;
        };
        self.next_gif_req_id = self.next_gif_req_id.wrapping_add(1);
        let req_id = self.next_gif_req_id;
        if let ChatOverlay::GifPicker {
            ref mut request_id,
            ref mut loading,
            ..
        } = self.overlay
        {
            *request_id = req_id;
            *loading = true;
        }

        let q = query.trim().to_string();
        let search_client = Arc::clone(&self.social.gif_search);
        let base_override = self.gif_search_base_url.clone();
        let events = Arc::clone(&self.events);
        let dispatcher = Arc::clone(&self.social.dispatcher);

        let fut = async move {
            let raw_res = if let Some(base) = base_override {
                search_with_custom_base(&base, &api_key, Some(&q)).await
            } else {
                search_client.search(&api_key, Some(&q)).await
            };
            let mapped = raw_res.map_err(|err| match err {
                GifSearchError::InvalidKey => GifSearchErrorKind::InvalidKey,
                other => GifSearchErrorKind::Other(other.to_string()),
            });
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::GifSearchFinished {
                    request_id: req_id,
                    result: mapped,
                });
            dispatcher.post(Box::new(|| {}));
        };

        if let Some(ref rt) = self.social.runtime_handle {
            rt.spawn(fut);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(fut);
        }
    }

    fn render_overlay(&mut self, scene: &mut Scene) {
        self.retire_section_players(PlayerSection::Picker);
        clear_children(scene, self.overlay_host);
        self.gif_picker_nodes = None;

        let overlay = self.overlay.clone();
        if matches!(overlay, ChatOverlay::None) {
            scene.set_visible(self.overlay_scrim, false);
            self.overlay_active.store(false, Ordering::Relaxed);
            return;
        }
        scene.set_visible(self.overlay_scrim, true);
        self.overlay_active.store(true, Ordering::Relaxed);

        match overlay {
            ChatOverlay::None => {}
            ChatOverlay::FriendMenu { friend, x, y } => {
                self.render_context_menu(
                    scene,
                    x,
                    y,
                    vec![
                        (
                            "Remove friend…".to_string(),
                            true,
                            ChatUiEvent::OpenRemoveConfirm(friend.key.clone()),
                        ),
                        (
                            "Block friend…".to_string(),
                            true,
                            ChatUiEvent::OpenBlockConfirm(friend.key),
                        ),
                    ],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::GroupMenu { group, x, y } => {
                self.render_context_menu(
                    scene,
                    x,
                    y,
                    vec![(
                        "Leave group…".to_string(),
                        true,
                        ChatUiEvent::OpenLeaveGroupConfirm(group.id),
                    )],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::BubbleMenu { msg, x, y } => {
                let copy_label = if msg.gif.is_some() {
                    "Copy GIF link"
                } else {
                    "Copy"
                };
                let copy_text = msg.gif.clone().unwrap_or_else(|| msg.text.clone());
                let mut items = vec![(
                    "React…".to_string(),
                    false,
                    ChatUiEvent::OpenReactionBarFromMenu(msg.id.clone(), x, y),
                )];
                if msg.mine && msg.gif.is_none() && msg.state == ChatState::Sent {
                    items.push((
                        "Edit".to_string(),
                        false,
                        ChatUiEvent::BeginEdit(msg.id.clone()),
                    ));
                }
                items.push((copy_label.to_string(), false, ChatUiEvent::CopyText(copy_text)));
                self.render_context_menu(scene, x, y, items);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::RemoveConfirm { friend } => {
                self.render_modal_dialog(
                    scene,
                    &format!("Remove {}?", friend.name),
                    "This removes the friend and deletes your local conversation history.",
                    vec![
                        ("Cancel".to_string(), false, ChatUiEvent::DismissOverlay),
                        (
                            "Remove friend".to_string(),
                            true,
                            ChatUiEvent::ConfirmRemoveFriend(friend.key),
                        ),
                    ],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::BlockConfirm { friend } => {
                self.render_modal_dialog(
                    scene,
                    &format!("Block {}?", friend.name),
                    "This removes the friend, deletes your local conversation history, and blocks all future messages, requests, and offers from their key.",
                    vec![
                        ("Cancel".to_string(), false, ChatUiEvent::DismissOverlay),
                        (
                            "Block".to_string(),
                            true,
                            ChatUiEvent::ConfirmBlockFriend(friend.key),
                        ),
                    ],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::LeaveGroupConfirm { group } => {
                self.render_modal_dialog(
                    scene,
                    &format!("Leave {}?", group.name),
                    "You will leave this group chat and delete its local history.",
                    vec![
                        ("Cancel".to_string(), false, ChatUiEvent::DismissOverlay),
                        (
                            "Leave group".to_string(),
                            true,
                            ChatUiEvent::ConfirmLeaveGroup(group.id),
                        ),
                    ],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::RemoveFailedInfo { friend_name } => {
                self.render_modal_dialog(
                    scene,
                    &format!("Couldn't notify {friend_name}"),
                    "They may still have you as a friend.",
                    vec![("OK".to_string(), true, ChatUiEvent::DismissOverlay)],
                );
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::SafetyDialog {
                title,
                body,
                copy_text,
                verify_key,
            } => {
                let mut buttons = Vec::new();
                if let Some(txt) = copy_text {
                    buttons.push(("Copy".to_string(), false, ChatUiEvent::CopyText(txt)));
                }
                if let Some(key) = verify_key {
                    buttons.push((
                        "Mark verified".to_string(),
                        false,
                        ChatUiEvent::MarkSafetyVerified(key),
                    ));
                }
                buttons.push(("OK".to_string(), true, ChatUiEvent::DismissOverlay));
                self.render_modal_dialog(scene, &title, &body, buttons);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::CreateGroup {
                name_draft,
                selected_keys,
            } => {
                self.render_create_group_dialog(scene, &name_draft, &selected_keys);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::GroupMembers { group_id } => {
                self.render_group_members_dialog(scene, &group_id);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::ReactionBar { msg, x, y } => {
                self.render_reaction_bar(scene, &msg, x, y);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::EmojiPicker {
                msg,
                customizing,
                slot,
                x,
                y,
            } => {
                self.render_emoji_picker(scene, &msg, customizing, slot, x, y);
                scene.set_focus(Some(self.overlay_layer));
            }
            ChatOverlay::GifPicker {
                query,
                results,
                error_note,
                ask_key,
                loading,
                api_key_draft,
                x,
                y,
                ..
            } => {
                self.render_gif_picker(
                    scene,
                    &query,
                    &results,
                    error_note.as_deref(),
                    ask_key,
                    loading,
                    &api_key_draft,
                    x,
                    y,
                );
            }
        }
    }

    fn make_flyout_card(
        &self,
        scene: &mut Scene,
        pos: [f32; 2],
        radius: f32,
        padding: f32,
        size: [Option<f32>; 2],
    ) -> NodeId {
        let [x, y] = pos;
        let [width, height] = size;
        let card = scene.add_node(
            self.overlay_host,
            Style {
                margin: taffy::Rect {
                    left: length(x.max(8.0)),
                    top: length(y.max(8.0)),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                size: Size {
                    width: width.map(length).unwrap_or(auto()),
                    height: height.map(length).unwrap_or(auto()),
                },
                padding: taffy::Rect {
                    left: length(padding),
                    top: length(padding),
                    right: length(padding),
                    bottom: length(padding),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(self.theme.look.ink_a(0x30)),
                    width: 1.0,
                }),
                radii: [radius; 4],
                shadow: Some(BoxShadow {
                    offset: [0.0, 3.0],
                    blur_radius: 18.0,
                    spread: 0.0,
                    color: Color32(0x7300_0000),
                }),
            },
        );
        if let Some(n) = scene.nodes.get_mut(card) {
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
        }
        card
    }

    fn render_context_menu(
        &self,
        scene: &mut Scene,
        x: f32,
        y: f32,
        items: Vec<(String, bool, ChatUiEvent)>,
    ) {
        let card = self.make_flyout_card(scene, [x, y], 12.0, 6.0, [Some(180.0), None]);
        for (label, danger, ev_kind) in items {
            let item = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    padding: taffy::Rect {
                        left: length(10.0),
                        top: length(7.0),
                        right: length(10.0),
                        bottom: length(7.0),
                    },
                    ..Default::default()
                },
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [8.0; 4],
                    shadow: None,
                },
            );
            let txt = scene.add_node(
                item,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 13.0,
                        color: if danger {
                            self.theme.red
                        } else {
                            self.theme.look.ink
                        },
                        ..TextStyle::default()
                    },
                ))),
            );
            if let Some(n) = scene.nodes.get_mut(txt) {
                n.handlers.transparent_to_hit = true;
            }
            if let Some(n) = scene.nodes.get_mut(item) {
                n.cursor = CursorKind::Pointer;
                let hover_bg = Brush::Solid(self.theme.hover);
                let ev_enter = Arc::clone(&self.events);
                let ev_exit = Arc::clone(&self.events);
                n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
                    ev_enter
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SetNodeBg {
                            node: nid,
                            bg: Some(hover_bg.clone()),
                        });
                }));
                n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
                    ev_exit
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::SetNodeBg {
                            node: nid,
                            bg: None,
                        });
                }));
                let ev_q = Arc::clone(&self.events);
                n.handlers.on_click = Some(Arc::new(move |_, ev| {
                    ev.handled = true;
                    ev_q.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ev_kind.clone());
                }));
            }
        }
    }

    fn render_modal_dialog(
        &self,
        scene: &mut Scene,
        title: &str,
        message: &str,
        buttons: Vec<(String, bool, ChatUiEvent)>,
    ) {
        let center_wrap = scene.add_node(
            self.overlay_host,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                justify_content: JustifyContent::CENTER,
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
        let dialog = scene.add_node(
            center_wrap,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(340.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(20.0),
                    top: length(18.0),
                    right: length(20.0),
                    bottom: length(18.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(self.theme.look.ink_a(0x30)),
                    width: 1.0,
                }),
                radii: [self.theme.round(14.0) as f32; 4],
                shadow: Some(BoxShadow {
                    offset: [0.0, 6.0],
                    blur_radius: 24.0,
                    spread: 0.0,
                    color: Color32(0x8800_0000),
                }),
            },
        );
        if let Some(n) = scene.nodes.get_mut(dialog) {
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
        }
        scene.add_node(
            dialog,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                title,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 15.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            dialog,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(16.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                message,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: self.theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let btn_row = scene.add_node(
            dialog,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::FLEX_END,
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
        for (label, primary, ev_kind) in buttons {
            let ev_q = Arc::clone(&self.events);
            make_action_button(
                scene,
                btn_row,
                &self.theme,
                &label,
                primary,
                taffy::Rect::zero(),
                Arc::new(move || {
                    ev_q.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ev_kind.clone());
                }),
            );
        }
    }

    fn render_create_group_dialog(
        &self,
        scene: &mut Scene,
        name_draft: &str,
        selected_keys: &HashSet<String>,
    ) {
        let center_wrap = scene.add_node(
            self.overlay_host,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                justify_content: JustifyContent::CENTER,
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
        let dialog = scene.add_node(
            center_wrap,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(320.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(16.0),
                    top: length(16.0),
                    right: length(16.0),
                    bottom: length(16.0),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(self.theme.look.ink_a(0x30)),
                    width: 1.0,
                }),
                radii: [self.theme.round(14.0) as f32; 4],
                shadow: Some(BoxShadow {
                    offset: [0.0, 6.0],
                    blur_radius: 24.0,
                    spread: 0.0,
                    color: Color32(0x8800_0000),
                }),
            },
        );
        if let Some(n) = scene.nodes.get_mut(dialog) {
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
        }
        scene.add_node(
            dialog,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "New group chat",
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 14.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        let name_box = scene.add_node(
            dialog,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: length(32.0),
                },
                padding: taffy::Rect {
                    left: length(10.0),
                    top: length(6.0),
                    right: length(10.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.look.ink_a(0x14))),
                border: Some(BorderStyle {
                    brush: Brush::Solid(self.theme.line),
                    width: 1.0,
                }),
                radii: [self.theme.round(7.0) as f32; 4],
                shadow: None,
            },
        );
        let name_input = scene.add_node(
            name_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: name_draft.to_string(),
                placeholder: "Group name".to_string(),
                multiline: false,
                submit_on_enter: false,
                style: TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 13.0,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
                caret_color: Some(self.theme.accent),
                selection_color: Some(self.theme.field_tokens().selection),
                ..Default::default()
            }),
        );
        if let Some(n) = scene.nodes.get_mut(name_input) {
            let ev_n = Arc::clone(&self.events);
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_n.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::CreateGroupNameChanged(txt.to_string()));
            }));
        }

        let friends = self.effective_friends().friends();
        if friends.is_empty() {
            scene.add_node(
                dialog,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    "Add friends first to create a group.",
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 12.0,
                        color: self.theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
        } else {
            let scroll = scene.add_node(
                dialog,
                Style {
                    max_size: Size {
                        width: percent(1.0),
                        height: length(200.0),
                    },
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::ScrollView(ScrollData::default()),
            );
            let full = selected_keys.len() >= ChatGroup::MAX_MEMBERS - 1;
            for f in &friends {
                let checked = selected_keys.contains(&f.key);
                let fk = f.key.clone();
                let ev_q = Arc::clone(&self.events);
                let (row_id, box_id, _chk_id) = make_checkbox_row(
                    scene,
                    scroll,
                    &self.theme,
                    &f.name,
                    checked,
                    13.0,
                    taffy::Rect {
                        left: length(0.0),
                        top: length(2.0),
                        right: length(0.0),
                        bottom: length(2.0),
                    },
                    Arc::new(move || {
                        ev_q.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ChatUiEvent::ToggleCreateGroupMember(fk.clone()));
                    }),
                );
                set_checkbox_visual(scene, box_id, &self.theme, checked);
                if full && !checked {
                    set_button_enabled(scene, row_id, false);
                }
            }
            scene.add_node(
                dialog,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    format!(
                        "{} / {} members",
                        selected_keys.len() + 1,
                        ChatGroup::MAX_MEMBERS
                    ),
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 11.0,
                        color: self.theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
        }

        let btn_row = scene.add_node(
            dialog,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::FLEX_END,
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
        let ev_cancel = Arc::clone(&self.events);
        make_action_button(
            scene,
            btn_row,
            &self.theme,
            "Cancel",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_cancel
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::DismissOverlay);
            }),
        );
        let ev_ok = Arc::clone(&self.events);
        let create_btn = make_action_button(
            scene,
            btn_row,
            &self.theme,
            "Create group",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_ok
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SubmitCreateGroup);
            }),
        );
        let can_create = !name_draft.trim().is_empty() && !selected_keys.is_empty();
        set_button_enabled(scene, create_btn, can_create);
    }

    fn render_group_members_dialog(&self, scene: &mut Scene, group_id: &str) {
        let Some(current) = self
            .social
            .groups()
            .into_iter()
            .find(|g| g.id == group_id)
            .or_else(|| {
                self.selected_group
                    .as_ref()
                    .filter(|g| g.id == group_id)
                    .cloned()
            })
        else {
            return;
        };
        let center_wrap = scene.add_node(
            self.overlay_host,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                justify_content: JustifyContent::CENTER,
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
        let dialog = scene.add_node(
            center_wrap,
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
                gap: Size {
                    width: length(0.0),
                    height: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(self.theme.raised)),
                border: Some(BorderStyle {
                    brush: Brush::Solid(self.theme.look.ink_a(0x30)),
                    width: 1.0,
                }),
                radii: [self.theme.round(14.0) as f32; 4],
                shadow: Some(BoxShadow {
                    offset: [0.0, 6.0],
                    blur_radius: 24.0,
                    spread: 0.0,
                    color: Color32(0x8800_0000),
                }),
            },
        );
        if let Some(n) = scene.nodes.get_mut(dialog) {
            n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
                ev.handled = true;
            }));
        }
        scene.add_node(
            dialog,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                format!("{} ({})", current.name, current.members.len()),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 14.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    max_lines: Some(1),
                    trimming: TextTrimming::CharacterEllipsis,
                    ..TextStyle::default()
                },
            ))),
        );
        let my_key = self.social.my_public_key();
        for m in &current.members {
            let is_me = my_key.as_deref() == Some(m.key.as_str());
            let is_friend = !is_me && self.effective_friends().find(&m.key).is_some();
            let base_name = self.group_member_name(&current, Some(&m.key), Some(&m.name));
            let label = if is_me {
                format!("{} (You)", m.name)
            } else if is_friend {
                base_name
            } else {
                format!("{base_name} (not a friend)")
            };
            scene.add_node(
                dialog,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::new(
                    label,
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 12.5,
                        color: if is_me || is_friend {
                            self.theme.look.ink
                        } else {
                            self.theme.dim
                        },
                        max_lines: Some(1),
                        trimming: TextTrimming::CharacterEllipsis,
                        ..TextStyle::default()
                    },
                ))),
            );
        }
        let addable: Vec<Friend> = self
            .effective_friends()
            .friends()
            .into_iter()
            .filter(|f| !current.has(&f.key) && !current.gone.contains(&f.key))
            .collect();
        if !addable.is_empty() && current.members.len() < ChatGroup::MAX_MEMBERS {
            scene.add_node(
                dialog,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(4.0),
                        right: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "ADD FRIEND",
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 10.5,
                        weight: 600,
                        color: self.theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            for f in addable {
                let fk = f.key.clone();
                let ev_q = Arc::clone(&self.events);
                make_action_button(
                    scene,
                    dialog,
                    &self.theme,
                    &format!("+ {}", f.name),
                    false,
                    taffy::Rect::zero(),
                    Arc::new(move || {
                        ev_q.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ChatUiEvent::AddGroupMember(fk.clone()));
                    }),
                );
            }
        }
        let btn_row = scene.add_node(
            dialog,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::FLEX_END,
                gap: Size {
                    width: length(8.0),
                    height: length(0.0),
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
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let ev_close = Arc::clone(&self.events);
        make_action_button(
            scene,
            btn_row,
            &self.theme,
            "Close",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_close
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::DismissOverlay);
            }),
        );
        let gid_leave = current.id.clone();
        let ev_leave = Arc::clone(&self.events);
        make_action_button(
            scene,
            btn_row,
            &self.theme,
            "Leave group",
            false,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_leave
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::OpenLeaveGroupConfirm(gid_leave.clone()));
            }),
        );
    }

    fn render_reaction_bar(&self, scene: &mut Scene, msg: &FriendMessage, x: f32, y: f32) {
        let card = self.make_flyout_card(scene, [x, y], 22.0, 6.0, [None, None]);
        let row = scene.add_node(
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

        let quick = self.current_quick_reactions();
        for emoji in quick {
            let selected = msg.my_reaction.as_deref() == Some(emoji.as_str());
            let msg_id = msg.id.clone();
            let em = emoji.clone();
            let ev_q = Arc::clone(&self.events);
            self.make_emoji_button(
                scene,
                row,
                &emoji,
                22.0,
                selected,
                Arc::new(move || {
                    ev_q.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::PickQuickOrPickerEmoji {
                            msg_id: msg_id.clone(),
                            emoji: em.clone(),
                        });
                }),
            );
        }

        let msg_id_more = msg.id.clone();
        let ev_more = Arc::clone(&self.events);
        make_round_icon_button(
            scene,
            row,
            &self.theme,
            36.0,
            '\u{E710}',
            14.0,
            self.theme.look.ink,
            self.theme.card.clone(),
            Brush::Solid(self.theme.card_strong),
            taffy::Rect {
                left: length(4.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            &self.events,
            Arc::new(move || {
                ev_more
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::OpenEmojiPicker {
                        msg_id: msg_id_more.clone(),
                        x,
                        y,
                    });
            }),
        );
    }

    fn render_emoji_picker(
        &self,
        scene: &mut Scene,
        msg: &FriendMessage,
        customizing: bool,
        slot: Option<usize>,
        x: f32,
        y: f32,
    ) {
        let card = self.make_flyout_card(scene, [x, y], 16.0, 10.0, [Some(330.0), None]);
        let title_str = if !customizing {
            "React"
        } else if slot.is_none() {
            "Tap a reaction to change it"
        } else {
            "Choose its new emoji"
        };
        scene.add_node(
            card,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(2.0),
                    right: length(4.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                title_str,
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 13.0,
                    weight: 600,
                    color: self.theme.look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        if customizing {
            let slots_row = scene.add_node(
                card,
                Style {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::CENTER,
                    align_items: AlignItems::CENTER,
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(8.0),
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
            let quick = self.current_quick_reactions();
            for (i, emoji) in quick.into_iter().enumerate() {
                let ev_s = Arc::clone(&self.events);
                self.make_emoji_button(
                    scene,
                    slots_row,
                    &emoji,
                    22.0,
                    slot == Some(i),
                    Arc::new(move || {
                        ev_s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push_back(ChatUiEvent::SelectCustomizeSlot(i));
                    }),
                );
            }
        }

        let scroll = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                max_size: Size {
                    width: auto(),
                    height: length(220.0),
                },
                ..Default::default()
            },
            NodeKind::ScrollView(ScrollData::default()),
        );
        let grid = scene.add_node(
            scroll,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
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

        for &emoji in ChatReaction::PICKER {
            let selected = !customizing && msg.my_reaction.as_deref() == Some(emoji);
            let msg_id = msg.id.clone();
            let em = emoji.to_string();
            let ev_q = Arc::clone(&self.events);
            self.make_emoji_button(
                scene,
                grid,
                emoji,
                20.0,
                selected,
                Arc::new(move || {
                    ev_q.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::PickQuickOrPickerEmoji {
                            msg_id: msg_id.clone(),
                            emoji: em.clone(),
                        });
                }),
            );
        }

        let footer = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SPACE_BETWEEN,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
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
        if customizing {
            let ev_reset = Arc::clone(&self.events);
            make_chip(
                scene,
                footer,
                &self.theme,
                "Reset",
                taffy::Rect::zero(),
                &self.events,
                Arc::new(move || {
                    ev_reset
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(ChatUiEvent::ResetQuickReactions);
                }),
            );
        } else {
            scene.add_node(
                footer,
                Style::default(),
                NodeKind::Container {
                    bg: None,
                    border: None,
                    radii: [0.0; 4],
                    shadow: None,
                },
            );
        }
        let ev_cust = Arc::clone(&self.events);
        make_chip(
            scene,
            footer,
            &self.theme,
            if customizing {
                "Done"
            } else {
                "Customize reactions"
            },
            taffy::Rect::zero(),
            &self.events,
            Arc::new(move || {
                ev_cust
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::ToggleEmojiCustomize);
            }),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_gif_picker(
        &mut self,
        scene: &mut Scene,
        query: &str,
        results: &[GifResult],
        error_note: Option<&str>,
        ask_key: bool,
        loading: bool,
        api_key_draft: &str,
        x: f32,
        y: f32,
    ) {
        let card = self.make_flyout_card(scene, [x, y], 16.0, 10.0, [Some(380.0), Some(380.0)]);
        let ft = self.theme.field_tokens();

        // Row 0: Search GIPHY input (persistent across debounce/results updates)
        let search_box = scene.add_node(
            card,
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
                flex_shrink: 0.0,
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
        let search_inp = scene.add_node(
            search_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: query.to_string(),
                caret_index: query.len(),
                placeholder: "Search GIPHY".to_string(),
                multiline: false,
                submit_on_enter: false,
                style: TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: ft.font_size,
                    color: ft.fg,
                    ..TextStyle::default()
                },
                caret_color: Some(self.theme.accent),
                selection_color: Some(ft.selection),
                ..Default::default()
            }),
        );
        if let Some(n) = scene.nodes.get_mut(search_inp) {
            let ev_gs = Arc::clone(&self.events);
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_gs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::GifSearchChanged(txt.to_string()));
            }));
        }

        // Row 1: Scrollable grid
        let scroll = scene.add_node(
            card,
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                min_size: Size {
                    width: length(0.0),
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
            NodeKind::ScrollView(ScrollData::default()),
        );
        let body = scene.add_node(
            scroll,
            Style {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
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

        let error_label = scene.add_node(
            body,
            Style {
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(6.0),
                    right: length(4.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                error_note.unwrap_or(""),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 12.0,
                    color: self.theme.red,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.set_visible(error_label, error_note.is_some());

        // Persistent API key prompt section so key_inp keeps focus/caret across background search events
        let ask_key_box = scene.add_node(
            body,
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
            ask_key_box,
            Style {
                max_size: Size {
                    width: length(360.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(10.0),
                    right: length(4.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "To search GIFs, Holm needs a free GIPHY API key: make one at developers.giphy.com (an “API” app), then paste it here. It stays on this PC.",
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 12.0,
                    color: self.theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );
        let key_row = scene.add_node(
            ask_key_box,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                margin: taffy::Rect {
                    left: length(4.0),
                    top: length(0.0),
                    right: length(4.0),
                    bottom: length(8.0),
                },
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
        let key_box = scene.add_node(
            key_row,
            Style {
                size: Size {
                    width: length(260.0),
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
        let key_inp = scene.add_node(
            key_box,
            Style {
                size: Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Default::default()
            },
            NodeKind::TextInput(TextInputState {
                text: api_key_draft.to_string(),
                caret_index: api_key_draft.len(),
                placeholder: "GIPHY API key".to_string(),
                multiline: false,
                submit_on_enter: true,
                style: TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: ft.font_size,
                    color: ft.fg,
                    ..TextStyle::default()
                },
                caret_color: Some(self.theme.accent),
                selection_color: Some(ft.selection),
                ..Default::default()
            }),
        );
        if let Some(n) = scene.nodes.get_mut(key_inp) {
            let ev_kd = Arc::clone(&self.events);
            n.handlers.on_change = Some(Arc::new(move |_, txt| {
                ev_kd
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::GifApiKeyDraftChanged(txt.to_string()));
            }));
            let ev_ks = Arc::clone(&self.events);
            n.handlers.on_submit = Some(Arc::new(move |_, _| {
                ev_ks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SaveGifApiKey);
            }));
        }
        let ev_save = Arc::clone(&self.events);
        make_action_button(
            scene,
            key_row,
            &self.theme,
            "Save",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_save
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SaveGifApiKey);
            }),
        );
        scene.set_visible(ask_key_box, ask_key);

        let results_body = scene.add_node(
            body,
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
        self.populate_gif_picker_results(
            scene,
            results_body,
            query,
            results,
            error_note,
            ask_key,
            loading,
        );

        // Row 2: Footer
        scene.add_node(
            card,
            Style {
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(6.0),
                    right: length(2.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Powered by GIPHY · Tip: paste a GIF link into the message to send it.",
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: 10.5,
                    color: self.theme.faint,
                    ..TextStyle::default()
                },
            ))),
        );

        self.gif_picker_nodes = Some(GifPickerNodes {
            search_input: search_inp,
            error_label,
            ask_key_box,
            results_body,
        });
        scene.set_focus(Some(if ask_key { key_inp } else { search_inp }));
    }

    fn update_gif_picker_ui(&mut self, scene: &mut Scene, focus_search: bool) {
        let Some(nodes) = self.gif_picker_nodes else {
            self.render_overlay(scene);
            return;
        };
        if !scene.nodes.contains_key(nodes.results_body) {
            self.render_overlay(scene);
            return;
        }
        let ChatOverlay::GifPicker {
            query,
            results,
            error_note,
            ask_key,
            loading,
            ..
        } = self.overlay.clone()
        else {
            return;
        };

        if let Some(err) = error_note.as_deref() {
            scene.set_text(nodes.error_label, err);
            scene.set_visible(nodes.error_label, true);
        } else {
            scene.set_text(nodes.error_label, "");
            scene.set_visible(nodes.error_label, false);
        }
        scene.set_visible(nodes.ask_key_box, ask_key);

        self.retire_section_players(PlayerSection::Picker);
        clear_children(scene, nodes.results_body);
        self.populate_gif_picker_results(
            scene,
            nodes.results_body,
            &query,
            &results,
            error_note.as_deref(),
            ask_key,
            loading,
        );

        if focus_search && !ask_key {
            if let Some(n) = scene.nodes.get_mut(nodes.search_input)
                && let NodeKind::TextInput(ref mut ti) = n.kind
            {
                ti.caret_index = ti.text.len();
                ti.selection_anchor = None;
            }
            scene.set_focus(Some(nodes.search_input));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_gif_picker_results(
        &mut self,
        scene: &mut Scene,
        results_body: NodeId,
        query: &str,
        results: &[GifResult],
        error_note: Option<&str>,
        ask_key: bool,
        loading: bool,
    ) {
        let trimmed_q = query.trim();
        let recents: Vec<String> = self
            .social
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recent_gifs
            .clone();

        if (trimmed_q.is_empty() || ask_key || error_note.is_some()) && !recents.is_empty() {
            scene.add_node(
                results_body,
                Style {
                    margin: taffy::Rect {
                        left: length(4.0),
                        top: length(4.0),
                        right: length(4.0),
                        bottom: length(4.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "RECENT",
                    TextStyle {
                        font_family: self.theme.look.font_key().to_string(),
                        font_size: 11.0,
                        weight: 600,
                        color: self.theme.dim,
                        ..TextStyle::default()
                    },
                ))),
            );
            let recent_wrap = scene.add_node(
                results_body,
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
            for url in recents {
                self.build_gif_tile(scene, recent_wrap, &url, &url, 117.0, 117.0);
            }
        }

        if !ask_key {
            if trimmed_q.is_empty() {
                scene.add_node(
                    results_body,
                    Style {
                        margin: taffy::Rect {
                            left: length(4.0),
                            top: length(8.0),
                            right: length(4.0),
                            bottom: length(4.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "TRENDING",
                        TextStyle {
                            font_family: self.theme.look.font_key().to_string(),
                            font_size: 11.0,
                            weight: 600,
                            color: self.theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
            }
            if loading {
                scene.add_node(
                    results_body,
                    Style {
                        margin: taffy::Rect {
                            left: length(4.0),
                            top: length(6.0),
                            right: length(4.0),
                            bottom: length(4.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "Searching…",
                        TextStyle {
                            font_family: self.theme.look.font_key().to_string(),
                            font_size: 12.0,
                            color: self.theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
            } else if results.is_empty() && error_note.is_none() {
                scene.add_node(
                    results_body,
                    Style {
                        margin: taffy::Rect {
                            left: length(4.0),
                            top: length(6.0),
                            right: length(4.0),
                            bottom: length(4.0),
                        },
                        ..Default::default()
                    },
                    NodeKind::Text(Box::new(TextNodeData::new(
                        "No GIFs found.",
                        TextStyle {
                            font_family: self.theme.look.font_key().to_string(),
                            font_size: 12.0,
                            color: self.theme.dim,
                            ..TextStyle::default()
                        },
                    ))),
                );
            } else {
                let res_wrap = scene.add_node(
                    results_body,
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
                for item in results {
                    let h = clamp_gif_tile_height(item.width, item.height);
                    self.build_gif_tile(scene, res_wrap, &item.preview, &item.url, 117.0, h);
                }
            }
        }
    }

    fn build_gif_tile(
        &mut self,
        scene: &mut Scene,
        parent: NodeId,
        preview_url: &str,
        send_url: &str,
        width: f32,
        height: f32,
    ) {
        let animate = self
            .social
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .animations;
        let player = GifPlayer::new(width, height, 8.0, self.theme.card_strong, self.theme.faint)
            .with_options(animate, false, true);
        player.set_attached(true, self.last_now_ms);
        player.set_visible(true, self.last_now_ms);
        player.set_window_active(self.hub_active, self.last_now_ms);

        let tile = scene.add_node(
            parent,
            Style {
                size: Size {
                    width: length(width),
                    height: length(height),
                },
                margin: taffy::Rect {
                    left: length(2.0),
                    top: length(2.0),
                    right: length(2.0),
                    bottom: length(2.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(player.clone())),
        );
        self.register_internal_player(
            player.clone(),
            tile,
            false,
            PlayerSection::Picker,
            preview_url,
            160,
            48,
        );

        if let Some(n) = scene.nodes.get_mut(tile) {
            n.cursor = CursorKind::Pointer;
            let p_enter = player.clone();
            let p_exit = player;
            let now_enter = Arc::clone(&self.now_ms_shared);
            let now_exit = Arc::clone(&self.now_ms_shared);
            let ev_enter = Arc::clone(&self.events);
            let ev_exit = Arc::clone(&self.events);
            n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
                p_enter.set_hovered(true, now_enter.load(Ordering::Relaxed));
                ev_enter
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SetNodeTransform {
                        node: nid,
                        transform: NodeTransform {
                            opacity: 0.8,
                            ..Default::default()
                        },
                    });
            }));
            n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
                p_exit.set_hovered(false, now_exit.load(Ordering::Relaxed));
                ev_exit
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::SetNodeTransform {
                        node: nid,
                        transform: NodeTransform::default(),
                    });
            }));
            let send = send_url.to_string();
            let ev_pick = Arc::clone(&self.events);
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                ev_pick
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(ChatUiEvent::PickGifResult(send.clone()));
            }));
        }
    }

    fn make_emoji_button(
        &self,
        scene: &mut Scene,
        parent: NodeId,
        emoji: &str,
        size: f32,
        selected: bool,
        on_click: Arc<dyn Fn() + Send + Sync>,
    ) -> NodeId {
        let side = size + 14.0;
        let btn = scene.add_node(
            parent,
            Style {
                size: Size {
                    width: length(side),
                    height: length(side),
                },
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: if selected {
                    Some(self.theme.selected.clone())
                } else {
                    None
                },
                border: None,
                radii: [side * 0.5; 4],
                shadow: None,
            },
        );
        let txt = scene.add_node(
            btn,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                emoji.to_string(),
                TextStyle {
                    font_family: self.theme.look.font_key().to_string(),
                    font_size: size,
                    color: self.theme.look.ink,
                    align: TextAlign::Center,
                    ..TextStyle::default()
                },
            ))),
        );
        if let Some(n) = scene.nodes.get_mut(txt) {
            n.handlers.transparent_to_hit = true;
        }
        if let Some(n) = scene.nodes.get_mut(btn) {
            n.cursor = CursorKind::Pointer;
            let ev_enter = Arc::clone(&self.events);
            let ev_exit = Arc::clone(&self.events);
            let hover_bg = Brush::Solid(self.theme.hover);
            let rest_bg = if selected {
                Some(self.theme.selected.clone())
            } else {
                None
            };
            n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
                let mut q = ev_enter.lock().unwrap_or_else(|e| e.into_inner());
                q.push_back(ChatUiEvent::SetNodeTransform {
                    node: nid,
                    transform: NodeTransform {
                        scale: [1.22, 1.22],
                        ..Default::default()
                    },
                });
                if !selected {
                    q.push_back(ChatUiEvent::SetNodeBg {
                        node: nid,
                        bg: Some(hover_bg.clone()),
                    });
                }
            }));
            n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
                let mut q = ev_exit.lock().unwrap_or_else(|e| e.into_inner());
                q.push_back(ChatUiEvent::SetNodeTransform {
                    node: nid,
                    transform: NodeTransform::default(),
                });
                q.push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: rest_bg.clone(),
                });
            }));
            n.handlers.on_click = Some(Arc::new(move |_, ev| {
                ev.handled = true;
                on_click();
            }));
        }
        btn
    }

    // -----------------------------------------------------------------------
    // GifPlayer Lifecycle & Async Cache Load
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn register_internal_player(
        &mut self,
        player: GifPlayer,
        node_id: NodeId,
        fit_height: bool,
        section: PlayerSection,
        url: &str,
        max_side: u32,
        max_frames: usize,
    ) {
        self.players.push(RegisteredPlayer {
            player: player.clone(),
            node_id,
            fit_height,
            section,
        });

        let cache = Arc::clone(&self.social.gif_cache);
        let url_owned = url.to_string();
        let now_ms = self.last_now_ms;
        let events = Arc::clone(&self.events);
        let dispatcher = Arc::clone(&self.social.dispatcher);

        let fut = async move {
            player
                .load_from_cache(&cache, &url_owned, max_side, max_frames, now_ms)
                .await;
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::GifLoaded(node_id, fit_height));
            dispatcher.post(Box::new(|| {}));
        };

        if let Some(ref rt) = self.social.runtime_handle {
            rt.spawn(fut);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(fut);
        }
    }

    fn retire_section_players(&mut self, section: PlayerSection) {
        let mut i = 0;
        while i < self.players.len() {
            if self.players[i].section == section {
                let removed = self.players.remove(i);
                removed.player.set_attached(false, self.last_now_ms);
                self.retired_players.push(removed.player);
            } else {
                i += 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// UI Widget Helpers
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn make_round_icon_button(
    scene: &mut Scene,
    parent: NodeId,
    _theme: &HubTheme,
    side: f32,
    codepoint: char,
    icon_size: f32,
    color: Color32,
    rest_bg: Brush,
    hover_bg: Brush,
    margin: taffy::Rect<LengthPercentageAuto>,
    events: &Arc<Mutex<VecDeque<ChatUiEvent>>>,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let btn = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(side),
                height: length(side),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            margin,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(rest_bg.clone()),
            border: None,
            radii: [side * 0.5; 4],
            shadow: None,
        },
    );
    let ic = scene.add_node(
        btn,
        Style::default(),
        NodeKind::Icon {
            codepoint,
            size: icon_size,
            color,
        },
    );
    if let Some(n) = scene.nodes.get_mut(ic) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        let ev_enter = Arc::clone(events);
        let ev_exit = Arc::clone(events);
        n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
            ev_enter
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(hover_bg.clone()),
                });
        }));
        n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
            ev_exit
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(rest_bg.clone()),
                });
        }));
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

#[allow(clippy::too_many_arguments)]
fn make_round_text_button(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    side: f32,
    label: &str,
    font_size: f32,
    color: Color32,
    rest_bg: Brush,
    hover_bg: Brush,
    margin: taffy::Rect<LengthPercentageAuto>,
    events: &Arc<Mutex<VecDeque<ChatUiEvent>>>,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let btn = scene.add_node(
        parent,
        Style {
            size: Size {
                width: length(side),
                height: length(side),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            margin,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(rest_bg.clone()),
            border: None,
            radii: [side * 0.5; 4],
            shadow: None,
        },
    );
    let txt = scene.add_node(
        btn,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label.to_string(),
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size,
                color,
                align: TextAlign::Center,
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(txt) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(btn) {
        n.cursor = CursorKind::Pointer;
        let ev_enter = Arc::clone(events);
        let ev_exit = Arc::clone(events);
        n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
            ev_enter
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(hover_bg.clone()),
                });
        }));
        n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
            ev_exit
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(rest_bg.clone()),
                });
        }));
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    btn
}

fn make_chip(
    scene: &mut Scene,
    parent: NodeId,
    theme: &HubTheme,
    label: &str,
    margin: taffy::Rect<LengthPercentageAuto>,
    events: &Arc<Mutex<VecDeque<ChatUiEvent>>>,
    on_click: Arc<dyn Fn() + Send + Sync>,
) -> NodeId {
    let rest_bg = theme.card.clone();
    let hover_bg = Brush::Solid(theme.card_strong);
    let chip = scene.add_node(
        parent,
        Style {
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            padding: taffy::Rect {
                left: length(9.0),
                top: length(4.0),
                right: length(9.0),
                bottom: length(4.0),
            },
            margin,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(rest_bg.clone()),
            border: None,
            radii: [theme.round(12.0) as f32; 4],
            shadow: None,
        },
    );
    let txt = scene.add_node(
        chip,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            label.to_string(),
            TextStyle {
                font_family: theme.look.font_key().to_string(),
                font_size: 12.0,
                weight: 600,
                color: theme.look.ink,
                ..TextStyle::default()
            },
        ))),
    );
    if let Some(n) = scene.nodes.get_mut(txt) {
        n.handlers.transparent_to_hit = true;
    }
    if let Some(n) = scene.nodes.get_mut(chip) {
        n.cursor = CursorKind::Pointer;
        let ev_enter = Arc::clone(events);
        let ev_exit = Arc::clone(events);
        n.handlers.on_pointer_enter = Some(Arc::new(move |nid| {
            ev_enter
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(hover_bg.clone()),
                });
        }));
        n.handlers.on_pointer_exit = Some(Arc::new(move |nid| {
            ev_exit
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(ChatUiEvent::SetNodeBg {
                    node: nid,
                    bg: Some(rest_bg.clone()),
                });
        }));
        n.handlers.on_pointer_down = Some(Arc::new(|_, ev| {
            ev.handled = true;
        }));
        n.handlers.on_click = Some(Arc::new(move |_, ev| {
            ev.handled = true;
            on_click();
        }));
    }
    chip
}

async fn search_with_custom_base(
    base_url: &str,
    key: &str,
    words: Option<&str>,
) -> Result<Vec<GifResult>, GifSearchError> {
    holm_core::ensure_rustls_provider();
    let client = reqwest::Client::builder()
        .timeout(GifSearch::TIMEOUT)
        .user_agent("Holm-Chat/1")
        .build()
        .map_err(|_| GifSearchError::Network)?;

    let q = words.unwrap_or("").trim();
    let base = base_url.trim_end_matches('/');
    let mut endpoint = if q.is_empty() {
        Url::parse(&format!("{base}/v1/gifs/trending"))
    } else {
        Url::parse(&format!("{base}/v1/gifs/search"))
    }
    .map_err(|_| GifSearchError::Network)?;

    {
        let mut pairs = endpoint.query_pairs_mut();
        pairs.append_pair("api_key", key);
        if !q.is_empty() {
            pairs.append_pair("q", q);
        }
        pairs.append_pair("limit", "24");
        pairs.append_pair("rating", "pg-13");
    }

    let resp = client.get(endpoint).send().await.map_err(|err| {
        if err.is_timeout() {
            GifSearchError::Timeout
        } else {
            GifSearchError::Network
        }
    })?;

    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        return Err(GifSearchError::InvalidKey);
    }
    if !resp.status().is_success() {
        return Err(GifSearchError::HttpStatus(status));
    }

    let body = resp
        .text()
        .await
        .map_err(|_| GifSearchError::Network)?;
    Ok(GifSearch::parse(&body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::{
        CallDevice, CallDeviceProblem, CallMediaPlatform, CallSamples, CameraCapture,
        MicrophoneCapture, PlatformServices, SpeakerOutput, UnixIdentityPlatform,
    };
    use holm_ui::QueueUiDispatcher;
    use tempfile::TempDir;

    use crate::state::AppContext;

    struct DummyCallMedia;
    impl CallMediaPlatform for DummyCallMedia {
        fn is_supported(&self) -> bool {
            true
        }
        fn open_camera_async(
            &self,
            _w: i32,
            _h: i32,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
        fn open_microphone_async(
            &self,
            _sr: i32,
            _s: CallSamples,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
        fn open_speaker_async(
            &self,
            _sr: i32,
        ) -> holm_platform::BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>> {
            Box::pin(async { CallDevice::fail(CallDeviceProblem::Missing) })
        }
    }

    fn collect_texts_vis(scene: &Scene, node: NodeId, out: &mut Vec<String>) {
        let Some(n) = scene.nodes.get(node) else {
            return;
        };
        if !n.visible {
            return;
        }
        if let NodeKind::Text(ref td) = n.kind {
            out.push(td.text.clone());
        }
        for &ch in &n.children {
            collect_texts_vis(scene, ch, out);
        }
    }

    fn count_ring_borders_vis(scene: &Scene, node: NodeId, color: Color32) -> usize {
        let Some(n) = scene.nodes.get(node) else {
            return 0;
        };
        if !n.visible {
            return 0;
        }
        let mut count = 0;
        if let NodeKind::Container {
            border: Some(ref b),
            ..
        } = n.kind
            && matches!(b.brush, Brush::Solid(c) if c == color)
        {
            count += 1;
        }
        for &ch in &n.children {
            count += count_ring_borders_vis(scene, ch, color);
        }
        count
    }

    #[test]
    fn chat_ui_call_button_ranks_and_group_chat_lifecycle() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _guard = rt.enter();
        let dir = TempDir::new().unwrap();
        let admin_key = DevRanks::KEYS[0].0.to_string();
        let adem = Friend {
            key: admin_key.clone(),
            name: "Adem".to_string(),
            topic: "t-adem".to_string(),
            ..Default::default()
        };
        let bob = Friend {
            key: "k-bob".to_string(),
            name: "Bob".to_string(),
            topic: "t-bob".to_string(),
            ..Default::default()
        };

        // 1. Call unsupported hides call_btn
        let mut p_nosup = PlatformServices::none_in(dir.path());
        p_nosup.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));
        let mut app_nosup = AppContext::new(p_nosup, Arc::new(QueueUiDispatcher::new()));
        app_nosup.runtime_handle = Some(rt.handle().clone());
        app_nosup.settings.friends = vec![adem.clone(), bob.clone()];
        let social_nosup = SocialContext::new_in_folder(&app_nosup, Some(dir.path().to_path_buf()));
        let _ = social_nosup.friends.ensure_me().unwrap();

        let theme = HubTheme::from_settings(&AppSettings::default());
        let mut scene = Scene::new();
        let root = scene.root;
        let ctrl_nosup =
            ChatPageController::build(Arc::clone(&social_nosup), &mut scene, root, &theme, Some(adem.clone()), None);
        assert!(!scene.nodes.get(ctrl_nosup.call_btn).unwrap().visible);

        let mut texts = Vec::new();
        collect_texts_vis(&scene, root, &mut texts);
        assert!(texts.iter().any(|t| t == "Admin"));
        assert!(count_ring_borders_vis(&scene, root, theme.gold) >= 2);
        let _ = ctrl_nosup.selected_friend();

        // 2. Call supported shows call_btn & full group chat flow
        let mut p_sup = PlatformServices::none_in(dir.path());
        p_sup.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));
        p_sup.call_media = Arc::new(DummyCallMedia);
        let mut app_sup = AppContext::new(p_sup, Arc::new(QueueUiDispatcher::new()));
        app_sup.runtime_handle = Some(rt.handle().clone());
        app_sup.settings.friends = vec![adem.clone(), bob.clone()];
        let social_sup = SocialContext::new_in_folder(&app_sup, Some(dir.path().to_path_buf()));
        let _ = social_sup.friends.ensure_me().unwrap();

        let mut scene2 = Scene::new();
        let root2 = scene2.root;
        let mut ctrl =
            ChatPageController::build(Arc::clone(&social_sup), &mut scene2, root2, &theme, Some(adem), None);
        assert!(scene2.nodes.get(ctrl.call_btn).unwrap().visible);

        // Open CreateGroup dialog, name "Squad", pick Bob, submit -> opens group chat
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::OpenCreateGroup);
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::CreateGroupNameChanged("Squad".to_string()));
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ToggleCreateGroupMember("k-bob".to_string()));
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::SubmitCreateGroup);
        assert!(ctrl.sync_scene(&mut scene2, None, 100));

        let gid = ctrl.selected_group_id().expect("new group selected");
        assert!(!scene2.nodes.get(ctrl.call_btn).unwrap().visible);
        assert!(scene2.nodes.get(ctrl.members_btn).unwrap().visible);

        // Open SafetyDialog & LeaveGroupConfirm & confirm leave
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ShowSafetyDialog);
        assert!(ctrl.sync_scene(&mut scene2, None, 200));
        let mut dlg_texts = Vec::new();
        collect_texts_vis(&scene2, root2, &mut dlg_texts);
        assert!(dlg_texts.iter().any(|t| t == "End-to-end encrypted group"));
        assert!(dlg_texts.iter().any(|t| t.contains("safety number")));

        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::DismissOverlay);
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::OpenLeaveGroupConfirm(gid.clone()));
        assert!(ctrl.sync_scene(&mut scene2, None, 300));
        let mut leave_texts = Vec::new();
        collect_texts_vis(&scene2, root2, &mut leave_texts);
        assert!(leave_texts.iter().any(|t| t.contains("Leave Squad")));

        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ConfirmLeaveGroup(gid));
        assert!(ctrl.sync_scene(&mut scene2, None, 400));
        assert!(social_sup.groups().is_empty());
    }

    /// 2.9.2 chat actions: mark a safety number as verified, then block the friend.
    #[test]
    fn chat_ui_verify_safety_number_then_block_friend() {
        use holm_core::sharing::crypto::{
            base64url_encode, export_p256_spki_der, generate_p256_keypair,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _guard = rt.enter();
        let dir = TempDir::new().unwrap();
        let key = base64url_encode(&export_p256_spki_der(&generate_p256_keypair().unwrap()).unwrap());
        let bob = Friend {
            key: key.clone(),
            name: "Bob".to_string(),
            topic: "t-bob".to_string(),
            ..Default::default()
        };
        let mut platform = PlatformServices::none_in(dir.path());
        platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));
        let mut app = AppContext::new(platform, Arc::new(QueueUiDispatcher::new()));
        app.runtime_handle = Some(rt.handle().clone());
        app.settings.friends = vec![bob.clone()];
        let social = SocialContext::new_in_folder(&app, Some(dir.path().to_path_buf()));
        let _ = social.friends.ensure_me().unwrap();
        let stored_key = social.friends.friends()[0].key.clone();

        let theme = HubTheme::from_settings(&AppSettings::default());
        let mut scene = Scene::new();
        let root = scene.root;
        let mut ctrl =
            ChatPageController::build(Arc::clone(&social), &mut scene, root, &theme, Some(bob), None);

        // Verify: the friend keeps a pinned, verified safety number and the dialog says so.
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::MarkSafetyVerified(stored_key.clone()));
        ctrl.sync_scene(&mut scene, None, 100);
        let verified = social.friends.find(&stored_key).expect("still a friend");
        assert!(verified.verified_safety_number.is_some());
        assert!(verified.key_pinned_at.is_some());
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ShowSafetyDialog);
        ctrl.sync_scene(&mut scene, None, 200);
        let mut texts = Vec::new();
        collect_texts_vis(&scene, root, &mut texts);
        assert!(texts.iter().any(|t| t.contains("Verified on")), "{texts:?}");

        // Block: asks first, then the friend is gone and their key is blocked.
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::DismissOverlay);
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::OpenBlockConfirm(stored_key.clone()));
        ctrl.sync_scene(&mut scene, None, 300);
        let mut texts = Vec::new();
        collect_texts_vis(&scene, root, &mut texts);
        assert!(texts.iter().any(|t| t == "Block Bob?"), "{texts:?}");
        assert!(social.friends.find(&stored_key).is_some());

        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ConfirmBlockFriend(stored_key.clone()));
        ctrl.sync_scene(&mut scene, None, 400);
        assert!(social.friends.find(&stored_key).is_none());
        assert!(social.friends.is_blocked(Some(&stored_key)));
    }

    #[test]
    fn chat_ui_1to1_edit_bar_too_long_esc_and_edited_footer() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _guard = rt.enter();
        let dir = TempDir::new().unwrap();
        let bob = Friend {
            key: "k-bob".to_string(),
            name: "Bob".to_string(),
            topic: "t-bob".to_string(),
            ..Default::default()
        };
        let mut p = PlatformServices::none_in(dir.path());
        p.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));
        let mut app = AppContext::new(p, Arc::new(QueueUiDispatcher::new()));
        app.runtime_handle = Some(rt.handle().clone());
        app.settings.friends = vec![bob.clone()];
        let social = SocialContext::new_in_folder(&app, Some(dir.path().to_path_buf()));
        let _ = social.friends.ensure_me().unwrap();

        social.chats.lock().unwrap().add(
            "k-bob",
            FriendMessage {
                id: "m-edit-1".to_string(),
                mine: true,
                text: "Original hello".to_string(),
                sent: 500,
                state: ChatState::Sent,
                my_reaction: None,
                their_reaction: None,
                gif: None,
            },
            false,
        );

        let theme = HubTheme::from_settings(&AppSettings::default());
        let mut scene = Scene::new();
        let root = scene.root;
        let mut ctrl =
            ChatPageController::build(Arc::clone(&social), &mut scene, root, &theme, Some(bob), None);

        // Begin edit -> edit bar becomes visible & composer pre-filled
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::BeginEdit("m-edit-1".to_string()));
        assert!(ctrl.sync_scene(&mut scene, None, 100));
        assert!(scene.nodes.get(ctrl.edit_bar).unwrap().visible);
        assert_eq!(ctrl.composer_text, "Original hello");

        // Over-limit shows "Too long"
        let huge = "a".repeat(ChatText::MAX_BYTES + 20);
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ComposerChanged(huge));
        assert!(ctrl.sync_scene(&mut scene, None, 150));
        let mut too_long_texts = Vec::new();
        collect_texts_vis(&scene, root, &mut too_long_texts);
        assert!(too_long_texts.iter().any(|t| t == "Too long"));

        // Esc / CancelEdit clears edit bar and composer
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::CancelEdit);
        assert!(ctrl.sync_scene(&mut scene, None, 200));
        assert!(!scene.nodes.get(ctrl.edit_bar).unwrap().visible);
        assert!(ctrl.composer_text.is_empty());

        // Edit cleanly and submit -> ChatStore updated & footer shows "Edited · Sent"
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::BeginEdit("m-edit-1".to_string()));
        assert!(ctrl.sync_scene(&mut scene, None, 250));
        ctrl.set_composer_input_text(&mut scene, "Updated hello");
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::ComposerChanged("Updated hello".to_string()));
        ctrl.events
            .lock()
            .unwrap()
            .push_back(ChatUiEvent::SubmitComposer);
        assert!(ctrl.sync_scene(&mut scene, None, 300));
        assert!(!scene.nodes.get(ctrl.edit_bar).unwrap().visible);
        assert_eq!(
            social.chats.lock().unwrap().with("k-bob")[0].text,
            "Updated hello"
        );
        let mut updated_texts = Vec::new();
        collect_texts_vis(&scene, root, &mut updated_texts);
        assert!(updated_texts.iter().any(|t| t == "Updated hello"));
        assert!(updated_texts.iter().any(|t| t == "Edited · Sent"));
    }
}

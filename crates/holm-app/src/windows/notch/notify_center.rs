//! Notification center, `Inbox`, live status rows, popups, privacy dots,
//! downloads, USB drives, disk space, VPN/outage, screenshots, calls, dictation,
//! clipboard auto-wipe, caps lock, countdown timer, and update badge (`Holm.App/Inbox.cs`,
//! `NotchWindow.Popups.cs`, `NotchWindow.Live.cs`, `NotchWindow.Privacy.cs`,
//! `NotchWindow.Countdown.cs`, `NotchWindow.Downloads.cs`, `NotchWindow.Updates.cs`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use holm_core::notify::{
    BadgeCounter, ChatMessage, Download, DownloadEvent, DownloadWatcher, FolderWait, Messengers,
    NotificationBadges,
};
use holm_core::security::SecurityGuards;
use holm_core::settings::{AppSettings, ReadToast};
use holm_core::system::{
    CallPause, DiskSpace, NetAdapter, Outage, QuietHours, SensorUse,
    VpnNames,
};
use holm_core::tools::clipboard::ClipboardWipe;
use holm_core::tools::countdown::Countdown;
use holm_core::updates::UpdateRelease;
use holm_platform::{
    NotificationSnapshot, PlatformServices, RemovableDrive, SensorActivity, SystemNotification,
    UiDispatcher,
};
use holm_ui::display_list::Brush;
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    BatteryGlyph, Color32, DirtyFlags, GifPlayer, Look, MotionScheduler, NodeId, NodeKind, NotchButton,
    NotchButtonContent, Scene, TextureId, TextureStore, UpdateBadge,
};
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;

use crate::windows::notch::ai_wings::{FittedPill, set_text_color, wire_notch_button};
use crate::l10n::L10n;
use crate::windows::notch::home::clear_children;

/// Handy's purple: the dictation pill's dot and microphone.
const DICTATION_PURPLE: Color32 = Color32(0xFF9B_8CFF);

/// `PulseNotch` defaults for a peek, and the softer one for a volume step.
pub const PULSE_PEEK: (f64, f64, f64) = (28.0, 16.0, 0.08);
pub const PULSE_VOLUME: (f64, f64, f64) = (16.0, 10.0, 0.04);

/// Maximum remembered read toast IDs (`Inbox.ReadCap = 256` in C#).
pub const INBOX_READ_CAP: usize = 256;

/// How long the closed-notch badge pop stays up (`1.5s`).
pub const BADGE_POP_SECONDS: f64 = 1.5;

/// Default auto-dismiss timeout for `ShowPeek` / `ShowMessage` (`3.6s`).
pub const POPUP_TIMEOUT_SECONDS: f64 = 3.6;

/// A message stays out long enough to read a line (`ShowMessage`: 5 s).
pub const MESSAGE_SECONDS: f64 = 5.0;

/// Volume OSD auto-dismiss timeout (`1.6s`).
pub const VOLUME_TIMEOUT_SECONDS: f64 = 1.6;

/// Outage grace timer interval (`Outage.Grace + 100ms` = `2.1s`).
pub const OUTAGE_GRACE_SECONDS: f64 = 2.1;

/// Local notification-center gated timer IDs (distinct from `crate::state::timers` 1..=12).
pub mod notify_timers {
    pub const BADGE_POP: u64 = 101;
    pub const POPUP_AUTO: u64 = 102;
    pub const COUNTDOWN_TICK: u64 = 103;
    pub const CLIP_WIPE: u64 = 104;
    pub const OUTAGE_GRACE: u64 = 105;
    pub const TASK_AUTO_HIDE: u64 = 106;
    /// A messenger's badge went up: its count pops out 1.5 s later (`Inbox._badgePop`).
    pub const BADGE_COUNT_POP: u64 = 107;
}

/// Entry in the unified notification inbox (`Holm.App/Inbox.cs`): one unread message, or the
/// count of a messenger's badge that no notification explains (`is_badge`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxItem {
    pub id: String,
    pub toast_id: Option<u32>,
    /// The messenger's key (`whatsapp`, …), or another app's id or name.
    pub app: String,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub count: u32,
    pub time: Timestamp,
    pub is_badge: bool,
    /// From a browser: the messenger's site, opened instead of the app.
    pub site: Option<String>,
}

/// What one look at the system's notifications changed (`Changed` and `OtherArrived` in C#).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InboxUpdate {
    /// The list of unread messages changed.
    pub changed: bool,
    /// A message that just came in and pops out.
    pub arrived: Option<ChatMessage>,
    /// Another app's notification (every app on): the newest of a burst. It only pops out.
    pub other: Option<ChatMessage>,
}

/// Which messages are unread (`Holm.App/Inbox.cs`). A notification counts as unread until you
/// look at its app or click it in the notch; a messenger's icon badge adds the messages it has no
/// notification for, and its rising number pops out as "1 unread message" when no notification
/// says more. Nothing is ever removed or changed in the system.
#[derive(Debug, Clone, Default)]
pub struct Inbox {
    read_order: VecDeque<u32>,
    read_set: HashSet<u32>,
    /// `None`: a notification from another app.
    seen: HashMap<u32, Option<ChatMessage>>,
    watching_since: Option<Timestamp>,
    app_ids: HashMap<String, String>,
    counts: HashMap<String, BadgeCounter>,
    count_times: HashMap<String, Timestamp>,
    badge_revisions: HashMap<String, String>,
    pending_badge_pops: HashSet<String>,
    badge_pop_due: bool,
    /// Unread notifications, oldest first.
    toasts: Vec<ChatMessage>,
    /// Unread messages of the messengers that are switched on, oldest first.
    messages: Vec<ChatMessage>,
    items: Vec<InboxItem>,
}

pub fn is_messenger_popup_muted(app_id: &str, app_name: &str, settings: &AppSettings) -> bool {
    if !settings.teams_popups
        && (Messengers::is_teams(Some(app_id)) || Messengers::is_teams(Some(app_name)))
    {
        return true;
    }
    !settings.spotify_popups
        && (Messengers::is_spotify(Some(app_id)) || Messengers::is_spotify(Some(app_name)))
}

/// Converts a `jiff::Timestamp` to .NET `DateTimeOffset.UtcTicks` (100ns ticks since 0001-01-01).
pub fn timestamp_to_dotnet_ticks(ts: Timestamp) -> i64 {
    const UNIX_EPOCH_DOTNET_TICKS: i64 = 621_355_968_000_000_000;
    UNIX_EPOCH_DOTNET_TICKS + ts.as_second() * 10_000_000 + (ts.subsec_nanosecond() as i64) / 100
}

fn receipt_of(message: &ChatMessage) -> ReadToast {
    ReadToast {
        id: message.id,
        app: message.app.clone(),
        utc_ticks: timestamp_to_dotnet_ticks(message.time),
    }
}

impl Inbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start_watching(&mut self, since: Timestamp) {
        self.watching_since = Some(since);
    }

    pub fn watching_since(&self) -> Option<Timestamp> {
        self.watching_since
    }

    /// Watching stopped: forget everything.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether a messenger is switched on: neither its key nor its name is in `muted`.
    fn shown(app: &str, muted: &[String]) -> bool {
        let name = Messengers::get(app).map(|m| m.name);
        !muted.iter().map(|m| m.trim()).any(|m| {
            !m.is_empty() && (m.eq_ignore_ascii_case(app) || name.is_some_and(|n| m.eq_ignore_ascii_case(n)))
        })
    }

    /// Takes one look at the system's notifications and badges (`Apply`); `saved_read` are the
    /// receipts of messages read before a restart.
    pub fn apply_snapshot(
        &mut self,
        snap: &NotificationSnapshot,
        every_app: bool,
        muted: &[String],
        saved_read: &[ReadToast],
    ) -> InboxUpdate {
        let mut update = InboxUpdate::default();
        let mut arrived = None;
        if let Some(toasts) = snap.toasts.as_ref() {
            (arrived, update.other) = self.read_toasts(toasts, every_app, muted, saved_read);
        }
        if let Some(badges) = snap.badges.as_ref()
            && Messengers::all().iter().any(|m| Self::shown(m.key, muted))
        {
            self.read_badges(badges, arrived.as_ref(), snap.revisions.as_ref(), muted);
        }
        (update.changed, update.arrived) = self.publish(arrived, false, muted);
        update
    }

    /// [`Self::apply_snapshot`] without read receipts: whether anything new arrived.
    pub fn apply(&mut self, snap: &NotificationSnapshot, every_app: bool, muted: &[String]) -> bool {
        let update = self.apply_snapshot(snap, every_app, muted, &[]);
        update.arrived.is_some() || update.other.is_some()
    }

    fn read_toasts(
        &mut self,
        all: &[SystemNotification],
        every_app: bool,
        muted: &[String],
        saved_read: &[ReadToast],
    ) -> (Option<ChatMessage>, Option<ChatMessage>) {
        let mut unread = Vec::new();
        let mut present = HashSet::new();
        let (mut arrived, mut other): (Option<ChatMessage>, Option<ChatMessage>) = (None, None);
        for n in all {
            let id = n.id;
            present.insert(id);
            let app_id = n.app_id.as_deref().filter(|a| !a.is_empty());
            let name = if app_id.is_none() { n.app_name.as_deref() } else { None };
            let latest = Messengers::parse(app_id, name, n.lines.iter().map(|l| Some(l.as_str())), id, n.time);
            let live = self.watching_since.is_some_and(|since| n.time >= since);
            if latest.is_none()
                && every_app
                && live
                && !self.seen.contains_key(&id)
                && let Some(any) = Self::pop(app_id, n.app_name.as_deref(), &n.lines, id, n.time)
                && other.as_ref().is_none_or(|o| any.time >= o.time)
            {
                other = Some(any);
            }
            let previous = self.seen.get(&id).cloned();
            let seen = previous.is_some();
            let mut message = previous.flatten();
            let same = |a: &ChatMessage, b: &ChatMessage| {
                a.app == b.app && a.time == b.time && a.title == b.title && a.text == b.text
            };
            let differs = !seen
                || match (&latest, &message) {
                    (Some(a), Some(b)) => !same(a, b),
                    (None, None) => false,
                    _ => true,
                };
            if differs {
                self.seen.insert(id, latest.clone());
                // The system can replace an existing notification using the same id.
                self.unmark_read_toast(id);
                message = latest;
                if let Some(m) = message.as_ref() {
                    // A browser's id doesn't open the messenger.
                    if m.site.is_none() && SecurityGuards::is_safe_app_id(app_id) {
                        self.app_ids.insert(m.app.clone(), app_id.unwrap_or_default().to_string());
                    }
                    // The notification center may arrive after one or more badge-only snapshots.
                    let receipt = receipt_of(m);
                    if !seen
                        && saved_read.iter().any(|r| {
                            r.id == receipt.id
                                && r.app.eq_ignore_ascii_case(&receipt.app)
                                && r.utc_ticks == receipt.utc_ticks
                        })
                    {
                        self.record_read_toast(id);
                    } else if live
                        && Self::shown(&m.app, muted)
                        && arrived.as_ref().is_none_or(|a| m.time >= a.time)
                    {
                        arrived = Some(m.clone());
                    }
                }
            }
            if let Some(m) = message
                && !self.read_set.contains(&id)
            {
                unread.push(m);
            }
        }
        self.seen.retain(|id, _| present.contains(id));
        self.read_set.retain(|id| present.contains(id));
        self.read_order.retain(|id| present.contains(id));
        // The system can expire a notification while its message is still unread: keep it until
        // the messenger is opened or its row is clicked.
        unread.extend(
            self.toasts
                .iter()
                .filter(|m| !present.contains(&m.id) && !self.read_set.contains(&m.id))
                .cloned(),
        );
        unread.retain(|m| !self.read_set.contains(&m.id));
        unread.sort_by_key(|m| m.time);
        self.toasts = unread;
        (arrived, other)
    }

    fn read_badges(
        &mut self,
        badges: &HashMap<String, String>,
        arrived: Option<&ChatMessage>,
        revisions: Option<&HashMap<String, String>>,
        muted: &[String],
    ) {
        let now = Timestamp::now();
        for app in Messengers::all().iter().filter(|a| Self::shown(a.key, muted)) {
            let key = app.key;
            let of_app = |id: &str| Messengers::for_app(Some(id), None).is_some_and(|m| m.key == key);
            let count = match NotificationBadges::count_for(badges.iter(), app) {
                Some(count) => count,
                // A badge row can go when an app clears its count. A glyph carries no number:
                // keep waiting for one.
                None if badges.keys().any(|id| of_app(id)) || !self.counts.contains_key(key) => {
                    continue;
                }
                None => 0,
            };
            if !self.app_ids.contains_key(key)
                && let Some(badge_id) = badges
                    .keys()
                    .filter(|id| of_app(id) && SecurityGuards::is_safe_app_id(Some(id)))
                    .min()
            {
                self.app_ids.insert(key.to_string(), badge_id.clone());
            }
            let revision = revisions.map_or_else(String::new, |all| {
                let mut parts: Vec<(&String, &String)> = all.iter().filter(|(id, _)| of_app(id)).collect();
                parts.sort_by_key(|(id, _)| id.to_lowercase());
                parts.iter().map(|(id, rev)| format!("{id}:{rev}")).collect::<Vec<_>>().join("|")
            });
            let refreshed = !revision.is_empty()
                && self.badge_revisions.get(key).is_some_and(|previous| *previous != revision);
            if !revision.is_empty() {
                self.badge_revisions.insert(key.to_string(), revision);
            } else if count == 0 {
                self.badge_revisions.remove(key);
            }
            let counter = self.counts.entry(key.to_string()).or_default();
            let before = counter.count();
            let up = counter.update(count, refreshed);
            if before.is_none() || up {
                self.count_times.insert(key.to_string(), now);
            }
            if before.is_some_and(|b| b > 0) && count == 0 {
                self.mark_toasts_read(Some(key), None);
                self.pending_badge_pops.remove(key);
            }
            if arrived.is_some_and(|a| a.app == key) {
                self.pending_badge_pops.remove(key);
            } else if up {
                // An app's number went up: wait a moment for its notification, which says who
                // wrote what.
                self.pending_badge_pops.insert(key.to_string());
                self.badge_pop_due = true;
            }
        }
    }

    /// Whether a badge number went up since the last call: the window waits 1.5 s, then calls
    /// [`Self::pop_badge_count`].
    pub fn take_badge_pop_due(&mut self) -> bool {
        std::mem::take(&mut self.badge_pop_due)
    }

    /// The wait after a badge went up is over: its "1 unread message" pops out unless a
    /// notification came in meanwhile.
    pub fn pop_badge_count(&mut self, muted: &[String]) -> InboxUpdate {
        let (changed, arrived) = self.publish(None, true, muted);
        InboxUpdate {
            changed,
            arrived,
            other: None,
        }
    }

    /// You've seen them (the app is in front, or you clicked them): clears that app's messages,
    /// or all with `None` (`MarkRead`), and keeps receipts in `saved_read`. Returns whether the
    /// list changed and whether `saved_read` did.
    pub fn mark_read(
        &mut self,
        app: Option<&str>,
        muted: &[String],
        saved_read: Option<&mut Vec<ReadToast>>,
    ) -> (bool, bool) {
        let (mut any, saved) = self.mark_toasts_read(app, saved_read);
        for (key, counter) in self.counts.iter_mut().filter(|(k, _)| app.is_none_or(|a| a == k.as_str())) {
            if counter.unread() > 0 {
                counter.mark_seen();
                any = true;
            }
            self.pending_badge_pops.remove(key);
        }
        if any {
            self.publish(None, false, muted);
        }
        (any, saved)
    }

    fn mark_toasts_read(&mut self, app: Option<&str>, mut saved_read: Option<&mut Vec<ReadToast>>) -> (bool, bool) {
        let (mut any, mut save) = (false, false);
        let hits: Vec<ChatMessage> = self
            .toasts
            .iter()
            .filter(|m| app.is_none_or(|a| m.app == a))
            .cloned()
            .collect();
        for message in &hits {
            self.record_read_toast(message.id);
            any = true;
            if let Some(list) = saved_read.as_deref_mut() {
                let receipt = receipt_of(message);
                if !list.contains(&receipt) {
                    list.push(receipt);
                    save = true;
                }
            }
        }
        if save && let Some(list) = saved_read {
            let over = list.len().saturating_sub(INBOX_READ_CAP);
            list.drain(0..over);
        }
        let read = &self.read_set;
        self.toasts.retain(|m| !read.contains(&m.id));
        (any, save)
    }

    /// A messenger was switched on or off.
    pub fn refilter(&mut self, muted: &[String]) -> bool {
        self.publish(None, false, muted).0
    }

    /// Builds the list from unread notifications and numeric badges (`Publish`). Returns whether
    /// it changed, and the message that pops out.
    fn publish(
        &mut self,
        mut arrived: Option<ChatMessage>,
        pop_badge_count: bool,
        muted: &[String],
    ) -> (bool, Option<ChatMessage>) {
        let mut list: Vec<ChatMessage> = self
            .toasts
            .iter()
            .filter(|m| Self::shown(&m.app, muted))
            .cloned()
            .collect();
        let mut count_messages = Vec::new();
        for app in Messengers::all().iter().filter(|a| Self::shown(a.key, muted)) {
            let from_badge = self.counts.get(app.key).map_or(0, BadgeCounter::unread);
            let with_text = list.iter().filter(|m| m.app == app.key).count() as i32;
            if from_badge > with_text {
                let text = if from_badge == 1 {
                    L10n::t("1 unread message")
                } else {
                    L10n::format_str("{0} unread messages", &[from_badge.to_string().as_str()])
                };
                let count_only = ChatMessage {
                    id: 0,
                    app: app.key.to_string(),
                    title: app.name.to_string(),
                    text,
                    time: self.count_times.get(app.key).copied().unwrap_or_else(Timestamp::now),
                    count_only: true,
                    count: from_badge - with_text,
                    site: None,
                };
                count_messages.push(count_only.clone());
                list.push(count_only);
            }
        }
        list.sort_by_key(|m| m.time);
        if pop_badge_count {
            arrived = count_messages
                .into_iter()
                .filter(|m| self.pending_badge_pops.contains(&m.app))
                .max_by_key(|m| m.time);
            self.pending_badge_pops.clear();
        }
        let changed = arrived.is_some()
            || list.len() != self.messages.len()
            || list.iter().zip(&self.messages).any(|(a, b)| {
                a.id != b.id || a.app != b.app || a.count != b.count || a.count_only != b.count_only
            });
        self.messages = list;
        let mut items: Vec<InboxItem> = self.messages.iter().map(|m| self.item_of(m)).collect();
        items.reverse();
        self.items = items;
        (changed, arrived)
    }

    /// The pop-out for any app's notification: its first line as the title, the rest as the text.
    pub fn pop(
        app_id: Option<&str>,
        name: Option<&str>,
        lines: &[String],
        id: u32,
        time: Timestamp,
    ) -> Option<ChatMessage> {
        let words: Vec<&str> = lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        let name = name.filter(|n| !n.trim().is_empty());
        let app = app_id.filter(|a| !a.trim().is_empty()).or(name)?;
        let title = words.first().copied().or(name)?.to_string();
        let mut text = words.iter().skip(1).copied().collect::<Vec<_>>().join(" · ");
        if text.chars().count() > 200 {
            text = text.chars().take(200).collect::<String>() + "…";
        }
        Some(ChatMessage {
            id,
            app: app.to_string(),
            title,
            text,
            time,
            count_only: false,
            count: 1,
            site: None,
        })
    }

    /// The row or pop-out for a message.
    pub fn item_of(&self, m: &ChatMessage) -> InboxItem {
        InboxItem {
            id: if m.count_only {
                format!("badge:{}", m.app)
            } else {
                format!("toast:{}", m.id)
            },
            toast_id: (!m.count_only).then_some(m.id),
            app: m.app.clone(),
            app_id: self.app_id_of(&m.app).unwrap_or(&m.app).to_string(),
            app_name: Messengers::get(&m.app).map_or_else(|| m.app.clone(), |a| a.name.to_string()),
            title: m.title.clone(),
            body: m.text.clone(),
            count: m.count.max(1) as u32,
            time: m.time,
            is_badge: m.count_only,
            site: m.site.clone(),
        }
    }

    /// Unread messages, oldest first.
    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    /// Whether `app` has unread messages.
    pub fn has_messages_of(&self, app: &str) -> bool {
        self.messages.iter().any(|m| m.app == app)
    }

    /// The number of unread messages (`UnreadCount`).
    pub fn unread_count(&self) -> usize {
        self.messages.iter().map(|m| m.count.max(0) as usize).sum()
    }

    /// Unread messages, newest first.
    pub fn items(&self) -> &[InboxItem] {
        &self.items
    }

    /// The app id the system reported for a messenger's notifications or badge, for its logo
    /// and to open it.
    pub fn app_id_of(&self, app: &str) -> Option<&str> {
        self.app_ids.get(app).map(String::as_str)
    }

    pub fn is_read_toast(&self, tid: u32) -> bool {
        self.read_set.contains(&tid)
    }

    pub fn remembered_read_count(&self) -> usize {
        self.read_order.len()
    }

    fn unmark_read_toast(&mut self, tid: u32) {
        if self.read_set.remove(&tid) {
            self.read_order.retain(|&id| id != tid);
        }
    }

    fn record_read_toast(&mut self, tid: u32) {
        if self.read_set.insert(tid) {
            self.read_order.push_back(tid);
            while self.read_order.len() > INBOX_READ_CAP {
                if let Some(oldest) = self.read_order.pop_front() {
                    self.read_set.remove(&oldest);
                }
            }
        }
    }
}

/// One app's messages in the open notch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageGroup {
    pub app: String,
    pub title: String,
    pub text: String,
    pub count: i32,
    pub latest_time: Timestamp,
    /// The newest message with text, else the newest: what the row shows and opens.
    pub display: InboxItem,
}

/// A badge count, at most "99+".
fn count_text(count: usize) -> String {
    if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    }
}

/// Active notification-center actions surfaced to `NotchWindow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyAction {
    OpenApp(String),
    /// A message row was clicked: open its app or site and mark the app read (`OpenMessage`).
    OpenMessage(InboxItem),
    /// A row's close button: that app's messages are read.
    MarkAppRead(String),
    RevealPath(PathBuf),
    OpenStorage,
    DismissPopup,
    ClearAllNotifications,
    EjectDrive(String),
    ToggleMicMute,
    TimerStartPause,
    TimerReset,
    TimerAddMinute,
    OpenUpdater,
    /// The update row: download and restart (Windows) or open the release page.
    InstallUpdate,
    /// The update row's close button: hidden until a newer version comes.
    DismissUpdate,
    TriggerOcr(PathBuf),
    TaskButton(usize),
    TaskExtraButton,
    /// The picture on a task card (a screenshot): open it.
    TaskPicture,
}

/// All retained `holm_ui::NodeId`s owned by `NotifyCenterController`.
#[derive(Debug, Clone, Copy)]
pub struct NotifyNodes {
    pub badge_view: NodeId,
    pub badge_pill: NodeId,
    pub badge_label: NodeId,
    pub badge_logos: NodeId,
    pub update_badge: NodeId,

    pub message_view: NodeId,
    pub message_logo: NodeId,
    pub message_title: NodeId,
    pub message_body: NodeId,
    pub message_action: NodeId,

    pub download_view: NodeId,
    pub download_label: NodeId,
    pub download_detail: NodeId,
    pub download_fill: NodeId,

    pub call_view: NodeId,
    pub call_pill: crate::windows::notch::call::CallPill,

    pub dictation_view: NodeId,
    pub dictation_label: NodeId,
    pub dictation_dot: NodeId,

    pub volume_view: NodeId,
    pub volume_icon: NodeId,
    pub volume_label: NodeId,
    pub volume_fill: NodeId,

    pub peek_view: NodeId,
    pub peek_title: NodeId,
    pub peek_subtitle: NodeId,
    pub peek_icon: NodeId,
    pub peek_battery: NodeId,

    pub task_view: NodeId,
    pub task_thumb_circle: NodeId,
    pub task_thumb_glyph: NodeId,
    pub task_gif_node: NodeId,
    pub task_picture_node: NodeId,
    pub task_title: NodeId,
    pub task_detail: NodeId,
    pub task_progress_track: NodeId,
    pub task_progress_fill: NodeId,
    pub task_extra_btn: NodeId,
    pub task_secondary_btn: NodeId,
    pub task_primary_btn: NodeId,

    pub timer_view: NodeId,
    pub timer_candle: NodeId,
    pub timer_label: NodeId,
    pub timer_sub: NodeId,

    pub privacy_host: NodeId,
    pub cam_dot: NodeId,
    pub mic_dot: NodeId,

    pub live_host: NodeId,
    pub quiet_note: NodeId,
    pub clear_btn_node: NodeId,
    pub timer_row_label: NodeId,
    pub timer_row_candle: NodeId,
    pub timer_row_toggle_node: NodeId,
    pub timer_row_reset_node: NodeId,
    pub timer_row_plus_node: NodeId,
    pub status_summary: NodeId,
    pub dynamic_rows: NodeId,
}

#[derive(Debug, Clone)]
pub struct DownloadSummary {
    pub name: String,
    pub bytes: i64,
    pub bytes_per_second: f64,
    pub finished_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct PeekState {
    pub title: String,
    /// The value on the right ("80%", "after 2 min").
    pub subtitle: String,
    pub until_s: f64,
    pub look: PeekLook,
}

/// What a peek shows beside its words (`ShowPeek`'s glyph, brushes and battery).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PeekLook {
    pub glyph: Option<char>,
    pub glyph_color: Option<Color32>,
    pub value_color: Option<Color32>,
    /// The value in the dim colour (`Dim`), when it only adds a detail.
    pub value_dim: bool,
    /// A battery glyph after the value: its level and whether it charges.
    pub battery: Option<(i32, bool)>,
}

impl PeekLook {
    pub const GREEN: Color32 = Color32(0xFF30_D158);
    pub const RED: Color32 = Color32(0xFFFF_453A);

    pub fn glyph(glyph: char) -> Self {
        Self {
            glyph: Some(glyph),
            ..Self::default()
        }
    }
}

/// The line's room: a sentence alone may use the whole width (`_peekText.MaxWidth`).
const PEEK_TEXT_WIDTH: f32 = 170.0;
const PEEK_SENTENCE_WIDTH: f32 = 260.0;

fn peek_title_style(max_width: f32) -> Style {
    Style {
        flex_shrink: 1.0,
        min_size: Size {
            width: length(0.0),
            height: auto(),
        },
        max_size: Size {
            width: length(max_width),
            height: auto(),
        },
        ..Default::default()
    }
}

#[derive(Debug, Clone)]
pub struct TaskBannerState {
    pub tag: String,
    pub title: String,
    pub detail: String,
    pub primary_label: Option<String>,
    pub secondary_label: Option<String>,
    pub extra_label: Option<String>,
    pub progress: Option<f32>,
    pub gif_url: Option<String>,
    pub icon_glyph: Option<char>,
    pub until_s: Option<f64>,
    pub auto_hide_s: Option<f64>,
    pub shown_at_s: f64,
    pub active: bool,
}

/// Controller for `Inbox`, live status rows, popups, privacy dots, downloads,
/// USB drives, disk space, VPN/outage, screenshots, calls, dictation, volume OSD,
/// caps lock, clipboard wipe, countdown timer, and update badge.
pub struct NotifyCenterController {
    pub inbox: Inbox,
    pub messenger_badges: BadgeCounter,
    pub countdown: Option<Countdown>,
    pub clipboard_wipe: ClipboardWipe,
    pub active_call: Option<SensorUse>,
    pub call_pause: CallPause,
    pub outage: Outage,
    pub disk_warned: bool,

    pub badge_pop_until_s: f64,
    pub volume_until_s: f64,
    pub volume_level: f32,
    pub volume_muted: bool,
    pub popup_message: Option<InboxItem>,
    pub message_until_s: f64,
    pub peek: Option<PeekState>,
    pub task: Option<TaskBannerState>,
    pub download_popup: Option<DownloadSummary>,
    pub download_until_s: f64,
    pub active_downloads: Vec<Download>,
    pub finished_downloads: Vec<(String, PathBuf)>,
    pub recent_screenshots: Vec<PathBuf>,
    pub usb_drives: Vec<RemovableDrive>,
    pub usb_eject_error: Option<String>,
    pub low_disk_gb: Option<f64>,
    pub active_vpns: Vec<String>,
    pub online: bool,
    pub quiet_active: bool,
    pub quiet_hours_enabled: bool,
    pub quiet_from: String,
    pub quiet_until: String,
    pub quiet_vips: Vec<String>,
    pub quiet_time_override: Option<(u8, u8)>,
    pub connectivity_enabled: bool,
    outage_grace_arm_needed: bool,
    pending_outage_peek: Option<(String, String, f64)>,
    pub caps_on: bool,
    pub dictation_listening: bool,
    pub sensor_activities: Vec<SensorActivity>,
    pub cam_active: bool,
    pub mic_active: bool,
    pub mic_muted: bool,
    pub foreground_browser: bool,
    pub foreground_fullscreen: bool,
    pub available_update: Option<UpdateRelease>,
    /// While the update downloads: its percent and what the row says.
    pub update_install: Option<(i32, String)>,
    /// A bounce for the notch if it shows the same pop-out kind as before: (width, height, scale)
    /// velocities. The next layout takes it.
    pub pulse_due: Option<(f64, f64, f64)>,
    update_row_status: Option<NodeId>,

    download_watcher: Option<DownloadWatcher>,
    pending_dl_events: Arc<Mutex<Vec<DownloadEvent>>>,
    pending_actions: Arc<Mutex<Vec<NotifyAction>>>,
    last_chat_message: Option<ChatMessage>,
    /// The messenger in front (`AppInFront`), read with the fullscreen check: its messages
    /// aren't unread.
    pub front_app: Option<&'static str>,
    /// Other apps' icons from the system, decoded and waiting for the texture store.
    pending_icons: Vec<(String, Option<crate::image_security::DecodedImage>)>,
    icon_textures: HashMap<String, Option<TextureId>>,
    /// The app whose message row the pointer is over: its close button shows in the count's place.
    hovered_row: Arc<Mutex<Option<String>>>,
    message_rows: Vec<(String, NodeId, NodeId)>,
    last_logos_key: Option<(Vec<String>, Option<String>, [NodeId; 3])>,

    pub nodes: Option<NotifyNodes>,
    update_badge_ctrl: Option<UpdateBadge>,
    task_primary_ctrl: Option<NotchButton>,
    task_secondary_ctrl: Option<NotchButton>,
    task_extra_ctrl: Option<NotchButton>,
    timer_toggle_ctrl: Option<NotchButton>,
    last_timer_toggle_label: Option<&'static str>,
    clear_btn_ctrl: Option<NotchButton>,
    on_task_extra: Option<Arc<dyn Fn() + Send + Sync>>,
    on_task_action: Option<Arc<dyn Fn(String, usize) + Send + Sync>>,
    task_gif: Option<GifPlayer>,
    retired_task_gifs: Vec<GifPlayer>,
    task_gif_bound: bool,
    /// A picture in place of the card's icon (a screenshot's thumbnail).
    pub task_picture: Option<holm_ui::TextureId>,
    /// Winter's Timer candle in place of nothing beside the time (`RefreshTimerCandle`).
    pub timer_candle: bool,
    pub notch_hovered: bool,
    /// The call that the pill's logo shows.
    call_logo_key: Option<String>,
    status_rows: Option<crate::windows::notch::call::StatusRows>,
    /// Whether the system lets Holm read and set the microphone's mute.
    pub mic_mute_known: bool,
    last_dynamic_rows_key: Option<DynamicRowsSnapshotKey>,
}

#[derive(Clone, PartialEq, Eq)]
struct DynamicRowsSnapshotKey {
    items: Vec<(String, String, String, String, String)>,
    usb_drives: Vec<(String, String, String)>,
    sensors: Vec<(bool, String)>,
    active_dl: Option<String>,
    finished_dl: Option<(String, PathBuf)>,
    update_tag: Option<(String, bool)>,
    ink: u32,
    dim_notch: u32,
    accent: u32,
    instrument: bool,
    font_key: String,
}

impl Default for NotifyCenterController {
    fn default() -> Self {
        Self::new()
    }
}

fn hidden_overlay_style() -> Style {
    Style {
        position: Position::Absolute,
        inset: taffy::Rect {
            left: length(0.0),
            right: length(0.0),
            top: length(0.0),
            bottom: length(0.0),
        },
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        justify_content: JustifyContent::SPACE_BETWEEN,
        padding: taffy::Rect {
            left: length(14.0),
            right: length(14.0),
            top: length(4.0),
            bottom: length(4.0),
        },
        gap: Size {
            width: length(8.0),
            height: length(0.0),
        },
        display: Display::None,
        ..Default::default()
    }
}

fn text_style(look: &Look, size: f32, weight: u16, color: Color32) -> TextStyle {
    TextStyle {
        font_family: look.font_key().to_string(),
        font_size: size,
        weight,
        color,
        trimming: TextTrimming::CharacterEllipsis,
        ..TextStyle::default()
    }
}

fn single_line_text_style(look: &Look, size: f32, weight: u16, color: Color32) -> TextStyle {
    TextStyle {
        max_lines: Some(1),
        ..text_style(look, size, weight, color)
    }
}

impl NotifyCenterController {
    pub fn new() -> Self {
        Self {
            inbox: Inbox::new(),
            messenger_badges: BadgeCounter::new(),
            countdown: None,
            clipboard_wipe: ClipboardWipe::new(),
            active_call: None,
            call_pause: CallPause::new(),
            outage: Outage::new(),
            disk_warned: false,
            badge_pop_until_s: 0.0,
            volume_until_s: 0.0,
            volume_level: 0.5,
            volume_muted: false,
            popup_message: None,
            message_until_s: 0.0,
            peek: None,
            task: None,
            download_popup: None,
            download_until_s: 0.0,
            active_downloads: Vec::new(),
            finished_downloads: Vec::new(),
            recent_screenshots: Vec::new(),
            usb_drives: Vec::new(),
            usb_eject_error: None,
            low_disk_gb: None,
            active_vpns: Vec::new(),
            online: true,
            quiet_active: false,
            quiet_hours_enabled: false,
            quiet_from: "22:00".to_string(),
            quiet_until: "07:00".to_string(),
            quiet_vips: Vec::new(),
            quiet_time_override: None,
            connectivity_enabled: true,
            outage_grace_arm_needed: false,
            pending_outage_peek: None,
            caps_on: false,
            dictation_listening: false,
            sensor_activities: Vec::new(),
            cam_active: false,
            mic_active: false,
            mic_muted: false,
            foreground_browser: false,
            foreground_fullscreen: false,
            available_update: None,
            update_install: None,
            pulse_due: None,
            update_row_status: None,
            download_watcher: None,
            pending_dl_events: Arc::new(Mutex::new(Vec::new())),
            pending_actions: Arc::new(Mutex::new(Vec::new())),
            last_chat_message: None,
            front_app: None,
            pending_icons: Vec::new(),
            icon_textures: HashMap::new(),
            hovered_row: Arc::new(Mutex::new(None)),
            message_rows: Vec::new(),
            last_logos_key: None,
            nodes: None,
            update_badge_ctrl: None,
            task_primary_ctrl: None,
            task_secondary_ctrl: None,
            task_extra_ctrl: None,
            timer_toggle_ctrl: None,
            last_timer_toggle_label: None,
            clear_btn_ctrl: None,
            on_task_extra: None,
            on_task_action: None,
            task_gif: None,
            retired_task_gifs: Vec::new(),
            task_gif_bound: false,
            task_picture: None,
            timer_candle: false,
            notch_hovered: false,
            call_logo_key: None,
            status_rows: None,
            mic_mute_known: false,
            last_dynamic_rows_key: None,
        }
    }

    pub fn take_actions(&self) -> Vec<NotifyAction> {
        std::mem::take(
            &mut *self
                .pending_actions
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    pub fn push_action(&self, action: NotifyAction) {
        self.pending_actions
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(action);
    }

    pub fn start_download_watcher(
        &mut self,
        folder: PathBuf,
        folder_wait: Option<FolderWait>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) {
        let watcher = DownloadWatcher::new(folder);
        if let Some(wait) = folder_wait {
            watcher.set_folder_wait(wait);
        }
        let queue = Arc::clone(&self.pending_dl_events);
        watcher.on_event(move |ev| {
            queue.lock().unwrap_or_else(|p| p.into_inner()).push(ev);
            dispatcher.post(Box::new(|| {}));
        });
        watcher.start();
        self.download_watcher = Some(watcher);
    }

    pub fn stop_download_watcher(&mut self) {
        if let Some(w) = self.download_watcher.take() {
            w.stop();
        }
    }

    pub fn drain_download_events(
        &mut self,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let events: Vec<DownloadEvent> = {
            let mut guard = self
                .pending_dl_events
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *guard)
        };
        let any = !events.is_empty();
        for ev in events {
            self.handle_download_event(ev, platform, now_s, motion);
        }
        any
    }

    pub fn handle_download_event(
        &mut self,
        ev: DownloadEvent,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        match ev {
            DownloadEvent::Started(dl) | DownloadEvent::Updated(dl) => {
                if let Some(existing) = self
                    .active_downloads
                    .iter_mut()
                    .find(|d| d.temp_path == dl.temp_path)
                {
                    *existing = dl.clone();
                } else {
                    self.active_downloads.push(dl.clone());
                }
                self.download_popup = Some(DownloadSummary {
                    name: dl.name,
                    bytes: dl.bytes,
                    bytes_per_second: dl.bytes_per_second,
                    finished_path: None,
                });
                self.download_until_s = now_s + POPUP_TIMEOUT_SECONDS;
                motion.set_timer(notify_timers::POPUP_AUTO, POPUP_TIMEOUT_SECONDS, true, now_s);
            }
            DownloadEvent::Cancelled(dl) => {
                self.active_downloads
                    .retain(|d| d.temp_path != dl.temp_path);
                if self.active_downloads.is_empty()
                    && self
                        .download_popup
                        .as_ref()
                        .is_some_and(|p| p.finished_path.is_none())
                {
                    self.download_popup = None;
                }
            }
            DownloadEvent::Finished(dl, final_path) => {
                self.active_downloads
                    .retain(|d| d.temp_path != dl.temp_path);
                if platform.shell.is_screenshot(&final_path) {
                    self.on_screenshot_saved(final_path.clone(), now_s, motion);
                }
                self.finished_downloads
                    .insert(0, (dl.name.clone(), final_path.clone()));
                self.finished_downloads.truncate(6);
                // A card already showing keeps its place; a short note will do then.
                if self.is_task_active() {
                    let title = format!("{}{}", crate::l10n::L10n::t("Downloaded "), dl.name);
                    self.show_peek(&title, "", 3.0, now_s, motion);
                    self.style_peek(PeekLook::glyph('\u{E896}'));
                    return;
                }
                self.download_popup = Some(DownloadSummary {
                    name: dl.name,
                    bytes: dl.bytes,
                    bytes_per_second: 0.0,
                    finished_path: Some(final_path),
                });
                self.download_until_s = now_s + POPUP_TIMEOUT_SECONDS;
                motion.set_timer(notify_timers::POPUP_AUTO, POPUP_TIMEOUT_SECONDS, true, now_s);
            }
        }
    }

    pub fn on_screenshot_saved(
        &mut self,
        path: PathBuf,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        if !self.recent_screenshots.contains(&path) {
            self.recent_screenshots.insert(0, path.clone());
            self.recent_screenshots.truncate(5);
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Screenshot")
            .to_string();
        self.show_peek("Screenshot saved", &name, POPUP_TIMEOUT_SECONDS, now_s, motion);
    }

    /// Builds all popup subtrees inside `island_content` and live rows inside `live_section`.
    pub fn build_views(
        &mut self,
        scene: &mut Scene,
        island_content: NodeId,
        live_section: NodeId,
        look: &Look,
    ) -> NotifyNodes {
        self.message_rows.clear();
        self.last_logos_key = None;
        // 1. Badge view
        let badge_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let badge_pill = scene.add_node(
            badge_view,
            Style {
                min_size: Size {
                    width: length(20.0),
                    height: length(18.0),
                },
                padding: taffy::Rect {
                    left: length(6.0),
                    right: length(6.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFFFF_453A))),
                border: None,
                radii: [9.0; 4],
                shadow: None,
            },
        );
        let badge_label = scene.add_node(
            badge_pill,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "1",
                text_style(look, 11.0, 700, Color32::WHITE),
            ))),
        );
        // The apps that wrote, after the count (`_badgeLogoList`).
        let badge_logos = scene.add_node(
            badge_view,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(-1.0),
                    right: length(0.0),
                    top: length(0.0),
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
        if let Some(n) = scene.nodes.get_mut(badge_logos) {
            n.clip_to_bounds = true;
        }
        let update_badge_ctrl = UpdateBadge::new(crate::state::BADGE_LOGO_SIZE as f32);
        let update_badge = scene.add_node(
            badge_view,
            Style {
                size: Size {
                    width: length(crate::state::BADGE_LOGO_SIZE as f32),
                    height: length(crate::state::BADGE_LOGO_SIZE as f32),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(update_badge_ctrl)),
        );
        self.update_badge_ctrl = Some(update_badge_ctrl);

        // 2. Message toast view
        let message_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let message_logo = scene.add_node(
            message_view,
            Style {
                size: Size {
                    width: length(28.0),
                    height: length(28.0),
                },
                flex_shrink: 0.0,
                margin: taffy::Rect {
                    left: length(0.0),
                    right: length(3.0),
                    top: length(0.0),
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
        let msg_col = scene.add_node(
            message_view,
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
                    height: length(2.0),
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
        let message_title = scene.add_node(
            msg_col,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 12.0, 600, look.ink),
            ))),
        );
        let message_body = scene.add_node(
            msg_col,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 11.0, 400, look.dim_notch),
            ))),
        );
        let msg_act_btn = NotchButton::pill(look, "Open", None);
        let acts_m = Arc::clone(&self.pending_actions);
        msg_act_btn.set_on_click(Some(Arc::new(move || {
            acts_m
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::DismissPopup);
        })));
        let message_action = scene.add_node(
            message_view,
            Style {
                size: Size {
                    width: auto(),
                    height: length(24.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(msg_act_btn.clone()))),
        );
        wire_notch_button(scene, message_action, &msg_act_btn);

        // 3. Download popup view
        let mut dl_style = hidden_overlay_style();
        dl_style.flex_direction = FlexDirection::Column;
        dl_style.align_items = AlignItems::FLEX_START;
        dl_style.justify_content = JustifyContent::CENTER;
        dl_style.gap = Size {
            width: length(0.0),
            height: length(3.0),
        };
        let download_view = scene.add_node(
            island_content,
            dl_style,
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let download_label = scene.add_node(
            download_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Downloading…",
                text_style(look, 11.5, 600, look.ink),
            ))),
        );
        let download_detail = scene.add_node(
            download_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                text_style(look, 10.5, 400, look.dim_notch),
            ))),
        );
        let dl_track = scene.add_node(
            download_view,
            Style {
                size: Size {
                    width: length(190.0),
                    height: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0x33FF_FFFF))),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
        let download_fill = scene.add_node(
            dl_track,
            Style {
                size: Size {
                    width: length(80.0),
                    height: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(look.current.accent))),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );

        // 4. Call view
        let call_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let call_pill = crate::windows::notch::call::build_call_pill(scene, call_view, look);

        // 5. Dictation view: a breathing dot and the microphone left, "Listening" right
        // (`NotchWindow.Dictation.cs`).
        let dictation_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let dictation_left = scene.add_node(
            dictation_view,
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
        let dictation_dot = scene.add_node(
            dictation_left,
            Style {
                size: Size {
                    width: length(8.0),
                    height: length(8.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(DICTATION_PURPLE)),
                border: None,
                radii: [4.0; 4],
                shadow: None,
            },
        );
        scene.add_node(
            dictation_left,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E720}',
                size: 13.0,
                color: DICTATION_PURPLE,
            },
        );
        let dictation_label = scene.add_node(
            dictation_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Listening",
                text_style(look, 13.0, 600, Color32(0xFFC9_C1FF)),
            ))),
        );

        // 6. Volume OSD view
        let volume_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let volume_icon = scene.add_node(
            volume_view,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E767}',
                size: 13.0,
                color: look.ink,
            },
        );
        let vol_track = scene.add_node(
            volume_view,
            Style {
                size: Size {
                    width: length(116.0),
                    height: length(4.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0x33FF_FFFF))),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
        let volume_fill = scene.add_node(
            vol_track,
            Style {
                size: Size {
                    width: length(58.0),
                    height: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(look.current.accent))),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
        let volume_label = scene.add_node(
            volume_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "50%",
                text_style(look, 11.5, 600, look.ink),
            ))),
        );

        // 7. Peek view: its icon and line on the left, the value and a battery on the right
        // (`NotchWindow.Popups.cs`).
        let mut peek_style = hidden_overlay_style();
        peek_style.padding.left = length(16.0);
        peek_style.padding.right = length(16.0);
        let peek_view = scene.add_node(
            island_content,
            peek_style,
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let peek_row = |scene: &mut Scene, shrink: f32| {
            scene.add_node(
                peek_view,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    flex_shrink: shrink,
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
            )
        };
        let peek_left = peek_row(scene, 1.0);
        let peek_right = peek_row(scene, 0.0);
        let peek_icon = scene.add_node(
            peek_left,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    right: length(10.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Icon {
                codepoint: ' ',
                size: 16.0,
                color: look.ink,
            },
        );
        let peek_title = scene.add_node(
            peek_left,
            peek_title_style(PEEK_TEXT_WIDTH),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 13.0, 600, look.ink),
            ))),
        );
        let peek_subtitle = scene.add_node(
            peek_right,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 13.0, 600, look.ink),
            ))),
        );
        let peek_battery = scene.add_node(
            peek_right,
            Style {
                size: Size {
                    width: length(BatteryGlyph::WIDTH),
                    height: length(BatteryGlyph::HEIGHT),
                },
                margin: taffy::Rect {
                    left: length(8.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(BatteryGlyph::from_look(0.0, false, look))),
        );

        // 8. Task view
        let task_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let task_thumb_circle = scene.add_node(
            task_view,
            Style {
                size: Size {
                    width: length(34.0),
                    height: length(34.0),
                },
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.faint_notch)),
                border: None,
                radii: [17.0; 4],
                shadow: None,
            },
        );
        let task_thumb_glyph = scene.add_node(
            task_thumb_circle,
            Style::default(),
            NodeKind::Icon {
                codepoint: '\u{E8BD}',
                size: 15.0,
                color: look.ink,
            },
        );
        let task_gif_node = scene.add_node(
            task_view,
            Style {
                size: Size {
                    width: length(34.0),
                    height: length(34.0),
                },
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.faint_notch)),
                border: None,
                radii: [17.0; 4],
                shadow: None,
            },
        );
        // `_taskThumb`: 54 × 36, the picture filling it; a click opens it.
        let task_picture_node = scene.add_node(
            task_view,
            Style {
                size: Size {
                    width: length(54.0),
                    height: length(36.0),
                },
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Image(holm_ui::ImageNodeData {
                texture: holm_ui::TextureId(0),
                intrinsic_size: [54.0, 36.0],
                uv: holm_ui::display_list::Rect::new(0.0, 0.0, 1.0, 1.0),
                tint: Color32::WHITE,
                filter: holm_ui::TextureFilter::Linear,
                radii: [6.0; 4],
            }),
        );
        if let Some(n) = scene.nodes.get_mut(task_picture_node) {
            let acts = Arc::clone(&self.pending_actions);
            n.cursor = holm_ui::CursorKind::Pointer;
            n.handlers.on_click = Some(Arc::new(move |_, _| {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::TaskPicture);
            }));
        }
        scene.set_tooltip(task_picture_node, Some(&crate::l10n::L10n::t("Open")));
        let task_col = scene.add_node(
            task_view,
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
                    height: length(2.0),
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
        let task_title = scene.add_node(
            task_col,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 12.0, 600, look.ink),
            ))),
        );
        let task_detail = scene.add_node(
            task_col,
            Style {
                min_size: Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "",
                single_line_text_style(look, 10.5, 400, look.dim_notch),
            ))),
        );
        let task_progress_track = scene.add_node(
            task_col,
            Style {
                size: Size {
                    width: length(160.0),
                    height: length(4.0),
                },
                display: Display::None,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(2.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.faint_notch)),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
        let task_progress_fill = scene.add_node(
            task_progress_track,
            Style {
                size: Size {
                    width: length(2.0),
                    height: length(4.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(look.accent)),
                border: None,
                radii: [2.0; 4],
                shadow: None,
            },
        );
        let task_extra_ctrl = NotchButton::pill(look, "Open", None);
        {
            let acts = Arc::clone(&self.pending_actions);
            task_extra_ctrl.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::TaskExtraButton);
            })));
        }
        let task_extra_btn = scene.add_node(
            task_view,
            Style {
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(task_extra_ctrl.clone()))),
        );
        wire_notch_button(scene, task_extra_btn, &task_extra_ctrl);
        self.task_extra_ctrl = Some(task_extra_ctrl);

        let task_secondary_ctrl = NotchButton::pill(look, "OK", None);
        {
            let acts = Arc::clone(&self.pending_actions);
            task_secondary_ctrl.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::TaskButton(1));
            })));
        }
        let task_secondary_btn = scene.add_node(
            task_view,
            Style {
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(task_secondary_ctrl.clone()))),
        );
        wire_notch_button(scene, task_secondary_btn, &task_secondary_ctrl);
        self.task_secondary_ctrl = Some(task_secondary_ctrl);

        let task_primary_ctrl = NotchButton::pill(look, "Accept", Some(Brush::Solid(look.accent)));
        {
            let acts = Arc::clone(&self.pending_actions);
            task_primary_ctrl.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::TaskButton(0));
            })));
        }
        let task_primary_btn = scene.add_node(
            task_view,
            Style {
                display: Display::None,
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(task_primary_ctrl.clone()))),
        );
        wire_notch_button(scene, task_primary_btn, &task_primary_ctrl);
        self.task_primary_ctrl = Some(task_primary_ctrl);

        // 9. Compact Timer view
        let timer_view = scene.add_node(
            island_content,
            hidden_overlay_style(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let timer_candle = super::home::add_candle(scene, timer_view, look, 0.0);
        let timer_label = scene.add_node(
            timer_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "00:00",
                text_style(look, 12.5, 700, look.ink),
            ))),
        );
        let timer_sub = scene.add_node(
            timer_view,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Timer",
                text_style(look, 11.0, 400, look.dim_notch),
            ))),
        );

        // 10. Privacy host (7x7 camera + mic indicator dots)
        let privacy_host = scene.add_node(
            island_content,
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
        if let Some(n) = scene.nodes.get_mut(privacy_host) {
            n.hit_test_visible = false;
            n.handlers.transparent_to_hit = true;
        }
        let cam_dot = scene.add_node(
            privacy_host,
            Style {
                position: Position::Absolute,
                size: Size {
                    width: length(7.0),
                    height: length(7.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFF43_D472))),
                border: None,
                radii: [3.5; 4],
                shadow: None,
            },
        );
        let mic_dot = scene.add_node(
            privacy_host,
            Style {
                position: Position::Absolute,
                size: Size {
                    width: length(7.0),
                    height: length(7.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFFFF_A834))),
                border: None,
                radii: [3.5; 4],
                shadow: None,
            },
        );

        // 11. Live section rows inside `home.live_section`
        let live_header = scene.add_node(
            live_section,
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
        let quiet_note = scene.add_node(
            live_header,
            Style {
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Quiet hours",
                text_style(look, 11.0, 500, look.dim_notch),
            ))),
        );
        let clear_btn_ctrl = NotchButton::pill(look, "Clear all", None);
        let acts_clr = Arc::clone(&self.pending_actions);
        clear_btn_ctrl.set_on_click(Some(Arc::new(move || {
            acts_clr
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::ClearAllNotifications);
        })));
        let clear_btn_node = scene.add_node(
            live_header,
            Style {
                size: Size {
                    width: auto(),
                    height: length(20.0),
                },
                flex_shrink: 0.0,
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(clear_btn_ctrl.clone()))),
        );
        wire_notch_button(scene, clear_btn_node, &clear_btn_ctrl);
        self.clear_btn_ctrl = Some(clear_btn_ctrl);

        let timer_row = scene.add_node(
            live_section,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::SPACE_BETWEEN,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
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
        let timer_row_candle = super::home::add_candle(scene, timer_row, look, 0.0);
        let timer_row_label = scene.add_node(
            timer_row,
            Style {
                flex_grow: 1.0,
                ..Default::default()
            },
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "Timer  05:00",
                text_style(look, 11.5, 600, look.ink),
            ))),
        );
        let timer_btns = scene.add_node(
            timer_row,
            Style {
                flex_direction: FlexDirection::Row,
                gap: Size {
                    width: length(4.0),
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

        let timer_toggle_ctrl = NotchButton::pill(look, "Start", None);
        let acts_tp = Arc::clone(&self.pending_actions);
        timer_toggle_ctrl.set_on_click(Some(Arc::new(move || {
            acts_tp
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::TimerStartPause);
        })));
        let timer_row_toggle_node = scene.add_node(
            timer_btns,
            Style {
                size: Size {
                    width: auto(),
                    height: length(22.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(timer_toggle_ctrl.clone()))),
        );
        wire_notch_button(scene, timer_row_toggle_node, &timer_toggle_ctrl);
        self.timer_toggle_ctrl = Some(timer_toggle_ctrl);
        self.last_timer_toggle_label = Some("Start");

        let timer_reset_ctrl = NotchButton::pill(look, "Reset", None);
        let acts_tr = Arc::clone(&self.pending_actions);
        timer_reset_ctrl.set_on_click(Some(Arc::new(move || {
            acts_tr
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::TimerReset);
        })));
        let timer_row_reset_node = scene.add_node(
            timer_btns,
            Style {
                size: Size {
                    width: auto(),
                    height: length(22.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(timer_reset_ctrl.clone()))),
        );
        wire_notch_button(scene, timer_row_reset_node, &timer_reset_ctrl);

        let timer_plus_ctrl = NotchButton::pill(look, "+1m", None);
        let acts_t1 = Arc::clone(&self.pending_actions);
        timer_plus_ctrl.set_on_click(Some(Arc::new(move || {
            acts_t1
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::TimerAddMinute);
        })));
        let timer_row_plus_node = scene.add_node(
            timer_btns,
            Style {
                size: Size {
                    width: auto(),
                    height: length(22.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(FittedPill(timer_plus_ctrl.clone()))),
        );
        wire_notch_button(scene, timer_row_plus_node, &timer_plus_ctrl);

        let status_summary = scene.add_node(
            live_section,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                "All caught up",
                text_style(look, 11.0, 400, look.dim_notch),
            ))),
        );
        self.status_rows = Some(crate::windows::notch::call::StatusRows::build(
            scene,
            live_section,
        ));
        let dynamic_rows = scene.add_node(
            live_section,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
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

        let nodes = NotifyNodes {
            badge_view,
            badge_pill,
            badge_label,
            badge_logos,
            update_badge,
            message_view,
            message_logo,
            message_title,
            message_body,
            message_action,
            download_view,
            download_label,
            download_detail,
            download_fill,
            call_view,
            call_pill,
            dictation_view,
            dictation_label,
            dictation_dot,
            volume_view,
            volume_icon,
            volume_label,
            volume_fill,
            peek_view,
            peek_title,
            peek_subtitle,
            peek_icon,
            peek_battery,
            task_view,
            task_thumb_circle,
            task_thumb_glyph,
            task_gif_node,
            task_picture_node,
            task_title,
            task_detail,
            task_progress_track,
            task_progress_fill,
            task_extra_btn,
            task_secondary_btn,
            task_primary_btn,
            timer_view,
            timer_candle,
            timer_label,
            timer_sub,
            privacy_host,
            cam_dot,
            mic_dot,
            live_host: live_section,
            quiet_note,
            clear_btn_node,
            timer_row_label,
            timer_row_candle,
            timer_row_toggle_node,
            timer_row_reset_node,
            timer_row_plus_node,
            status_summary,
            dynamic_rows,
        };
        self.nodes = Some(nodes);
        nodes
    }

    pub fn show_peek(
        &mut self,
        title: &str,
        subtitle: &str,
        duration_s: f64,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let dur = duration_s.max(0.5);
        self.peek = Some(PeekState {
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            until_s: now_s + dur,
            look: PeekLook::default(),
        });
        motion.set_timer(notify_timers::POPUP_AUTO, dur, true, now_s);
        // One that replaces a peek bounces the notch (`PulseNotch` after `ShowPeek`).
        self.pulse_due = Some(PULSE_PEEK);
    }

    /// The peek just shown gets its icon, colours or battery.
    pub fn style_peek(&mut self, look: PeekLook) {
        if let Some(peek) = self.peek.as_mut() {
            peek.look = look;
        }
    }

    pub fn show_task(&mut self, title: &str, detail: &str) {
        self.retire_active_task_gif(0);
        self.task = Some(TaskBannerState {
            tag: String::new(),
            title: title.to_string(),
            detail: detail.to_string(),
            primary_label: None,
            secondary_label: None,
            extra_label: None,
            progress: None,
            gif_url: None,
            icon_glyph: None,
            until_s: None,
            auto_hide_s: None,
            shown_at_s: 0.0,
            active: true,
        });
        self.on_task_extra = None;
        self.on_task_action = None;
    }

    pub fn show_task_extra(
        &mut self,
        title: &str,
        detail: &str,
        button_label: &str,
        on_extra: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.retire_active_task_gif(0);
        self.task = Some(TaskBannerState {
            tag: String::new(),
            title: title.to_string(),
            detail: detail.to_string(),
            primary_label: None,
            secondary_label: None,
            extra_label: Some(button_label.to_string()),
            progress: None,
            gif_url: None,
            icon_glyph: None,
            until_s: None,
            auto_hide_s: None,
            shown_at_s: 0.0,
            active: true,
        });
        self.on_task_extra = Some(on_extra);
        self.on_task_action = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_task_card(
        &mut self,
        tag: &str,
        title: &str,
        detail: &str,
        primary_label: Option<&str>,
        secondary_label: Option<&str>,
        extra_label: Option<&str>,
        progress: Option<f32>,
        gif_player: Option<GifPlayer>,
        gif_url: Option<&str>,
        icon_glyph: Option<char>,
        auto_hide_s: Option<f64>,
        now_s: f64,
        motion: &mut MotionScheduler,
        on_action: Arc<dyn Fn(String, usize) + Send + Sync>,
    ) {
        let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
        self.retire_active_task_gif(now_ms);
        let dedup_extra = extra_label
            .filter(|lbl| !lbl.is_empty())
            .filter(|lbl| primary_label != Some(*lbl) && secondary_label != Some(*lbl))
            .map(str::to_string);
        let clamped_dur = auto_hide_s.map(|d| d.max(0.5));
        let until_s = clamped_dur.map(|d| now_s + d);
        if let Some(dur) = clamped_dur {
            motion.set_timer(notify_timers::TASK_AUTO_HIDE, dur, true, now_s);
        } else {
            motion.set_timer_enabled(notify_timers::TASK_AUTO_HIDE, false, now_s);
        }
        if let Some(ref player) = gif_player {
            player.set_attached(true, now_ms);
            player.set_visible(true, now_ms);
            player.set_window_active(true, now_ms);
        }
        self.task_gif = gif_player;
        self.task_gif_bound = false;
        // Progress re-shows the same card every 150 ms: keep its click guard from restarting.
        let shown_at_s = self
            .task
            .as_ref()
            .filter(|t| t.active && t.tag == tag)
            .map_or(now_s, |t| t.shown_at_s);
        self.task = Some(TaskBannerState {
            tag: tag.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            primary_label: primary_label.filter(|s| !s.is_empty()).map(str::to_string),
            secondary_label: secondary_label
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            extra_label: dedup_extra,
            progress: progress.map(|p| p.clamp(0.0, 1.0)),
            gif_url: gif_url.map(str::to_string),
            icon_glyph,
            until_s,
            auto_hide_s: clamped_dur,
            shown_at_s,
            active: true,
        });
        self.on_task_extra = None;
        self.on_task_action = Some(on_action);
        self.task_picture = None;
        if let Some(ref extra) = self.task_extra_ctrl {
            extra.set_enabled(true);
        }
    }

    /// Changes the card that shows: its detail, its extra button, how long it stays
    /// (`CopyScreenshotTextAsync` writing "Reading…", then what it found).
    pub fn update_task_card(
        &mut self,
        detail: Option<&str>,
        extra_label: &str,
        extra_enabled: bool,
        auto_hide_s: Option<f64>,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let Some(task) = self.task.as_mut().filter(|t| t.active) else {
            return;
        };
        if let Some(detail) = detail {
            task.detail = detail.to_string();
        }
        task.extra_label = Some(extra_label.to_string());
        task.auto_hide_s = auto_hide_s;
        task.until_s = auto_hide_s.map(|d| now_s + d);
        match auto_hide_s {
            Some(d) => motion.set_timer(notify_timers::TASK_AUTO_HIDE, d, true, now_s),
            None => motion.set_timer_enabled(notify_timers::TASK_AUTO_HIDE, false, now_s),
        }
        if let Some(ref extra) = self.task_extra_ctrl {
            extra.set_enabled(extra_enabled);
        }
    }

    fn retire_active_task_gif(&mut self, now_ms: u64) {
        if let Some(old) = self.task_gif.take() {
            old.set_attached(false, now_ms);
            old.set_visible(false, now_ms);
            self.retired_task_gifs.push(old);
        }
        self.task_gif_bound = false;
    }

    pub fn has_task_gif(&self) -> bool {
        self.task_gif
            .as_ref()
            .is_some_and(|p| p.is_timer_active() || p.uploaded_frame_count() == 0)
            || !self.retired_task_gifs.is_empty()
    }

    pub fn release_retired_gifs(&mut self, textures: &mut TextureStore) -> bool {
        let mut released = false;
        for old in self.retired_task_gifs.drain(..) {
            old.release_textures(textures);
            released = true;
        }
        released
    }

    pub fn tick_task_gif(&mut self, now_ms: u64, textures: &mut TextureStore) -> bool {
        let mut changed = self.release_retired_gifs(textures);
        if let Some(ref player) = self.task_gif {
            if player.uploaded_frame_count() == 0
                && player.upload_current_frame(textures).is_some()
            {
                changed = true;
            }
            if player.tick(now_ms, textures) {
                changed = true;
            }
        }
        changed
    }

    pub fn hide_task(&mut self) {
        self.retire_active_task_gif(0);
        self.task = None;
        self.task_picture = None;
        self.on_task_extra = None;
        self.on_task_action = None;
    }

    pub fn hide_task_with_motion(&mut self, now_s: f64, motion: &mut MotionScheduler) {
        let now_ms = (now_s.max(0.0) * 1000.0).round() as u64;
        self.retire_active_task_gif(now_ms);
        self.task = None;
        self.task_picture = None;
        self.on_task_extra = None;
        self.on_task_action = None;
        motion.set_timer_enabled(notify_timers::TASK_AUTO_HIDE, false, now_s);
    }

    /// One of the pop-outs `clear_popouts` clears is showing: it would leave by itself.
    pub fn has_passing_popout(&self, now_s: f64) -> bool {
        self.is_peek_active(now_s)
            || self.is_message_active(now_s)
            || self.is_volume_active(now_s)
            || self.task.as_ref().is_some_and(|t| t.active && t.until_s.is_some())
    }

    /// Clears transient pop-outs (peek, popup message, volume OSD, and idle auto-hide tasks)
    /// when `HideNotch` collapses or opens via hotkey, and on a click elsewhere.
    pub fn clear_popouts(&mut self, now_s: f64, motion: &mut MotionScheduler) {
        self.peek = None;
        self.popup_message = None;
        self.message_until_s = 0.0;
        self.volume_until_s = 0.0;
        motion.set_timer_enabled(notify_timers::POPUP_AUTO, false, now_s);
        motion.set_timer_enabled(crate::state::timers::TIMER_VOLUME_1600MS, false, now_s);
        if self
            .task
            .as_ref()
            .is_some_and(|t| t.active && t.until_s.is_some())
        {
            self.hide_task_with_motion(now_s, motion);
        }
    }

    pub fn set_task_progress_color(&self, scene: &mut Scene, color: Color32) {
        if let Some(nodes) = self.nodes
            && let Some(n) = scene.nodes.get_mut(nodes.task_progress_fill)
            && let NodeKind::Container { ref mut bg, .. } = n.kind
            && *bg != Some(Brush::Solid(color))
        {
            *bg = Some(Brush::Solid(color));
            scene.mark_dirty(nodes.task_progress_fill, DirtyFlags::PAINT);
        }
    }

    pub fn handle_task_button_click(&self, idx: usize, now_s: f64) {
        if let Some(ref task) = self.task
            && (now_s - task.shown_at_s) < 0.6
        {
            return;
        }
        self.invoke_task_action(idx);
    }

    pub fn handle_task_extra_click(&self, now_s: f64) {
        if let Some(ref task) = self.task
            && (now_s - task.shown_at_s) < 0.6
        {
            return;
        }
        self.invoke_task_extra();
    }

    pub fn invoke_task_action(&self, idx: usize) {
        if let (Some(task), Some(cb)) = (&self.task, &self.on_task_action) {
            cb(task.tag.clone(), idx);
        } else if idx == 0
            && let Some(cb) = &self.on_task_extra
        {
            cb();
        }
    }

    pub fn show_volume(
        &mut self,
        level: f32,
        muted: bool,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        self.volume_level = level.clamp(0.0, 1.0);
        self.volume_muted = muted;
        self.volume_until_s = now_s + VOLUME_TIMEOUT_SECONDS;
        // Each step bounces a notch that shows the volume already (`OnVolumeChanged`).
        self.pulse_due = Some(PULSE_VOLUME);
        motion.set_timer(
            crate::state::timers::TIMER_VOLUME_1600MS,
            VOLUME_TIMEOUT_SECONDS,
            true,
            now_s,
        );
    }

    pub fn set_quiet_config(&mut self, settings: &AppSettings) {
        self.quiet_hours_enabled = settings.quiet_hours;
        self.quiet_from = settings.quiet_from.clone();
        self.quiet_until = settings.quiet_until.clone();
        self.quiet_vips = settings.quiet_vips.clone();
        self.quiet_active = if settings.quiet_hours {
            let now_hhmm = self.quiet_time_override.unwrap_or_else(|| {
                let dt = Timestamp::now()
                    .to_zoned(jiff::tz::TimeZone::system())
                    .datetime();
                (dt.hour() as u8, dt.minute() as u8)
            });
            match (
                QuietHours::parse(Some(&settings.quiet_from)),
                QuietHours::parse(Some(&settings.quiet_until)),
            ) {
                (Some(from), Some(until)) => QuietHours::is_quiet(from, until, now_hhmm),
                _ => false,
            }
        } else {
            false
        };
    }

    pub fn is_message_silenced(
        &self,
        app_id: &str,
        app_name: &str,
        title: &str,
        settings: Option<&AppSettings>,
    ) -> bool {
        let (on, from, until, vips) = match settings {
            Some(s) => (
                s.quiet_hours,
                s.quiet_from.as_str(),
                s.quiet_until.as_str(),
                s.quiet_vips.as_slice(),
            ),
            None => (
                self.quiet_hours_enabled,
                self.quiet_from.as_str(),
                self.quiet_until.as_str(),
                self.quiet_vips.as_slice(),
            ),
        };
        let is_vip = QuietHours::is_vip(app_id, title, vips)
            || QuietHours::is_vip(app_name, title, vips)
            || Messengers::for_app(Some(app_id), Some(app_name))
                .is_some_and(|m| QuietHours::is_vip(m.key, title, vips));
        if is_vip {
            return false;
        }
        if on {
            let now_hhmm = self.quiet_time_override.unwrap_or_else(|| {
                let dt = Timestamp::now()
                    .to_zoned(jiff::tz::TimeZone::system())
                    .datetime();
                (dt.hour() as u8, dt.minute() as u8)
            });
            return match (QuietHours::parse(Some(from)), QuietHours::parse(Some(until))) {
                (Some(s), Some(e)) => QuietHours::is_quiet(s, e, now_hhmm),
                _ => false,
            };
        }
        self.quiet_active
    }

    pub fn is_messenger_popup_muted(&self, app_id: &str, app_name: &str, settings: &AppSettings) -> bool {
        is_messenger_popup_muted(app_id, app_name, settings)
    }

    pub fn apply_notifications_snapshot(
        &mut self,
        snap: &NotificationSnapshot,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        self.set_quiet_config(settings);
        let update = self.inbox.apply_snapshot(
            snap,
            settings.all_notifications,
            &settings.muted_apps,
            &settings.read_toasts,
        );
        if self.inbox.take_badge_pop_due() {
            motion.set_timer(notify_timers::BADGE_COUNT_POP, BADGE_POP_SECONDS, true, now_s);
        }
        if let Some(other) = update.other {
            self.on_other_notification(other, settings, platform, now_s, motion);
        }
        if update.changed {
            self.on_messages_changed(update.arrived, settings, now_s, motion);
        }
    }

    /// The wait after a messenger's badge went up is over (`_badgePop`): its count pops out
    /// unless a notification came in meanwhile.
    pub fn pop_badge_count(&mut self, settings: &AppSettings, now_s: f64, motion: &mut MotionScheduler) {
        motion.set_timer_enabled(notify_timers::BADGE_COUNT_POP, false, now_s);
        let update = self.inbox.pop_badge_count(&settings.muted_apps);
        if update.changed {
            self.on_messages_changed(update.arrived, settings, now_s, motion);
        }
    }

    /// Another app's notification, shown at the top in the notch like a message
    /// (`OnOtherNotification`). It never counts on the badge.
    fn on_other_notification(
        &mut self,
        other: ChatMessage,
        settings: &AppSettings,
        platform: &PlatformServices,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        if !settings.all_notifications
            || is_messenger_popup_muted(&other.app, &other.app, settings)
            || self.is_message_silenced(&other.app, &other.app, &other.title, Some(settings))
        {
            return;
        }
        // Its icon from the system; messengers draw their own mark.
        if !self.icon_textures.contains_key(&other.app)
            && let Some(bytes) = platform.notifications.logo_of(&other.app)
        {
            let decoded = crate::image_security::ImageSecurity::decode_scaled(&bytes, 512, 512 * 512, Some(64));
            self.pending_icons.push((other.app.clone(), decoded));
        }
        let item = self.inbox.item_of(&other);
        self.show_message(item, now_s, motion);
    }

    /// The list of unread messages changed (`OnMessagesChanged`): a message that just came in
    /// pops out, unless quiet hours keep it in the badge or its app is in front.
    fn on_messages_changed(
        &mut self,
        arrived: Option<ChatMessage>,
        settings: &AppSettings,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        if !settings.messages {
            return; // running only for every app's pop-outs
        }
        // Already looking at that app: its messages aren't unread (`mark_front_read` clears them).
        if self.front_app.is_some_and(|front| self.inbox.has_messages_of(front)) {
            return;
        }
        let Some(arrived) = arrived else { return };
        if self.is_message_silenced(&arrived.app, &arrived.app, &arrived.title, Some(settings)) {
            return;
        }
        let item = self.inbox.item_of(&arrived);
        self.badge_pop_until_s = now_s + BADGE_POP_SECONDS;
        motion.set_timer(notify_timers::BADGE_POP, BADGE_POP_SECONDS, true, now_s);
        self.show_message(item, now_s, motion);
    }

    /// Pops out a message, long enough to read a line (`ShowMessage`).
    fn show_message(&mut self, item: InboxItem, now_s: f64, motion: &mut MotionScheduler) {
        self.popup_message = Some(item);
        self.message_until_s = now_s + MESSAGE_SECONDS;
        motion.set_timer(notify_timers::POPUP_AUTO, MESSAGE_SECONDS, true, now_s);
    }

    pub fn on_chat_message_with_settings(
        &mut self,
        msg: ChatMessage,
        settings: &AppSettings,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        self.set_quiet_config(settings);
        if is_messenger_popup_muted(&msg.app, &msg.app, settings) {
            self.last_chat_message = Some(msg);
            return;
        }
        self.on_chat_message(msg, now_s, motion);
    }

    pub fn on_chat_message(&mut self, msg: ChatMessage, now_s: f64, motion: &mut MotionScheduler) {
        self.last_chat_message = Some(msg.clone());
        let title = if msg.title.is_empty() {
            msg.app.clone()
        } else {
            msg.title.clone()
        };
        if !self.is_message_silenced(&msg.app, &msg.app, &title, None) {
            self.badge_pop_until_s = now_s + BADGE_POP_SECONDS;
            motion.set_timer(notify_timers::BADGE_POP, BADGE_POP_SECONDS, true, now_s);
            self.popup_message = Some(InboxItem {
                id: format!("chat:{}", msg.id),
                toast_id: None,
                app: msg.app.clone(),
                app_id: msg.app.clone(),
                app_name: msg.app,
                title,
                body: msg.text,
                count: msg.count.max(1) as u32,
                time: msg.time,
                is_badge: msg.count_only,
                site: None,
            });
            self.message_until_s = now_s + POPUP_TIMEOUT_SECONDS;
            motion.set_timer(notify_timers::POPUP_AUTO, POPUP_TIMEOUT_SECONDS, true, now_s);
        }
    }

    pub fn update_disk_space(&mut self, free_bytes: i64, total_bytes: i64, settings: &AppSettings) {
        if settings.disk_warning && DiskSpace::is_low(free_bytes, total_bytes) {
            let _ = DiskSpace::should_warn(free_bytes, total_bytes, &mut self.disk_warned);
            self.low_disk_gb = Some(free_bytes as f64 / DiskSpace::GB as f64);
        } else {
            let _ = DiskSpace::should_warn(free_bytes, total_bytes, &mut self.disk_warned);
            self.low_disk_gb = None;
        }
    }

    pub fn update_vpn_from_adapters(&mut self, adapters: &[NetAdapter]) {
        self.active_vpns = VpnNames::find(adapters).into_iter().collect();
    }

    /// The settings the status rows read. The services themselves feed the rest as it changes
    /// (`NotchWindow::step_services`): nothing here asks the system.
    pub fn refresh_system_status(&mut self, settings: &AppSettings) {
        self.set_quiet_config(settings);
        self.connectivity_enabled = settings.connectivity;
    }

    pub fn drain_outage_events(&mut self, now_s: f64, motion: &mut MotionScheduler) -> bool {
        let mut changed = false;
        if self.outage_grace_arm_needed {
            self.outage_grace_arm_needed = false;
            motion.set_timer(
                notify_timers::OUTAGE_GRACE,
                OUTAGE_GRACE_SECONDS,
                true,
                now_s,
            );
        }
        if let Some((title, sub, dur)) = self.pending_outage_peek.take() {
            self.show_peek(&title, &sub, dur, now_s, motion);
            changed = true;
        }
        changed
    }

    pub fn update_connectivity(
        &mut self,
        online: bool,
        settings: &AppSettings,
        now_utc: Timestamp,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        self.connectivity_enabled = settings.connectivity;
        if !settings.connectivity {
            return;
        }
        if !online {
            self.online = false;
            self.outage.lost(now_utc);
            self.outage_grace_arm_needed = false;
            motion.set_timer(
                notify_timers::OUTAGE_GRACE,
                OUTAGE_GRACE_SECONDS,
                true,
                now_s,
            );
            return;
        }
        self.online = true;
        self.outage_grace_arm_needed = false;
        motion.set_timer_enabled(notify_timers::OUTAGE_GRACE, false, now_s);
        if let Some(len) = self.outage.back(now_utc) {
            self.show_peek(
                "Back online",
                &format!("after {}", Outage::describe(len)),
                4.0,
                now_s,
                motion,
            );
            self.style_peek(PeekLook {
                glyph_color: Some(PeekLook::GREEN),
                ..PeekLook::glyph('\u{E774}')
            });
        }
    }

    pub fn confirm_outage(
        &mut self,
        online_now: Option<bool>,
        now_utc: Timestamp,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) -> bool {
        let still_offline = match online_now {
            Some(v) => !v,
            None => !self.online,
        };
        if still_offline && self.outage.still_lost(now_utc) {
            self.show_peek("No internet", "", 5.0, now_s, motion);
            self.style_peek(PeekLook {
                glyph_color: Some(PeekLook::RED),
                ..PeekLook::glyph('\u{EB63}')
            });
            return true;
        }
        false
    }

    pub fn hush_connectivity(
        &mut self,
        for_duration: SignedDuration,
        now_utc: Timestamp,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        self.outage_grace_arm_needed = false;
        self.pending_outage_peek = None;
        motion.set_timer_enabled(notify_timers::OUTAGE_GRACE, false, now_s);
        self.outage.hush(now_utc + for_duration);
    }

    pub fn on_power_sleep(
        &mut self,
        going_to_sleep: bool,
        now_utc: Timestamp,
        now_s: f64,
        motion: &mut MotionScheduler,
    ) {
        let hush_for = if going_to_sleep {
            SignedDuration::from_hours(24)
        } else {
            SignedDuration::from_secs(45)
        };
        self.hush_connectivity(hush_for, now_utc, now_s, motion);
    }

    pub fn on_timer_expired(
        &mut self,
        timer_id: u64,
        now_s: f64,
        platform: &PlatformServices,
        motion: &mut MotionScheduler,
    ) -> bool {
        match timer_id {
            notify_timers::BADGE_POP => {
                if now_s >= self.badge_pop_until_s {
                    self.badge_pop_until_s = 0.0;
                    motion.set_timer_enabled(notify_timers::BADGE_POP, false, now_s);
                }
                true
            }
            crate::state::timers::TIMER_VOLUME_1600MS => {
                if now_s >= self.volume_until_s {
                    self.volume_until_s = 0.0;
                    motion.set_timer_enabled(
                        crate::state::timers::TIMER_VOLUME_1600MS,
                        false,
                        now_s,
                    );
                }
                true
            }
            notify_timers::POPUP_AUTO => {
                if self.peek.as_ref().is_some_and(|p| now_s >= p.until_s) {
                    self.peek = None;
                }
                if now_s >= self.message_until_s {
                    self.popup_message = None;
                }
                if now_s >= self.download_until_s && self.active_downloads.is_empty() {
                    self.download_popup = None;
                }
                if self.peek.is_none() && self.popup_message.is_none() && self.download_popup.is_none() {
                    motion.set_timer_enabled(notify_timers::POPUP_AUTO, false, now_s);
                }
                true
            }
            notify_timers::OUTAGE_GRACE => {
                motion.set_timer_enabled(notify_timers::OUTAGE_GRACE, false, now_s);
                let online_now = if self.connectivity_enabled {
                    platform.connectivity.online()
                } else {
                    Some(true)
                };
                self.confirm_outage(online_now, Timestamp::now(), now_s, motion);
                true
            }
            notify_timers::TASK_AUTO_HIDE => {
                if let Some(ref mut task) = self.task
                    && let Some(until) = task.until_s
                    && now_s >= until
                {
                    if self.notch_hovered {
                        let dur = task.auto_hide_s.unwrap_or(8.0).max(0.5);
                        task.until_s = Some(now_s + dur);
                        motion.set_timer(notify_timers::TASK_AUTO_HIDE, dur, true, now_s);
                        return false;
                    }
                    self.hide_task_with_motion(now_s, motion);
                    return true;
                }
                motion.set_timer_enabled(notify_timers::TASK_AUTO_HIDE, false, now_s);
                false
            }
            _ => false,
        }
    }

    pub fn active_call(&self) -> Option<SensorUse> {
        self.active_call.clone()
    }

    /// The call's time in the pill and its row, each second (`UpdateCallTime`).
    pub fn tick_call(&self, scene: &mut Scene) {
        let (Some(nodes), Some(call)) = (self.nodes, self.active_call.as_ref()) else {
            return;
        };
        let now = Timestamp::now();
        scene.set_text(nodes.call_pill.time, crate::windows::notch::call::call_time(call, now));
        if let Some(rows) = self.status_rows.as_ref() {
            rows.tick(scene, Some(call), now);
        }
    }

    pub fn compact_timer_text(&self) -> String {
        if let Some(ref cd) = self.countdown {
            Countdown::format(cd.remaining(Timestamp::now()))
        } else {
            "0:00".to_string()
        }
    }

    pub fn is_badge_pop_active(&self, now_s: f64) -> bool {
        now_s < self.badge_pop_until_s && self.inbox.unread_count() > 0
    }

    pub fn is_volume_active(&self, now_s: f64) -> bool {
        now_s < self.volume_until_s
    }

    pub fn is_message_active(&self, now_s: f64) -> bool {
        self.popup_message.is_some() && now_s < self.message_until_s
    }

    pub fn is_peek_active(&self, now_s: f64) -> bool {
        self.peek.as_ref().is_some_and(|p| now_s < p.until_s)
    }

    pub fn is_download_active(&self, now_s: f64) -> bool {
        !self.active_downloads.is_empty()
            || (self.download_popup.is_some() && now_s < self.download_until_s)
    }

    pub fn is_task_active(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.active)
    }

    pub fn active_task_tag(&self) -> Option<&str> {
        self.task.as_ref().filter(|t| t.active).map(|t| t.tag.as_str())
    }

    /// Positions the 7x7 camera and microphone privacy dots on the notch backdrop.
    pub fn place_privacy_dots(
        &self,
        scene: &mut Scene,
        notch_w: f32,
        expanded: bool,
        is_instrument: bool,
    ) {
        let Some(nodes) = self.nodes else { return };
        let show = self.cam_active || self.mic_active;
        scene.set_visible(nodes.privacy_host, show);
        if !show {
            scene.set_visible(nodes.cam_dot, false);
            scene.set_visible(nodes.mic_dot, false);
            return;
        }

        let top_y = if expanded || is_instrument { 10.0 } else { 5.0 };
        let right_margin = 16.0;
        let mut cursor_x = (notch_w - right_margin - 7.0).max(16.0);

        if self.mic_active {
            let color = if self.mic_muted {
                Color32(0xFFA0_A0AA)
            } else {
                Color32(0xFFFF_A834)
            };
            scene.set_visible(nodes.mic_dot, true);
            scene.set_style(
                nodes.mic_dot,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(cursor_x),
                        top: length(top_y),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(7.0),
                        height: length(7.0),
                    },
                    ..Default::default()
                },
            );
            if let Some(n) = scene.nodes.get_mut(nodes.mic_dot)
                && let NodeKind::Container { ref mut bg, .. } = n.kind
            {
                *bg = Some(Brush::Solid(color));
                scene.mark_dirty(nodes.mic_dot, DirtyFlags::PAINT);
            }
            cursor_x -= 11.0;
        } else {
            scene.set_visible(nodes.mic_dot, false);
        }

        if self.cam_active {
            scene.set_visible(nodes.cam_dot, true);
            scene.set_style(
                nodes.cam_dot,
                Style {
                    position: Position::Absolute,
                    inset: taffy::Rect {
                        left: length(cursor_x),
                        top: length(top_y),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: Size {
                        width: length(7.0),
                        height: length(7.0),
                    },
                    ..Default::default()
                },
            );
        } else {
            scene.set_visible(nodes.cam_dot, false);
        }
    }

    pub fn sync_scene(&mut self, scene: &mut Scene, settings: &AppSettings, look: &Look, now_s: f64) {
        self.sync_scene_with_pointer(scene, settings, look, now_s, false);
    }

    pub fn sync_scene_with_pointer(
        &mut self,
        scene: &mut Scene,
        settings: &AppSettings,
        look: &Look,
        now_s: f64,
        pointer_pressed: bool,
    ) {
        let Some(nodes) = self.nodes else { return };

        // Badge view: the messages count only when the closed notch shows them; the update always.
        let count = self.unread_count(settings);
        scene.set_text(nodes.badge_label, self.closed_count_text(settings));
        // The update's logo; the instrument look shows it only while it downloads, with its ring.
        let has_update = self.available_update.is_some();
        let installing = self.update_install.as_ref().map(|(pct, _)| *pct);
        scene.set_visible(
            nodes.update_badge,
            has_update && (!look.instrument || installing.is_some()),
        );
        if let Some(ctrl) = self.update_badge_ctrl.as_mut() {
            match installing {
                Some(pct) => ctrl.set_progress(f64::from(pct)),
                None => ctrl.show_ring = false,
            }
            if let Some(n) = scene.nodes.get_mut(nodes.update_badge) {
                n.kind = NodeKind::Custom(Box::new(*ctrl));
            }
            scene.mark_dirty(nodes.update_badge, DirtyFlags::PAINT);
        }

        // Message popup
        if let Some(msg) = &self.popup_message {
            scene.set_text(nodes.message_title, &msg.title);
            let body = if msg.body.is_empty() {
                msg.app_name.clone()
            } else {
                msg.body.clone()
            };
            scene.set_text(nodes.message_body, body);
        }

        // Download popup
        if let Some(dl) = &self.download_popup {
            let label = if dl.finished_path.is_some() {
                format!("Downloaded {}", dl.name)
            } else {
                format!("Downloading {}", dl.name)
            };
            let mb = dl.bytes as f64 / (1024.0 * 1024.0);
            let detail = if dl.finished_path.is_some() {
                format!("{mb:.1} MB — click to reveal")
            } else {
                let speed = dl.bytes_per_second / (1024.0 * 1024.0);
                format!("{mb:.1} MB · {speed:.1} MB/s")
            };
            scene.set_text(nodes.download_label, label);
            scene.set_text(nodes.download_detail, detail);
            let fill_w = if dl.finished_path.is_some() {
                190.0
            } else {
                ((now_s * 1.8).sin() as f32 * 0.35 + 0.55) * 190.0
            };
            scene.set_style(
                nodes.download_fill,
                Style {
                    size: Size {
                        width: length(fill_w.clamp(20.0, 190.0)),
                        height: length(4.0),
                    },
                    ..Default::default()
                },
            );
        }

        // Call pill and the call and privacy rows (`ShowCall`, `RefreshPrivacyRows`)
        if let Some(call) = self.active_call.as_ref()
            && self.call_logo_key.as_deref() != Some(call.key.as_str())
        {
            crate::windows::notch::call::set_call_logo(scene, nodes.call_pill.logo, call, 20.0);
            self.call_logo_key = Some(call.key.clone());
        } else if self.active_call.is_none() {
            self.call_logo_key = None;
        }
        self.tick_call(scene);
        scene.set_visible(nodes.call_pill.muted, self.mic_muted);
        if !pointer_pressed && let Some(rows) = self.status_rows.as_mut() {
            rows.sync(
                scene,
                look,
                self.active_call.as_ref(),
                &self.sensor_activities,
                self.mic_mute_known.then_some(self.mic_muted),
                &self.pending_actions,
                Timestamp::now(),
            );
        }

        // Volume OSD
        let pct = (self.volume_level * 100.0).round() as i32;
        if let Some(n) = scene.nodes.get_mut(nodes.volume_icon)
            && let NodeKind::Icon { ref mut codepoint, .. } = n.kind
        {
            *codepoint = if self.volume_muted || pct == 0 {
                '\u{E74F}'
            } else {
                '\u{E767}'
            };
            scene.mark_dirty(nodes.volume_icon, DirtyFlags::PAINT);
        }
        scene.set_text(
            nodes.volume_label,
            if self.volume_muted {
                "Muted".to_string()
            } else {
                format!("{pct}%")
            },
        );
        scene.set_style(
            nodes.volume_fill,
            Style {
                size: Size {
                    width: length(
                        (116.0 * if self.volume_muted { 0.0 } else { self.volume_level }).max(2.0),
                    ),
                    height: length(4.0),
                },
                ..Default::default()
            },
        );

        // Peek
        if let Some(peek) = &self.peek {
            let pl = peek.look;
            scene.set_text(nodes.peek_title, &peek.title);
            scene.set_text(nodes.peek_subtitle, &peek.subtitle);
            scene.set_visible(nodes.peek_icon, pl.glyph.is_some());
            if let Some(n) = scene.nodes.get_mut(nodes.peek_icon)
                && let NodeKind::Icon {
                    ref mut codepoint,
                    ref mut color,
                    ..
                } = n.kind
            {
                *codepoint = pl.glyph.unwrap_or(' ');
                *color = pl.glyph_color.unwrap_or(look.ink);
                scene.mark_dirty(nodes.peek_icon, DirtyFlags::PAINT);
            }
            let alone = peek.subtitle.is_empty() && pl.battery.is_none();
            scene.set_style(
                nodes.peek_title,
                peek_title_style(if alone { PEEK_SENTENCE_WIDTH } else { PEEK_TEXT_WIDTH }),
            );
            let value_ink = if pl.value_dim { look.dim_notch } else { look.ink };
            set_text_color(scene, nodes.peek_subtitle, pl.value_color.unwrap_or(value_ink));
            scene.set_visible(nodes.peek_battery, pl.battery.is_some());
            if let Some((level, charging)) = pl.battery
                && let Some(n) = scene.nodes.get_mut(nodes.peek_battery)
            {
                n.kind = NodeKind::Custom(Box::new(BatteryGlyph::from_look(
                    f64::from(level),
                    charging,
                    look,
                )));
                scene.mark_dirty(nodes.peek_battery, DirtyFlags::PAINT);
            }
        }

        // Task
        if let Some(task) = &self.task {
            scene.set_text(nodes.task_title, &task.title);
            let show_detail = !task.detail.is_empty();
            scene.set_visible(nodes.task_detail, show_detail);
            if show_detail {
                scene.set_text(nodes.task_detail, &task.detail);
            }
            scene.set_visible(
                nodes.task_picture_node,
                self.task_gif.is_none() && self.task_picture.is_some(),
            );
            if let Some(picture) = self.task_picture.filter(|_| self.task_gif.is_none()) {
                scene.set_visible(nodes.task_gif_node, false);
                scene.set_visible(nodes.task_thumb_circle, false);
                if let Some(n) = scene.nodes.get_mut(nodes.task_picture_node)
                    && let NodeKind::Image(ref mut img) = n.kind
                {
                    img.texture = picture;
                    scene.mark_dirty(nodes.task_picture_node, DirtyFlags::PAINT);
                }
            } else if let Some(ref player) = self.task_gif {
                scene.set_visible(nodes.task_thumb_circle, false);
                scene.set_visible(nodes.task_gif_node, true);
                if !self.task_gif_bound {
                    if let Some(n) = scene.nodes.get_mut(nodes.task_gif_node) {
                        n.kind = NodeKind::Custom(Box::new(player.clone()));
                    }
                    scene.mark_dirty(nodes.task_gif_node, DirtyFlags::PAINT);
                    self.task_gif_bound = true;
                }
            } else {
                scene.set_visible(nodes.task_gif_node, false);
                scene.set_visible(nodes.task_thumb_circle, true);
                if let Some(n) = scene.nodes.get_mut(nodes.task_thumb_glyph)
                    && let NodeKind::Icon { ref mut codepoint, .. } = n.kind
                {
                    let glyph = task.icon_glyph.unwrap_or('\u{E8BD}');
                    if *codepoint != glyph {
                        *codepoint = glyph;
                        scene.mark_dirty(nodes.task_thumb_glyph, DirtyFlags::PAINT);
                    }
                }
            }
            if let Some(p) = task.progress {
                scene.set_visible(nodes.task_progress_track, true);
                if let Some(n) = scene.nodes.get_mut(nodes.task_progress_fill)
                    && let NodeKind::Container { ref mut bg, .. } = n.kind
                {
                    let fill_col = if task.tag.starts_with("beam") {
                        crate::windows::notch::winter::WINTER_RIBBON_COLOR
                    } else {
                        Color32(0xFF0A_84FF)
                    };
                    let _ = fill_col;
                    // Tinted dynamically from NotchWindow via set_task_progress_color
                    let _ = bg;
                }
                scene.set_style(
                    nodes.task_progress_fill,
                    Style {
                        size: Size {
                            width: length((160.0 * p.clamp(0.0, 1.0)).max(2.0)),
                            height: length(4.0),
                        },
                        ..Default::default()
                    },
                );
            } else {
                scene.set_visible(nodes.task_progress_track, false);
            }

            if let Some(lbl) = &task.extra_label {
                scene.set_visible(nodes.task_extra_btn, true);
                if let Some(ref btn) = self.task_extra_ctrl {
                    btn.set_label(lbl.clone());
                    scene.mark_dirty(nodes.task_extra_btn, DirtyFlags::LAYOUT | DirtyFlags::PAINT);
                }
            } else {
                scene.set_visible(nodes.task_extra_btn, false);
            }
            if let Some(lbl) = &task.secondary_label {
                scene.set_visible(nodes.task_secondary_btn, true);
                if let Some(ref btn) = self.task_secondary_ctrl {
                    btn.set_label(lbl.clone());
                    scene.mark_dirty(
                        nodes.task_secondary_btn,
                        DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                    );
                }
            } else {
                scene.set_visible(nodes.task_secondary_btn, false);
            }
            if let Some(lbl) = &task.primary_label {
                scene.set_visible(nodes.task_primary_btn, true);
                if let Some(ref btn) = self.task_primary_ctrl {
                    btn.set_label(lbl.clone());
                    scene.mark_dirty(
                        nodes.task_primary_btn,
                        DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                    );
                }
            } else {
                scene.set_visible(nodes.task_primary_btn, false);
            }
        } else {
            scene.set_visible(nodes.task_gif_node, false);
            scene.set_visible(nodes.task_picture_node, false);
            scene.set_visible(nodes.task_progress_track, false);
            scene.set_visible(nodes.task_extra_btn, false);
            scene.set_visible(nodes.task_secondary_btn, false);
            scene.set_visible(nodes.task_primary_btn, false);
        }

        // Compact timer + Live timer row
        let now_utc = Timestamp::now();
        let t_str = self.compact_timer_text();
        scene.set_text(nodes.timer_label, &t_str);
        let candle = self.timer_candle && self.countdown.is_some();
        scene.set_visible(nodes.timer_candle, candle);
        scene.set_visible(nodes.timer_row_candle, candle);
        let timer_state_lbl = match self.countdown.as_ref() {
            None => "Timer",
            Some(cd) if cd.is_done(now_utc) => "Done",
            Some(cd) if cd.paused() => "Paused",
            Some(_) => "Running",
        };
        scene.set_text(nodes.timer_sub, timer_state_lbl);
        let row_text = if self.countdown.is_none() {
            "Timer  05:00".to_string()
        } else {
            format!("Timer  {t_str}")
        };
        scene.set_text(nodes.timer_row_label, row_text);
        if let Some(ref btn) = self.timer_toggle_ctrl {
            let lbl = match self.countdown.as_ref() {
                None => "Start",
                Some(cd) if cd.is_done(now_utc) => "Dismiss",
                Some(cd) if cd.paused() => "Resume",
                Some(_) => "Pause",
            };
            if self.last_timer_toggle_label != Some(lbl) {
                self.last_timer_toggle_label = Some(lbl);
                btn.set_label(lbl);
                scene.mark_dirty(
                    nodes.timer_row_toggle_node,
                    DirtyFlags::LAYOUT | DirtyFlags::PAINT,
                );
            }
        }

        // Live header: a line while it is quiet, so a missing pop-out never looks like a fault.
        scene.set_visible(nodes.quiet_note, self.quiet_active || settings.mute_pop_outs);
        if settings.mute_pop_outs {
            scene.set_text(nodes.quiet_note, L10n::t("Pop-outs muted · right-click to switch back on"));
        } else if self.quiet_active {
            let note = if settings.quiet_vips.is_empty() {
                "Quiet until {0}"
            } else {
                "Quiet until {0} · VIPs still pop out"
            };
            scene.set_text(nodes.quiet_note, L10n::format_str(note, &[settings.quiet_until.as_str()]));
        }
        self.sync_row_hover(scene);
        let has_unread = count > 0;
        scene.set_visible(nodes.clear_btn_node, has_unread);

        let mut summary_parts: Vec<String> = Vec::new();
        if self.caps_on {
            summary_parts.push("Caps Lock ON".to_string());
        }
        if !self.online {
            summary_parts.push("Offline".to_string());
        }
        for vpn in &self.active_vpns {
            summary_parts.push(format!("VPN: {vpn}"));
        }
        if let Some(gb) = self.low_disk_gb {
            summary_parts.push(format!("Low disk: {gb:.1} GB free"));
        }
        if self.quiet_active {
            summary_parts.push("Quiet hours active".to_string());
        }
        if let Some(rel) = &self.available_update {
            summary_parts.push(format!("Update {} ready", rel.tag));
        }
        let summary_text = if !summary_parts.is_empty() {
            summary_parts.join(" · ")
        } else if count > 0 {
            format!("{count} unread")
        } else {
            "All caught up".to_string()
        };
        scene.set_text(nodes.status_summary, summary_text);
        set_text_color(
            scene,
            nodes.status_summary,
            if self.available_update.is_some() {
                Color32(look.current.accent)
            } else {
                look.dim_notch
            },
        );

        if let (Some(node), Some((_, status))) = (self.update_row_status, &self.update_install) {
            scene.set_text(node, status);
        }

        if pointer_pressed {
            return;
        }
        let dyn_key = DynamicRowsSnapshotKey {
            items: if settings.messages {
                self.message_groups()
                    .iter()
                    .map(|g| (g.app.clone(), g.title.clone(), g.text.clone(), g.count.to_string(), String::new()))
                    .collect()
            } else {
                Vec::new()
            },
            usb_drives: self
                .usb_drives
                .iter()
                .map(|d| (d.id.clone(), d.name.clone(), d.root.clone()))
                .collect(),
            sensors: self
                .sensor_activities
                .iter()
                .map(|s| (s.camera, s.name.clone()))
                .collect(),
            active_dl: self.active_downloads.first().map(|d| d.name.clone()),
            finished_dl: self.finished_downloads.first().cloned(),
            update_tag: self
                .available_update
                .as_ref()
                .map(|r| (r.tag.clone(), self.update_install.is_some())),
            ink: look.ink.0,
            dim_notch: look.dim_notch.0,
            accent: look.current.accent,
            instrument: look.instrument,
            font_key: look.font_key().to_string(),
        };
        if self.last_dynamic_rows_key.as_ref() == Some(&dyn_key) {
            return;
        }
        self.last_dynamic_rows_key = Some(dyn_key);

        // Rebuild dynamic rows in Live section
        clear_children(scene, nodes.dynamic_rows);

        // Message rows: one per app, newest first, with its count in the brand colour
        // (`RefreshMessages`).
        self.message_rows.clear();
        let groups = if settings.messages { self.message_groups() } else { Vec::new() };
        for group in groups {
            self.add_message_row(scene, nodes.dynamic_rows, look, group);
        }

        // USB drives rows
        for drv in self.usb_drives.clone() {
            let row = scene.add_node(
                nodes.dynamic_rows,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::SPACE_BETWEEN,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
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
            let _ = scene.add_node(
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
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("\u{E88E} {} ({})", drv.name, drv.root),
                    single_line_text_style(look, 11.0, 500, look.ink),
                ))),
            );
            let eject_btn = NotchButton::pill(look, "Eject", None);
            let acts = Arc::clone(&self.pending_actions);
            let drv_id = drv.id.clone();
            eject_btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::EjectDrive(drv_id.clone()));
            })));
            let btn_id = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: auto(),
                        height: length(20.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(FittedPill(eject_btn.clone()))),
            );
            wire_notch_button(scene, btn_id, &eject_btn);
        }

        // Active / recent download row
        if let Some(dl) = self.active_downloads.first() {
            let _ = scene.add_node(
                nodes.dynamic_rows,
                Style {
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("Downloading {}…", dl.name),
                    single_line_text_style(look, 11.0, 500, Color32(look.current.accent)),
                ))),
            );
        } else if let Some((name, path)) = self.finished_downloads.first().cloned() {
            let row = scene.add_node(
                nodes.dynamic_rows,
                Style {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::SPACE_BETWEEN,
                    size: Size {
                        width: percent(1.0),
                        height: auto(),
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
            let _ = scene.add_node(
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
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    format!("Saved {name}"),
                    single_line_text_style(look, 11.0, 400, look.dim_notch),
                ))),
            );
            let show_btn = NotchButton::pill(look, "Show", None);
            let acts = Arc::clone(&self.pending_actions);
            show_btn.set_on_click(Some(Arc::new(move || {
                acts.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(NotifyAction::RevealPath(path.clone()));
            })));
            let btn_id = scene.add_node(
                row,
                Style {
                    size: Size {
                        width: auto(),
                        height: length(20.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Custom(Box::new(FittedPill(show_btn.clone()))),
            );
            wire_notch_button(scene, btn_id, &show_btn);
        }

        // Update available row (`AddUpdateNotification`)
        self.update_row_status = self.available_update.as_ref().map(|rel| {
            crate::windows::notch::updates::add_update_row(
                scene,
                nodes.dynamic_rows,
                look,
                rel,
                self.update_install.as_ref().map(|(_, status)| status.as_str()),
                &self.pending_actions,
            )
        });
    }

    /// The close button takes the count's place while the pointer is over a message row.
    pub fn sync_row_hover(&self, scene: &mut Scene) {
        let hovered_row = self.hovered_row.lock().unwrap_or_else(|p| p.into_inner()).clone();
        for (app, pill, close) in &self.message_rows {
            let hot = hovered_row.as_deref() == Some(app.as_str());
            scene.set_visible(*pill, !hot);
            scene.set_visible(*close, hot);
        }
    }

    /// Unread messages, or none while the messages switch is off (`_messages`).
    pub fn unread_count(&self, settings: &AppSettings) -> usize {
        if settings.messages {
            self.inbox.unread_count()
        } else {
            0
        }
    }

    /// The count on the closed badges: the messages when the closed notch shows them, and the
    /// update (`RefreshMessages`).
    pub fn closed_count(&self, settings: &AppSettings) -> usize {
        let messages = if settings.closed_notch_messages {
            self.unread_count(settings)
        } else {
            0
        };
        messages + usize::from(self.available_update.is_some())
    }

    fn closed_count_text(&self, settings: &AppSettings) -> String {
        count_text(self.closed_count(settings))
    }

    /// The open notch's rows: one per app, the newest first (`RefreshMessages`).
    pub fn message_groups(&self) -> Vec<MessageGroup> {
        let mut groups: Vec<MessageGroup> = Vec::new();
        // Oldest first: the last message of an app is its latest.
        for m in self.inbox.messages() {
            let item = self.inbox.item_of(m);
            match groups.iter_mut().find(|g| g.app.eq_ignore_ascii_case(&m.app)) {
                Some(g) => {
                    g.count += m.count.max(0);
                    g.latest_time = m.time;
                    if !m.count_only || g.display.is_badge {
                        g.display = item;
                    }
                }
                None => groups.push(MessageGroup {
                    app: m.app.clone(),
                    title: String::new(),
                    text: String::new(),
                    count: m.count.max(0),
                    latest_time: m.time,
                    display: item,
                }),
            }
        }
        for g in &mut groups {
            let name = Messengers::get(&g.app).map_or(g.app.as_str(), |a| a.name);
            g.title = if g.display.title.trim().is_empty() {
                name.to_string()
            } else {
                g.display.title.clone()
            };
            g.text = if g.display.is_badge && g.display.body.trim().is_empty() {
                L10n::format_str("{0} unread", &[g.count.to_string().as_str()])
            } else {
                g.display.body.clone()
            };
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.latest_time));
        groups
    }

    /// One app's row: its logo, who wrote what, and the count in its colour. A click opens the
    /// app; the close button over the count marks it read (`DismissibleNotification`).
    fn add_message_row(&mut self, scene: &mut Scene, parent: NodeId, look: &Look, group: MessageGroup) {
        let name = Messengers::get(&group.app).map_or(group.app.as_str(), |a| a.name).to_string();
        let row_btn = NotchButton::row(look, NotchButtonContent::None);
        let acts = Arc::clone(&self.pending_actions);
        let open = group.display.clone();
        row_btn.set_on_click(Some(Arc::new(move || {
            acts.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::OpenMessage(open.clone()));
        })));
        let (pad_l, pad_t, pad_r, pad_b) = look.pick((2.0, 9.0, 4.0, 9.0), (10.0, 8.0, 12.0, 8.0));
        let row = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(pad_l),
                    top: length(pad_t),
                    right: length(pad_r),
                    bottom: length(pad_b),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(8.0),
                },
                ..Default::default()
            },
            NodeKind::Custom(Box::new(row_btn.clone())),
        );
        wire_notch_button(scene, row, &row_btn);
        scene.set_tooltip(row, Some(&format!("{}{}", L10n::t("Open "), name)));
        if let Some(n) = scene.nodes.get_mut(row) {
            let (enter, exit) = (n.handlers.on_pointer_enter.take(), n.handlers.on_pointer_exit.take());
            let (hot_in, hot_out) = (Arc::clone(&self.hovered_row), Arc::clone(&self.hovered_row));
            let (app_in, app_out) = (group.app.clone(), group.app.clone());
            n.handlers.on_pointer_enter = Some(Arc::new(move |id| {
                if let Some(cb) = &enter {
                    cb(id);
                }
                *hot_in.lock().unwrap_or_else(|p| p.into_inner()) = Some(app_in.clone());
            }));
            n.handlers.on_pointer_exit = Some(Arc::new(move |id| {
                if let Some(cb) = &exit {
                    cb(id);
                }
                let mut hot = hot_out.lock().unwrap_or_else(|p| p.into_inner());
                if hot.as_deref() == Some(app_out.as_str()) {
                    *hot = None;
                }
            }));
        }

        crate::windows::notch::messenger_logos::add_app_logo(scene, row, &group.app, 28.0, None, 0.0);
        let col = scene.add_node(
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
                    left: length(10.0),
                    right: length(10.0),
                    top: length(0.0),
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
        let mut texts = vec![(group.title.clone(), 13.0, 600, look.ink)];
        if !group.text.trim().is_empty() {
            texts.push((group.text.clone(), 12.0, 400, look.dim_notch));
        }
        let mut see_through = vec![col];
        for (text, size, weight, color) in texts {
            see_through.push(scene.add_node(
                col,
                Style {
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                    text,
                    single_line_text_style(look, size, weight, color),
                ))),
            ));
        }
        let brand = crate::windows::notch::messenger_logos::brand_color(&group.app);
        let pill = scene.add_node(
            row,
            Style {
                size: Size {
                    width: auto(),
                    height: length(16.0),
                },
                min_size: Size {
                    width: length(16.0),
                    height: length(16.0),
                },
                padding: taffy::Rect {
                    left: length(5.0),
                    right: length(5.0),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(Brush::Solid(brand)),
                border: None,
                radii: [look.pick(3.0, 8.0); 4],
                shadow: None,
            },
        );
        see_through.push(pill);
        see_through.push(scene.add_node(
            pill,
            Style::default(),
            NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
                count_text(group.count.max(0) as usize),
                text_style(look, 11.0, 600, Look::ink_on_color(brand)),
            ))),
        ));
        for id in see_through {
            if let Some(n) = scene.nodes.get_mut(id) {
                n.handlers.transparent_to_hit = true;
            }
        }

        let close_btn = NotchButton::default_round(look, NotchButtonContent::Icon('\u{E711}', 10.0));
        let acts = Arc::clone(&self.pending_actions);
        let app = group.app.clone();
        close_btn.set_on_click(Some(Arc::new(move || {
            acts.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(NotifyAction::MarkAppRead(app.clone()));
        })));
        let close = scene.add_node(
            row,
            Style {
                size: Size {
                    width: length(26.0),
                    height: length(26.0),
                },
                flex_shrink: 0.0,
                margin: taffy::Rect {
                    left: length(0.0),
                    right: length(-5.0),
                    top: length(-5.0),
                    bottom: length(-5.0),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Custom(Box::new(close_btn.clone())),
        );
        wire_notch_button(scene, close, &close_btn);
        scene.set_tooltip(close, Some(&L10n::t("Dismiss notification")));
        self.message_rows.push((group.app, pill, close));
    }

    /// The app logos in the closed badge, beside the music and in the message pop-out
    /// (`PopulateAppLogos`, `ShowMessage`); the instrument look shows only the count.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_message_logos(
        &mut self,
        scene: &mut Scene,
        textures: &mut TextureStore,
        settings: &AppSettings,
        look: &Look,
        media_logos: NodeId,
        media_pill: NodeId,
        media_text: NodeId,
    ) {
        let Some(nodes) = self.nodes else { return };
        for (app, decoded) in self.pending_icons.drain(..) {
            if self.icon_textures.len() >= 128 {
                for (_, old) in self.icon_textures.drain() {
                    if let Some(old) = old {
                        textures.remove(old);
                    }
                }
            }
            let texture = decoded.map(|img| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&app, &mut hasher);
                let id = TextureId(0x4C00_0000_0000_0000 | (std::hash::Hasher::finish(&hasher) & 0x00FF_FFFF_FFFF_FFFF));
                textures.insert_rgba_premul(id, img.width, img.height, img.rgba_premul);
                id
            });
            self.icon_textures.insert(app, texture);
        }

        let closed = self.closed_count(settings);
        scene.set_visible(media_pill, closed > 0);
        scene.set_text(media_text, count_text(closed));
        let show_logos = !look.instrument && settings.closed_notch_messages && settings.messages;
        let apps: Vec<String> = if show_logos {
            self.message_groups().into_iter().map(|g| g.app).collect()
        } else {
            Vec::new()
        };
        let popup_app = self.popup_message.as_ref().map(|m| m.app.clone());
        let key = (apps.clone(), popup_app.clone(), [nodes.badge_logos, media_logos, nodes.message_logo]);
        if self.last_logos_key.as_ref() == Some(&key) {
            return;
        }
        self.last_logos_key = Some(key);
        use crate::state::{BADGE_LOGO_SIZE, BADGE_LOGO_SPACING, MEDIA_BADGE_LOGO_SIZE};
        use crate::windows::notch::messenger_logos::add_app_logo;
        for (host, size) in [
            (nodes.badge_logos, BADGE_LOGO_SIZE as f32),
            (media_logos, MEDIA_BADGE_LOGO_SIZE as f32),
        ] {
            clear_children(scene, host);
            for app in &apps {
                let icon = self.icon_textures.get(app).copied().flatten();
                add_app_logo(scene, host, app, size, icon, BADGE_LOGO_SPACING as f32);
            }
        }
        scene.set_visible(media_logos, !apps.is_empty());
        clear_children(scene, nodes.message_logo);
        if let Some(app) = popup_app {
            let icon = self.icon_textures.get(&app).copied().flatten();
            add_app_logo(scene, nodes.message_logo, &app, 28.0, icon, 0.0);
        }
    }

    pub fn invoke_task_extra(&self) {
        if let Some(cb) = &self.on_task_extra {
            cb();
        } else if let (Some(task), Some(cb)) = (&self.task, &self.on_task_action) {
            let idx = if task.primary_label.is_some() { 2 } else { 0 };
            cb(task.tag.clone(), idx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::notify::DownloadEvent;
    use holm_platform::{NotificationSnapshot, SystemNotification};

    fn toast(id: u32, app_id: &str, name: &str, lines: &[&str], time: Timestamp) -> SystemNotification {
        SystemNotification {
            id,
            app_id: Some(app_id.into()),
            app_name: Some(name.into()),
            lines: lines.iter().map(|l| l.to_string()).collect(),
            time,
        }
    }

    fn badges(pairs: &[(&str, &str)]) -> NotificationSnapshot {
        NotificationSnapshot {
            toasts: None,
            badges: Some(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
            revisions: None,
        }
    }

    #[test]
    fn inbox_counts_messengers_and_badges_but_only_pops_other_apps() {
        let now = Timestamp::now();
        let mut inbox = Inbox::new();
        inbox.start_watching(now - SignedDuration::from_secs(5));
        let snap = NotificationSnapshot {
            toasts: Some(vec![
                toast(1, "org.telegram.desktop", "Telegram", &["Alice", "Hey there"], now),
                toast(2, "com.noisy.app", "Noisy", &["Spam", "more", "text"], now),
            ]),
            badges: Some(HashMap::from([("Slack".into(), "3".into())])),
            revisions: None,
        };
        let update = inbox.apply_snapshot(&snap, true, &[], &[]);
        assert!(update.changed);
        assert_eq!(update.arrived.as_ref().map(|m| m.app.as_str()), Some("telegram"));
        // Another app only pops out: its first line is the title, the rest the text.
        let other = update.other.unwrap();
        assert_eq!((other.title.as_str(), other.text.as_str()), ("Spam", "more · text"));
        assert_eq!(inbox.items().len(), 2);
        assert_eq!(inbox.unread_count(), 4);
        assert_eq!(inbox.app_id_of("telegram"), Some("org.telegram.desktop"));
        let slack = inbox.items().iter().find(|i| i.app == "slack").unwrap();
        assert!(slack.is_badge);
        assert_eq!(slack.body, "3 unread messages");

        // A muted messenger counts nothing; switched on again, it does.
        assert!(inbox.refilter(&["telegram".into()]));
        assert_eq!(inbox.unread_count(), 3);
        assert!(inbox.refilter(&[]));

        let (changed, _) = inbox.mark_read(Some("telegram"), &[], None);
        assert!(changed);
        assert_eq!(inbox.items().len(), 1);
        assert!(inbox.is_read_toast(1));

        let many: Vec<SystemNotification> = (10..300)
            .map(|i| toast(i, "org.telegram.desktop", "Telegram", &["Bob", "Hi"], now))
            .collect();
        inbox.apply_snapshot(
            &NotificationSnapshot { toasts: Some(many), badges: None, revisions: None },
            true,
            &[],
            &[],
        );
        let mut receipts = Vec::new();
        let (_, saved) = inbox.mark_read(Some("telegram"), &[], Some(&mut receipts));
        assert!(saved);
        assert_eq!(receipts.len(), INBOX_READ_CAP);
        assert_eq!(inbox.remembered_read_count(), INBOX_READ_CAP);
    }

    #[test]
    fn badge_counts_what_is_unread_since_you_looked_and_pops_the_count() {
        let mut inbox = Inbox::new();
        inbox.start_watching(Timestamp::now());
        // The number at start is unread, without a pop-out.
        inbox.apply_snapshot(&badges(&[("com.squirrel.Discord.Discord", "2")]), false, &[], &[]);
        assert!(!inbox.take_badge_pop_due());
        assert_eq!(inbox.unread_count(), 2);

        // Looked at Discord: nothing unread, though its badge still says 2.
        inbox.mark_read(Some("discord"), &[], None);
        assert_eq!(inbox.unread_count(), 0);
        let update = inbox.apply_snapshot(&badges(&[("com.squirrel.Discord.Discord", "3")]), false, &[], &[]);
        assert!(update.changed && update.arrived.is_none());
        assert_eq!(inbox.unread_count(), 1);
        assert!(inbox.take_badge_pop_due());

        // 1.5 s later no notification said more: the count pops out.
        let popped = inbox.pop_badge_count(&[]).arrived.unwrap();
        assert!(popped.count_only);
        assert_eq!(popped.text, "1 unread message");
        assert!(inbox.pop_badge_count(&[]).arrived.is_none());

        // The app clears its count: its messages are read.
        inbox.apply_snapshot(&badges(&[("com.squirrel.Discord.Discord", "0")]), false, &[], &[]);
        assert_eq!(inbox.unread_count(), 0);
    }

    #[test]
    fn a_web_messenger_opens_its_site_and_rows_group_per_app() {
        let now = Timestamp::now();
        let mut ctrl = NotifyCenterController::new();
        ctrl.inbox.start_watching(now - SignedDuration::from_secs(5));
        let snap = NotificationSnapshot {
            toasts: Some(vec![
                toast(1, "", "Google Chrome", &["Alice", "Lunch?", "web.whatsapp.com"], now),
                toast(2, "", "Google Chrome", &["Bob", "Later", "web.whatsapp.com"], now + SignedDuration::from_secs(1)),
                toast(3, "com.squirrel.slack.slack", "Slack", &["Carol", "Ping"], now - SignedDuration::from_secs(1)),
            ]),
            badges: None,
            revisions: None,
        };
        ctrl.inbox.apply_snapshot(&snap, false, &[], &[]);
        let groups = ctrl.message_groups();
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].app.as_str(), groups[0].count), ("whatsapp", 2));
        assert_eq!((groups[0].title.as_str(), groups[0].text.as_str()), ("Bob", "Later"));
        assert_eq!(groups[0].display.site.as_deref(), Some("web.whatsapp.com"));
        // A browser's id never opens the messenger.
        assert_eq!(ctrl.inbox.app_id_of("whatsapp"), None);
        assert_eq!(groups[1].app, "slack");
    }

    #[test]
    fn inbox_retains_baseline_across_restarts_without_false_pop() {
        let mut inbox = Inbox::new();
        let snap = NotificationSnapshot {
            toasts: Some(vec![SystemNotification {
                id: 77,
                app_id: Some("app".into()),
                app_name: Some("App".into()),
                lines: vec!["Old".into()],
                time: Timestamp::now(),
            }]),
            badges: None,
            revisions: None,
        };
        let arrived = inbox.apply(&snap, true, &[]);
        assert!(!arrived);
        assert_eq!(inbox.items().len(), 0);
    }

    #[test]
    fn privacy_dots_and_volume_peek_timers_work() {
        let mut scene = Scene::new();
        let look = Look::from_settings(&AppSettings::default());
        let island = scene.add_node(
            scene.root,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let live = scene.add_node(
            scene.root,
            Style::default(),
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let mut ctrl = NotifyCenterController::new();
        ctrl.build_views(&mut scene, island, live, &look);
        let mut motion = MotionScheduler::default();

        ctrl.cam_active = true;
        ctrl.mic_active = true;
        ctrl.mic_muted = true;
        ctrl.place_privacy_dots(&mut scene, 240.0, false, false);
        let nodes = ctrl.nodes.unwrap();
        assert!(scene.nodes.get(nodes.privacy_host).unwrap().visible);
        assert!(scene.nodes.get(nodes.cam_dot).unwrap().visible);
        assert!(scene.nodes.get(nodes.mic_dot).unwrap().visible);

        ctrl.show_volume(0.8, false, 1.0, &mut motion);
        assert!(ctrl.is_volume_active(1.5));
        ctrl.on_timer_expired(
            crate::state::timers::TIMER_VOLUME_1600MS,
            3.0,
            &PlatformServices::default(),
            &mut motion,
        );
        assert!(!ctrl.is_volume_active(3.0));

        // A click elsewhere clears what leaves by itself; a task that waits for an answer stays.
        assert!(!ctrl.has_passing_popout(3.0));
        ctrl.show_task("Send file?", "notes.txt");
        assert!(!ctrl.has_passing_popout(3.0));
        ctrl.show_volume(0.5, false, 3.0, &mut motion);
        assert!(ctrl.has_passing_popout(3.5));
        ctrl.clear_popouts(3.5, &mut motion);
        assert!(!ctrl.has_passing_popout(3.5));
        assert!(ctrl.is_task_active());
        ctrl.hide_task();

        let dl = Download {
            temp_path: PathBuf::from("/tmp/f.crdownload"),
            name: "f.zip".into(),
            bytes: 1024 * 1024,
            bytes_per_second: 512.0 * 1024.0,
            started: Timestamp::now(),
            deleted_at: None,
            last_bytes: 0,
            last_sample: Timestamp::now(),
        };
        ctrl.handle_download_event(
            DownloadEvent::Started(dl.clone()),
            &PlatformServices::default(),
            2.0,
            &mut motion,
        );
        assert!(ctrl.is_download_active(2.5));
        ctrl.handle_download_event(
            DownloadEvent::Finished(dl, PathBuf::from("/tmp/f.zip")),
            &PlatformServices::default(),
            3.0,
            &mut motion,
        );
        assert!(ctrl.active_downloads.is_empty());
        assert_eq!(ctrl.finished_downloads.len(), 1);
    }
}

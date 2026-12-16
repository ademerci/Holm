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
};
use holm_ui::display_list::Brush;
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{
    BatteryGlyph, Color32, DirtyFlags, GifPlayer, Look, MotionScheduler, NodeId, NodeKind, NotchButton,
    Scene, TextureStore, UpdateBadge,
};
use jiff::{SignedDuration, Timestamp};
use taffy::prelude::*;

use crate::windows::notch::ai_wings::{FittedPill, set_text_color, wire_notch_button};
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
}

/// Entry in the unified notification inbox (`Holm.App/Inbox.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxItem {
    pub id: String,
    pub toast_id: Option<u32>,
    pub app_id: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub count: u32,
    pub time: Timestamp,
    pub is_badge: bool,
}

/// Pure notification + badge aggregator matching `Holm.App/Inbox.cs`.
#[derive(Debug, Clone)]
pub struct Inbox {
    read_order: VecDeque<u32>,
    read_set: HashSet<u32>,
    seen_toasts: HashMap<u32, SystemNotification>,
    watching_since: Option<Timestamp>,
    app_ids_by_name: HashMap<String, String>,
    raw_toasts: Vec<SystemNotification>,
    raw_badges: HashMap<String, String>,
    prev_revisions: HashMap<String, String>,
    seeded: bool,
    items: Vec<InboxItem>,
    pub badge_total: u32,
    pub other_arrived: bool,
    pub other_summary: String,
}

/// Converts a `jiff::Timestamp` to .NET `DateTimeOffset.UtcTicks` (100ns ticks since 0001-01-01).
pub fn is_messenger_popup_muted(app_id: &str, app_name: &str, settings: &AppSettings) -> bool {
    if !settings.teams_popups
        && (Messengers::is_teams(Some(app_id)) || Messengers::is_teams(Some(app_name)))
    {
        return true;
    }
    !settings.spotify_popups
        && (Messengers::is_spotify(Some(app_id)) || Messengers::is_spotify(Some(app_name)))
}

pub fn timestamp_to_dotnet_ticks(ts: Timestamp) -> i64 {
    const UNIX_EPOCH_DOTNET_TICKS: i64 = 621_355_968_000_000_000;
    UNIX_EPOCH_DOTNET_TICKS + ts.as_second() * 10_000_000 + (ts.subsec_nanosecond() as i64) / 100
}

impl Default for Inbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Inbox {
    pub fn new() -> Self {
        Self {
            read_order: VecDeque::new(),
            read_set: HashSet::new(),
            seen_toasts: HashMap::new(),
            watching_since: None,
            app_ids_by_name: HashMap::new(),
            raw_toasts: Vec::new(),
            raw_badges: HashMap::new(),
            prev_revisions: HashMap::new(),
            seeded: false,
            items: Vec::new(),
            badge_total: 0,
            other_arrived: false,
            other_summary: String::new(),
        }
    }

    pub fn start_watching(&mut self, since: Timestamp) {
        self.watching_since = Some(since);
    }

    pub fn watching_since(&self) -> Option<Timestamp> {
        self.watching_since
    }

    pub fn reset(&mut self) {
        self.read_order.clear();
        self.read_set.clear();
        self.seen_toasts.clear();
        self.watching_since = None;
        self.app_ids_by_name.clear();
        self.raw_toasts.clear();
        self.raw_badges.clear();
        self.prev_revisions.clear();
        self.seeded = false;
        self.items.clear();
        self.badge_total = 0;
        self.other_arrived = false;
        self.other_summary.clear();
    }

    fn toast_app_key(t: &SystemNotification) -> String {
        let app_id = t.app_id.as_deref().unwrap_or("");
        let app_name = t.app_name.as_deref().unwrap_or(app_id);
        Messengers::for_app(t.app_id.as_deref(), t.app_name.as_deref())
            .map(|m| m.key.to_string())
            .unwrap_or_else(|| app_name.to_string())
    }

    fn toast_same_content(a: &SystemNotification, b: &SystemNotification) -> bool {
        a.app_id == b.app_id
            && a.app_name == b.app_name
            && a.time == b.time
            && a.lines == b.lines
    }

    fn unmark_read_toast(&mut self, tid: u32) {
        if self.read_set.remove(&tid) {
            self.read_order.retain(|&id| id != tid);
        }
    }

    pub fn apply(
        &mut self,
        snap: &NotificationSnapshot,
        every_app: bool,
        excluded_apps: &[String],
        retains_across_restarts: bool,
    ) -> bool {
        self.apply_with_saved_read(
            snap,
            every_app,
            excluded_apps,
            retains_across_restarts,
            &[],
        )
        .0
    }

    /// Applies `snap` using `watching_since` (if set via `start_watching`) and `saved_read` receipts
    /// (`ReadToast`), clearing read suppression whenever an existing toast ID is reused with new
    /// content or time (`CheckNotificationRestart` parity). Returns `(arrived, latest_popped_item)`.
    pub fn apply_with_saved_read(
        &mut self,
        snap: &NotificationSnapshot,
        every_app: bool,
        excluded_apps: &[String],
        retains_across_restarts: bool,
        saved_read: &[ReadToast],
    ) -> (bool, Option<InboxItem>) {
        let mut arrived = false;
        let mut latest_summary = String::new();
        let mut popped_item: Option<InboxItem> = None;

        if let Some(toasts) = snap.toasts.as_ref() {
            let present: HashSet<u32> = toasts.iter().map(|t| t.id).collect();
            if let Some(watching_since) = self.watching_since {
                for t in toasts {
                    let app_id = t.app_id.as_deref().unwrap_or("");
                    let app_name = t.app_name.as_deref().unwrap_or(app_id);
                    let app_key = Self::toast_app_key(t);
                    if let Some(id) = t.app_id.as_ref() {
                        if let Some(m) = Messengers::for_app(Some(id), t.app_name.as_deref()) {
                            self.app_ids_by_name.insert(m.key.to_string(), id.clone());
                        }
                        if let Some(name) = t.app_name.as_ref() {
                            self.app_ids_by_name
                                .insert(name.to_ascii_lowercase(), id.clone());
                        }
                    }

                    let prev = self.seen_toasts.get(&t.id).cloned();
                    let seen = prev.is_some();
                    let changed = prev
                        .as_ref()
                        .is_some_and(|old| !Self::toast_same_content(old, t));
                    if !seen || changed {
                        self.seen_toasts.insert(t.id, t.clone());
                        self.unmark_read_toast(t.id);
                        let ticks = timestamp_to_dotnet_ticks(t.time);
                        let saved_match = !seen
                            && saved_read.iter().any(|r| {
                                r.id == t.id
                                    && r.app.eq_ignore_ascii_case(&app_key)
                                    && r.utc_ticks == ticks
                            });
                        if saved_match {
                            self.record_read_toast(t.id);
                        } else {
                            let shown = every_app
                                || Messengers::for_app(t.app_id.as_deref(), t.app_name.as_deref())
                                    .is_some();
                            let live = t.time >= watching_since;
                            if live && shown && !Self::is_excluded(app_id, app_name, excluded_apps)
                            {
                                arrived = true;
                                let title = t
                                    .lines
                                    .first()
                                    .cloned()
                                    .unwrap_or_else(|| app_name.to_string());
                                let body = if t.lines.len() > 1 {
                                    t.lines[1..].join(" · ")
                                } else {
                                    String::new()
                                };
                                latest_summary = if title.is_empty() {
                                    app_name.to_string()
                                } else {
                                    format!("{app_name}: {title}")
                                };
                                if popped_item
                                    .as_ref()
                                    .is_none_or(|cur| t.time >= cur.time)
                                {
                                    popped_item = Some(InboxItem {
                                        id: format!("toast:{}", t.id),
                                        toast_id: Some(t.id),
                                        app_id: app_id.to_string(),
                                        app_name: app_name.to_string(),
                                        title,
                                        body,
                                        count: 1,
                                        time: t.time,
                                        is_badge: false,
                                    });
                                }
                            }
                        }
                    }
                }
                self.seen_toasts.retain(|id, _| present.contains(id));
                let retained_ids: Vec<u32> = self
                    .read_order
                    .iter()
                    .copied()
                    .filter(|id| present.contains(id))
                    .collect();
                self.read_order = retained_ids.into_iter().collect();
                self.read_set.retain(|id| present.contains(id));
            } else if !self.seeded && retains_across_restarts {
                for t in toasts {
                    self.seen_toasts.insert(t.id, t.clone());
                    self.record_read_toast(t.id);
                }
            } else {
                for t in toasts {
                    if let (Some(name), Some(id)) = (t.app_name.as_ref(), t.app_id.as_ref()) {
                        self.app_ids_by_name
                            .insert(name.to_ascii_lowercase(), id.clone());
                    }
                    let prev = self.seen_toasts.get(&t.id).cloned();
                    let is_known_prev = self.raw_toasts.iter().any(|old| old.id == t.id);
                    let changed = prev
                        .as_ref()
                        .is_some_and(|old| !Self::toast_same_content(old, t));
                    if changed {
                        self.unmark_read_toast(t.id);
                    }
                    self.seen_toasts.insert(t.id, t.clone());
                    if (!is_known_prev || changed) && !self.read_set.contains(&t.id) {
                        let app_id = t.app_id.as_deref().unwrap_or("");
                        let app_name = t.app_name.as_deref().unwrap_or(app_id);
                        if !Self::is_excluded(app_id, app_name, excluded_apps) {
                            arrived = true;
                            let title = t.lines.first().cloned().unwrap_or_default();
                            latest_summary = if title.is_empty() {
                                app_name.to_string()
                            } else {
                                format!("{app_name}: {title}")
                            };
                        }
                    }
                }
            }
            self.raw_toasts = toasts.clone();
        }

        if let Some(badges) = snap.badges.as_ref() {
            for (app, glyph) in badges {
                let next_count = glyph.trim().parse::<i32>().unwrap_or(0).max(0);
                let prev_count = self
                    .raw_badges
                    .get(app)
                    .and_then(|g| g.trim().parse::<i32>().ok())
                    .unwrap_or(0)
                    .max(0);
                if next_count > prev_count && !Self::is_excluded(app, app, excluded_apps) {
                    arrived = true;
                    if latest_summary.is_empty() {
                        latest_summary = format!("{app} ({next_count})");
                    }
                }
            }
            self.raw_badges = badges.clone();
        }

        if let Some(revisions) = snap.revisions.as_ref() {
            if self.seeded {
                for (app, rev) in revisions {
                    let changed = self
                        .prev_revisions
                        .get(app)
                        .is_some_and(|old| old != rev)
                        || (!self.prev_revisions.contains_key(app) && !rev.is_empty());
                    if changed && !Self::is_excluded(app, app, excluded_apps) {
                        arrived = true;
                        if latest_summary.is_empty() {
                            latest_summary = app.clone();
                        }
                    }
                }
            }
            self.prev_revisions = revisions.clone();
        }

        self.seeded = true;
        self.rebuild_items(every_app, excluded_apps);
        if arrived {
            self.other_arrived = true;
            if !latest_summary.is_empty() {
                self.other_summary = latest_summary;
            }
        }
        (arrived, popped_item)
    }

    pub fn refilter(&mut self, every_app: bool, excluded_apps: &[String]) {
        self.rebuild_items(every_app, excluded_apps);
    }

    /// Marks all notifications matching `app_key` (messenger key, `app_name`, or `app_id`) read
    /// and optionally appends minimal `ReadToast` receipts (`id`, `app`, `utc_ticks`) without
    /// persisting sender/message text (`CheckNotificationRestart` parity).
    pub fn mark_app_read(
        &mut self,
        app_key: &str,
        every_app: bool,
        excluded_apps: &[String],
        mut saved_read: Option<&mut Vec<ReadToast>>,
    ) -> bool {
        let mut changed = false;
        let toasts = self.raw_toasts.clone();
        for t in &toasts {
            let key = Self::toast_app_key(t);
            let app_id = t.app_id.as_deref().unwrap_or("");
            let app_name = t.app_name.as_deref().unwrap_or("");
            if key.eq_ignore_ascii_case(app_key)
                || app_id.eq_ignore_ascii_case(app_key)
                || app_name.eq_ignore_ascii_case(app_key)
            {
                if !self.read_set.contains(&t.id) {
                    changed = true;
                }
                self.record_read_toast(t.id);
                if let Some(ref mut list) = saved_read {
                    let receipt = ReadToast {
                        id: t.id,
                        app: key,
                        utc_ticks: timestamp_to_dotnet_ticks(t.time),
                    };
                    if !list.contains(&receipt) {
                        list.push(receipt);
                        if list.len() > INBOX_READ_CAP {
                            let drop_count = list.len() - INBOX_READ_CAP;
                            list.drain(0..drop_count);
                        }
                    }
                }
            }
        }
        let badge_keys: Vec<String> = self
            .raw_badges
            .keys()
            .filter(|k| {
                k.eq_ignore_ascii_case(app_key)
                    || Messengers::for_app(Some(k.as_str()), Some(k.as_str()))
                        .is_some_and(|m| m.key.eq_ignore_ascii_case(app_key))
            })
            .cloned()
            .collect();
        for k in badge_keys {
            self.raw_badges.remove(&k);
            changed = true;
        }
        self.rebuild_items(every_app, excluded_apps);
        changed
    }

    fn push_saved_read(list: &mut Vec<ReadToast>, t: &SystemNotification) -> bool {
        let receipt = ReadToast {
            id: t.id,
            app: Self::toast_app_key(t),
            utc_ticks: timestamp_to_dotnet_ticks(t.time),
        };
        if !list.contains(&receipt) {
            list.push(receipt);
            if list.len() > INBOX_READ_CAP {
                let drop_count = list.len() - INBOX_READ_CAP;
                list.drain(0..drop_count);
            }
            true
        } else {
            false
        }
    }

    pub fn mark_read(&mut self, id: &str, every_app: bool, excluded_apps: &[String]) {
        let _ = self.mark_read_and_save(id, every_app, excluded_apps, None);
    }

    pub fn mark_read_and_save(
        &mut self,
        id: &str,
        every_app: bool,
        excluded_apps: &[String],
        mut saved_read: Option<&mut Vec<ReadToast>>,
    ) -> bool {
        let mut saved_changed = false;
        if let Some(rest) = id.strip_prefix("toast:") {
            if let Ok(tid) = rest.parse::<u32>() {
                self.record_read_toast(tid);
                if let Some(ref mut list) = saved_read
                    && let Some(t) = self.raw_toasts.iter().find(|t| t.id == tid)
                {
                    saved_changed = Self::push_saved_read(list, t);
                }
            }
        } else if let Some(app) = id.strip_prefix("badge:") {
            self.raw_badges.remove(app);
        }
        self.rebuild_items(every_app, excluded_apps);
        saved_changed
    }

    pub fn clear_all(&mut self, every_app: bool, excluded_apps: &[String]) {
        let _ = self.clear_all_and_save(every_app, excluded_apps, None);
    }

    pub fn clear_all_and_save(
        &mut self,
        every_app: bool,
        excluded_apps: &[String],
        mut saved_read: Option<&mut Vec<ReadToast>>,
    ) -> bool {
        let mut saved_changed = false;
        let toasts = self.raw_toasts.clone();
        for t in &toasts {
            self.record_read_toast(t.id);
            if let Some(ref mut list) = saved_read
                && Self::push_saved_read(list, t)
            {
                saved_changed = true;
            }
        }
        self.raw_badges.clear();
        self.other_arrived = false;
        self.other_summary.clear();
        self.rebuild_items(every_app, excluded_apps);
        saved_changed
    }

    pub fn unread_count(&self) -> usize {
        let toast_count = self.items.iter().filter(|i| !i.is_badge).count();
        toast_count + self.badge_total as usize
    }

    pub fn items(&self) -> &[InboxItem] {
        &self.items
    }

    pub fn app_id_of(&self, name_or_id: &str) -> Option<&str> {
        self.app_ids_by_name
            .get(&name_or_id.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub fn is_read_toast(&self, tid: u32) -> bool {
        self.read_set.contains(&tid)
    }

    pub fn remembered_read_count(&self) -> usize {
        self.read_order.len()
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

    fn is_excluded(app_id: &str, app_name: &str, excluded_apps: &[String]) -> bool {
        excluded_apps.iter().any(|ex| {
            let ex_t = ex.trim();
            !ex_t.is_empty()
                && (ex_t.eq_ignore_ascii_case(app_id) || ex_t.eq_ignore_ascii_case(app_name))
        })
    }

    fn rebuild_items(&mut self, every_app: bool, excluded_apps: &[String]) {
        let mut out = Vec::new();
        let mut total_badges: u32 = 0;

        for t in &self.raw_toasts {
            if self.read_set.contains(&t.id) {
                continue;
            }
            let app_id = t.app_id.clone().unwrap_or_default();
            let app_name = t
                .app_name
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| app_id.clone());
            if !every_app && Messengers::for_app(Some(&app_id), Some(&app_name)).is_none() {
                continue;
            }
            if Self::is_excluded(&app_id, &app_name, excluded_apps) {
                continue;
            }
            let title = t.lines.first().cloned().unwrap_or_else(|| app_name.clone());
            let body = if t.lines.len() > 1 {
                t.lines[1..].join(" · ")
            } else {
                String::new()
            };
            out.push(InboxItem {
                id: format!("toast:{}", t.id),
                toast_id: Some(t.id),
                app_id,
                app_name,
                title,
                body,
                count: 1,
                time: t.time,
                is_badge: false,
            });
        }

        for (app, glyph) in &self.raw_badges {
            if Self::is_excluded(app, app, excluded_apps) {
                continue;
            }
            if !every_app && Messengers::for_app(Some(app), Some(app)).is_none() {
                continue;
            }
            let cnt = glyph.trim().parse::<i32>().unwrap_or(0).max(0) as u32;
            if cnt == 0 && glyph.trim().is_empty() {
                continue;
            }
            let display_cnt = cnt.max(1);
            total_badges = total_badges.saturating_add(display_cnt);
            out.push(InboxItem {
                id: format!("badge:{app}"),
                toast_id: None,
                app_id: app.clone(),
                app_name: app.clone(),
                title: format!("{app} ({display_cnt})"),
                body: String::from("Unread badge"),
                count: display_cnt,
                time: Timestamp::now(),
                is_badge: true,
            });
        }

        out.sort_by_key(|a| std::cmp::Reverse(a.time));
        self.items = out;
        self.badge_total = total_badges;
    }
}

/// Active notification-center actions surfaced to `NotchWindow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyAction {
    OpenApp(String),
    RevealPath(PathBuf),
    OpenStorage,
    DismissPopup,
    MarkItemRead(String),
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
    pub update_badge: NodeId,

    pub message_view: NodeId,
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

    pub fn start_download_watcher(&mut self, folder: PathBuf, folder_wait: Option<FolderWait>) {
        let watcher = DownloadWatcher::new(folder);
        if let Some(wait) = folder_wait {
            watcher.set_folder_wait(wait);
        }
        let queue = Arc::clone(&self.pending_dl_events);
        watcher.on_event(move |ev| {
            queue.lock().unwrap_or_else(|p| p.into_inner()).push(ev);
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
    ) {
        let events: Vec<DownloadEvent> = {
            let mut guard = self
                .pending_dl_events
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *guard)
        };
        for ev in events {
            self.handle_download_event(ev, platform, now_s, motion);
        }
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
            update_badge,
            message_view,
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
        let retains = platform.notifications.retains_toasts_across_restarts();
        let (arrived, popped_item) = self.inbox.apply_with_saved_read(
            snap,
            settings.all_notifications,
            &settings.muted_apps,
            retains,
            &settings.read_toasts,
        );

        if let Some(badges) = snap.badges.as_ref() {
            let mut total_msg_count = 0i32;
            for m in Messengers::all() {
                if let Some(c) = NotificationBadges::count_for(
                    badges.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                    m,
                ) {
                    total_msg_count += c;
                }
            }
            let _ = self.messenger_badges.update(total_msg_count, false);
        }

        if arrived {
            if let Some(top) = popped_item.or_else(|| self.inbox.items().first().cloned()) {
                if !self.is_message_silenced(
                    &top.app_id,
                    &top.app_name,
                    &top.title,
                    Some(settings),
                ) {
                    self.badge_pop_until_s = now_s + BADGE_POP_SECONDS;
                    motion.set_timer(notify_timers::BADGE_POP, BADGE_POP_SECONDS, true, now_s);
                    if !top.is_badge
                        && !is_messenger_popup_muted(&top.app_id, &top.app_name, settings)
                    {
                        self.popup_message = Some(top);
                        self.message_until_s = now_s + POPUP_TIMEOUT_SECONDS;
                        motion.set_timer(
                            notify_timers::POPUP_AUTO,
                            POPUP_TIMEOUT_SECONDS,
                            true,
                            now_s,
                        );
                    }
                }
            } else if !self.quiet_active {
                self.badge_pop_until_s = now_s + BADGE_POP_SECONDS;
                motion.set_timer(notify_timers::BADGE_POP, BADGE_POP_SECONDS, true, now_s);
            }
        }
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
                app_id: msg.app.clone(),
                app_name: msg.app,
                title,
                body: msg.text,
                count: msg.count.max(1) as u32,
                time: msg.time,
                is_badge: msg.count_only,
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
                    self.inbox.other_arrived = false;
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
        _settings: &AppSettings,
        look: &Look,
        now_s: f64,
        pointer_pressed: bool,
    ) {
        let Some(nodes) = self.nodes else { return };

        // Badge view
        let count = self.inbox.unread_count();
        scene.set_text(
            nodes.badge_label,
            if count > 99 {
                "99+".to_string()
            } else {
                count.max(1).to_string()
            },
        );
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

        // Live header flags
        scene.set_visible(nodes.quiet_note, self.quiet_active);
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
            items: self
                .inbox
                .items()
                .iter()
                .take(4)
                .map(|i| {
                    (
                        i.id.clone(),
                        i.app_id.clone(),
                        i.app_name.clone(),
                        i.title.clone(),
                        i.body.clone(),
                    )
                })
                .collect(),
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

        // Message rows (top 4)
        for item in self.inbox.items().iter().take(4).cloned() {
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
            let label = if item.body.is_empty() {
                format!("{} — {}", item.app_name, item.title)
            } else {
                format!("{}: {}", item.title, item.body)
            };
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
                    label,
                    single_line_text_style(look, 11.0, 500, look.ink),
                ))),
            );
            let open_btn = NotchButton::pill(look, "Open", None);
            let acts = Arc::clone(&self.pending_actions);
            let item_id = item.id.clone();
            let app_target = if item.app_id.is_empty() {
                item.app_name.clone()
            } else {
                item.app_id.clone()
            };
            open_btn.set_on_click(Some(Arc::new(move || {
                let mut guard = acts.lock().unwrap_or_else(|p| p.into_inner());
                guard.push(NotifyAction::MarkItemRead(item_id.clone()));
                guard.push(NotifyAction::OpenApp(app_target.clone()));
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
                NodeKind::Custom(Box::new(FittedPill(open_btn.clone()))),
            );
            wire_notch_button(scene, btn_id, &open_btn);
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

    #[test]
    fn inbox_applies_toasts_and_badges_with_exclusion_and_fifo_read_cap() {
        let mut inbox = Inbox::new();
        let snap = NotificationSnapshot {
            toasts: Some(vec![
                SystemNotification {
                    id: 1,
                    app_id: Some("org.telegram.desktop".into()),
                    app_name: Some("Telegram".into()),
                    lines: vec!["Alice".into(), "Hey there".into()],
                    time: Timestamp::now(),
                },
                SystemNotification {
                    id: 2,
                    app_id: Some("com.noisy.app".into()),
                    app_name: Some("Noisy".into()),
                    lines: vec!["Spam".into()],
                    time: Timestamp::now(),
                },
            ]),
            badges: Some(HashMap::from([("Slack".into(), "3".into())])),
            revisions: None,
        };
        let arrived = inbox.apply(&snap, true, &["Noisy".into()], false);
        assert!(arrived);
        assert_eq!(inbox.items().len(), 2);
        assert_eq!(inbox.unread_count(), 4);
        assert_eq!(inbox.app_id_of("telegram"), Some("org.telegram.desktop"));

        inbox.mark_read("toast:1", true, &["Noisy".into()]);
        assert_eq!(inbox.items().len(), 1);
        assert!(inbox.is_read_toast(1));

        for i in 10..300 {
            inbox.mark_read(&format!("toast:{i}"), true, &[]);
        }
        assert_eq!(inbox.remembered_read_count(), INBOX_READ_CAP);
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
        let arrived = inbox.apply(&snap, true, &[], true);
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

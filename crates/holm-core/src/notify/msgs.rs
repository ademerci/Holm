//! N2 to N7: notifications, badges, counts, rows, read marks, switches and access.

use super::view::{
    CountLogo, Hint, Logo, MessageRow, MessagesMenu, NotifyCounts, PopKind, Popout, Sender,
    count_text,
};
use super::*;
use crate::common::{Log, SystemEffect};
use holm_tools::messengers::{self, clean_lines, match_app, match_front};

pub(crate) const ACCESS_PAGE: &str = "ms-settings:privacy-notifications";
const LINUX_TEXTS: usize = 60;
const READ_MARKS: usize = 256;

#[derive(Debug, Clone)]
pub(crate) struct Unread {
    pub id: u32,
    pub app_id: String,
    pub lines: Vec<String>,
    pub title: String,
    pub text: Option<String>,
    pub ticks: i64,
    pub site: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub(crate) struct Badge {
    pub app_id: String,
    pub last: u32,
    pub seen: u32,
    pub extra: u32,
    pub at: Option<Wall>,
}

#[derive(Debug, Default)]
pub(crate) struct Per {
    pub texts: Vec<Unread>,
    pub badge: Option<Badge>,
    pub last_text: Option<Mono>,
    pub newest: Option<Wall>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum H3 {
    #[default]
    Unknown,
    Failed,
    Loaded(Option<bool>),
}

#[derive(Debug, Clone)]
pub(crate) enum Try {
    Open(String),
    Activate(String),
}

#[derive(Debug, Default)]
pub(crate) struct Msgs {
    pub per: Map<MessengerKey, Per>,
    /// Last badge of every app, also ignored ones: app id → (number, at).
    pub kept: Map<String, (Option<u32>, Option<Wall>)>,
    pub seen: BTreeSet<(u32, String, i64, Vec<String>)>,
    pub seen_ids: BTreeSet<(String, u32)>,
    pub watch_since: i64,
    pub reading: Option<OpId>,
    pub read_again: bool,
    pub reread_on_success: bool,
    pub read_refused: bool,
    pub front: Option<(String, bool)>,
    pub text_access: Option<TextAccess>,
    pub notify_access: Option<bool>,
    pub ask_op: Option<(OpId, bool)>,
    pub start_ask: bool,
    pub holm3: H3,
    pub sync_all: bool,
    pub waiting_click: bool,
    pub logo_wait: Option<(OpId, Popout)>,
    pub open_tries: Map<OpId, (MessengerKey, Vec<Try>)>,
    /// `Some(installing)` while an update is offered.
    pub update: Option<bool>,
    pub armed: BTreeSet<MessengerKey>,
}

enum Cand {
    Msg(Popout),
    Other(Popout, String),
}

fn message_pop(key: MessengerKey, title: String, text: Option<String>) -> Popout {
    Popout {
        kind: PopKind::Message,
        logo: Some(Logo::Mark(key)),
        icon: None,
        sender: Some(Sender {
            app: Some(key),
            title: title.clone(),
        }),
        title,
        text,
        value: None,
        ms: 5_000,
    }
}

fn unread_line(n: u32) -> String {
    if n == 1 {
        "1 unread message".into()
    } else {
        format!("{n} unread messages")
    }
}

fn badge_key(app_id: &str) -> Option<MessengerKey> {
    match_app(app_id, "", &[], false).map(|m| m.key)
}

impl Per {
    fn by_badge(&self) -> u32 {
        self.badge
            .as_ref()
            .map_or(0, |b| b.last.saturating_sub(b.seen) + b.extra)
    }
    pub(crate) fn unread(&self) -> u32 {
        (self.texts.len() as u32).max(self.by_badge())
    }
    fn newest_text(&self) -> Option<&Unread> {
        self.texts.iter().max_by_key(|t| t.ticks)
    }
}

impl State {
    fn muted(&self, k: MessengerKey) -> bool {
        self.s.muted.contains(&k)
    }

    fn clear_key(&mut self, c: &mut C, k: MessengerKey) {
        self.m.per.remove(&k);
        if self.m.armed.remove(&k) {
            c.disarm(TimerKey::BadgeWait(k));
        }
    }

    pub(crate) fn messages_settings(
        &mut self,
        c: &mut C,
        old: &Settings,
        origin: Origin,
        first: bool,
    ) {
        let s = self.s.clone();
        if !s.messages {
            for k in MessengerKey::ALL {
                self.clear_key(c, k);
            }
        }
        let added: Vec<_> = s
            .muted
            .iter()
            .filter(|k| !old.muted.contains(k))
            .copied()
            .collect();
        let removed: Vec<_> = old
            .muted
            .iter()
            .filter(|k| !s.muted.contains(k))
            .copied()
            .collect();
        for k in &added {
            self.clear_key(c, *k);
        }
        let toggled = old.messages != s.messages;
        if !first && (toggled || !added.is_empty() || !removed.is_empty()) {
            self.reread(c);
        }
        let apply: Vec<_> = if s.messages && toggled {
            MessengerKey::ALL.to_vec()
        } else {
            removed
        };
        for k in apply {
            self.apply_key(c, k);
        }
        if first {
            self.m.start_ask = s.messages || s.all_notifications;
            self.try_start_ask(c);
            return;
        }
        let turned_on =
            (s.messages && !old.messages) || (s.all_notifications && !old.all_notifications);
        if origin == Origin::User && turned_on {
            self.ask(c, true);
        }
        if s.all_notifications && !old.all_notifications {
            match origin {
                Origin::Synced => self.m.sync_all = true,
                Origin::User => self.end_wait(c),
            }
        }
        if !s.all_notifications && old.all_notifications {
            self.end_wait(c);
        }
    }

    /// N3 *Reading anew*.
    fn reread(&mut self, c: &mut C) {
        self.m.seen.clear();
        self.m.seen_ids.clear();
        self.m.watch_since = ticks(c.now.wall);
        if self.wanted.contains(&Topic::Notifications) {
            self.refresh(c);
        }
    }

    fn end_wait(&mut self, c: &mut C) {
        self.m.sync_all = false;
        if self.m.waiting_click {
            self.m.waiting_click = false;
            c.emit(Effect::SaveAnswer(true));
            c.emit(Effect::NeedsClick(false));
        }
    }

    /// ACC-025: a read refused while *All notifications* came on by sync.
    fn wait_click(&mut self, c: &mut C) {
        if self.m.sync_all && !self.m.waiting_click {
            self.m.waiting_click = true;
            c.emit(Effect::SaveAnswer(false));
            c.emit(Effect::NeedsClick(true));
        }
    }

    pub(crate) fn holm3(&mut self, c: &mut C, answer: Option<Option<bool>>) {
        self.m.holm3 = match answer {
            Some(a) => H3::Loaded(a),
            None => H3::Failed,
        };
        if answer == Some(Some(false)) && self.s.all_notifications {
            self.m.waiting_click = true;
            c.emit(Effect::NeedsClick(true));
        }
        self.try_start_ask(c);
    }

    fn try_start_ask(&mut self, c: &mut C) {
        if !self.m.start_ask || self.m.holm3 == H3::Unknown {
            return;
        }
        self.m.start_ask = false;
        let only_all = self.s.all_notifications && !self.s.messages;
        if only_all && (self.m.waiting_click || self.m.holm3 == H3::Failed) {
            return;
        }
        if self.s.messages || self.s.all_notifications {
            self.ask(c, false);
        }
    }

    fn ask(&mut self, c: &mut C, user: bool) {
        let op = c.next_op();
        self.m.ask_op = Some((op, user));
        c.emit(Effect::AskNotificationAccess(op));
    }

    pub(crate) fn access_answer(&mut self, c: &mut C, op: OpId, granted: bool) {
        let Some((o, user)) = self.m.ask_op else {
            return;
        };
        if o != op {
            return;
        }
        self.m.ask_op = None;
        if granted {
            self.refresh(c);
        } else if user {
            let op = c.next_op();
            c.emit(Effect::Open(op, ACCESS_PAGE.into()));
        }
    }

    /// `RefreshNotifications`, Windows only, one in flight.
    pub(crate) fn refresh(&mut self, c: &mut C) {
        if self.linux || !self.wanted.contains(&Topic::Notifications) {
            return;
        }
        if self.m.reading.is_some() {
            self.m.read_again = true;
            return;
        }
        let op = c.next_op();
        self.m.reading = Some(op);
        c.emit(Effect::RefreshNotifications(op));
    }

    pub(crate) fn notch_opened(&mut self, c: &mut C) {
        if self.s.messages {
            self.refresh(c);
        }
    }

    fn drop_texts(&mut self) {
        for p in self.m.per.values_mut() {
            p.texts.clear();
        }
    }

    pub(crate) fn read_answer(
        &mut self,
        c: &mut C,
        op: OpId,
        r: Result<Vec<SystemToast>, ReadError>,
    ) {
        if self.m.reading != Some(op) {
            return;
        }
        self.m.reading = None;
        match r {
            Ok(mut list) => {
                self.m.read_refused = false;
                if self.m.reread_on_success {
                    self.m.reread_on_success = false;
                    self.m.seen.clear();
                    self.m.seen_ids.clear();
                    self.m.watch_since = ticks(c.now.wall);
                }
                self.end_wait(c);
                list.sort_by_key(|t| t.ticks);
                let mut last = None;
                for t in list {
                    let sig = (t.id, t.app_id.clone(), t.ticks, t.lines.clone());
                    if !self.m.seen.insert(sig) {
                        continue;
                    }
                    let replaced = !self.m.seen_ids.insert((t.app_id.clone(), t.id));
                    let old = t.ticks < self.m.watch_since;
                    if let Some(p) = self.toast(c, t, old, replaced) {
                        last = Some(p);
                    }
                }
                if let Some(p) = last {
                    self.send(c, p);
                }
            }
            Err(ReadError::AccessRefused | ReadError::NoListener) => {
                self.drop_texts();
                self.m.read_refused = true;
                self.m.reread_on_success = true;
                self.wait_click(c);
            }
            Err(ReadError::Failed) => {}
        }
        if std::mem::take(&mut self.m.read_again) {
            self.refresh(c);
        }
    }

    pub(crate) fn linux_toast(&mut self, c: &mut C, t: SystemToast) {
        let replaced = t.id != 0;
        if let Some(p) = self.toast(c, t, false, replaced) {
            self.send(c, p);
        }
    }

    pub(crate) fn notify_access(&mut self, _c: &mut C, ok: bool) {
        // Linux: texts already received stay, nothing was withdrawn.
        self.m.notify_access = Some(ok);
    }

    pub(crate) fn text_access(&mut self, c: &mut C, a: TextAccess) {
        self.m.text_access = Some(a);
        if a == TextAccess::NoAccess {
            self.drop_texts();
            self.m.reread_on_success = true;
            self.wait_click(c);
        }
    }

    /// N3 steps 1 and 3 to 6 for one toast.
    fn toast(&mut self, c: &mut C, t: SystemToast, old: bool, replaced: bool) -> Option<Cand> {
        let s = &self.s;
        if !s.messages && !s.all_notifications {
            return None;
        }
        let raw: Vec<String> = if self.linux {
            t.lines.iter().map(|l| messengers::plain(l)).collect()
        } else {
            t.lines.clone()
        };
        let lines = clean_lines(&raw);
        let m = match_app(&t.app_id, &t.app_name, &lines, self.linux);
        let shown = m.as_ref().map_or(&lines, |m| &m.lines);
        let (title, text) = match shown.first() {
            Some(f) => (f.clone(), shown.get(1).cloned()),
            None => (t.app_name.clone(), None),
        };
        let Some(m) = m else {
            return self.other_app(&t, shown, title, old, replaced);
        };
        let key = m.key;
        if !s.messages || self.muted(key) {
            return None;
        }
        if s.read_marks
            .iter()
            .any(|r| r.id == t.id && r.app == key && r.utc_ticks == t.ticks)
        {
            return None;
        }
        if self.in_front(key) {
            if !self.linux {
                self.add_marks(
                    c,
                    vec![ReadMark {
                        id: t.id,
                        app: key,
                        utc_ticks: t.ticks,
                    }],
                );
            }
            return None;
        }
        let u = Unread {
            id: t.id,
            app_id: t.app_id.clone(),
            lines: lines.clone(),
            title: title.clone(),
            text: text.clone(),
            ticks: t.ticks,
            site: m.site,
        };
        let linux = self.linux;
        let per = self.m.per.entry(key).or_default();
        let same = per.texts.iter().position(|x| {
            if linux {
                x.app_id == u.app_id && ((u.id != 0 && x.id == u.id) || x.lines == u.lines)
            } else {
                x.id == u.id
            }
        });
        match same {
            Some(i) => per.texts[i] = u,
            None => per.texts.push(u),
        }
        per.last_text = Some(c.now.mono);
        per.newest = Some(c.now.wall);
        if self.m.armed.remove(&key) {
            c.disarm(TimerKey::BadgeWait(key));
        }
        if linux {
            self.cap_linux_texts();
        }
        (!old).then(|| Cand::Msg(message_pop(key, title, text)))
    }

    fn cap_linux_texts(&mut self) {
        loop {
            let n: usize = self.m.per.values().map(|p| p.texts.len()).sum();
            if n <= LINUX_TEXTS {
                return;
            }
            let oldest = self
                .m
                .per
                .iter()
                .flat_map(|(k, p)| {
                    p.texts
                        .iter()
                        .enumerate()
                        .map(move |(i, t)| (t.ticks, *k, i))
                })
                .min();
            if let Some((_, k, i)) = oldest {
                self.m.per.get_mut(&k).map(|p| p.texts.remove(i));
            }
        }
    }

    fn other_app(
        &self,
        t: &SystemToast,
        shown: &[String],
        title: String,
        old: bool,
        replaced: bool,
    ) -> Option<Cand> {
        let s = &self.s;
        if !s.all_notifications || old || replaced {
            return None;
        }
        if messengers::is_teams(&t.app_id, &t.app_name) && !s.teams_popups {
            return None;
        }
        let who = if t.app_id.is_empty() {
            &t.app_name
        } else {
            &t.app_id
        };
        if who.to_lowercase().contains("spotify") && !s.spotify_popups {
            return None;
        }
        let rest = shown
            .iter()
            .skip(1)
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let text = if rest.chars().count() > 200 {
            format!("{}…", rest.chars().take(200).collect::<String>())
        } else {
            rest
        };
        let p = Popout {
            kind: PopKind::OtherApp,
            logo: None,
            icon: None,
            sender: Some(Sender {
                app: None,
                title: title.clone(),
            }),
            title,
            text: (!text.is_empty()).then_some(text),
            value: None,
            ms: 5_000,
        };
        Some(Cand::Other(p, t.app_id.clone()))
    }

    fn send(&mut self, c: &mut C, cand: Cand) {
        match cand {
            Cand::Msg(p) => c.emit(Effect::Popout(p)),
            Cand::Other(p, app_id) => {
                if let Some((op, _)) = self.m.logo_wait.take() {
                    c.cancel(op);
                }
                let op = c.next_op();
                c.emit(Effect::AppLogo(op, app_id));
                self.m.logo_wait = Some((op, p));
            }
        }
    }

    pub(crate) fn logo(&mut self, c: &mut C, op: OpId, pic: Option<Vec<u8>>) {
        if self.m.logo_wait.as_ref().is_some_and(|(o, _)| *o == op)
            && let Some((_, mut p)) = self.m.logo_wait.take()
        {
            p.logo = Some(pic.map_or(Logo::ChatSign, Logo::Picture));
            c.emit(Effect::Popout(p));
        }
    }

    fn add_marks(&mut self, c: &mut C, marks: Vec<ReadMark>) {
        let rm = &mut self.s.read_marks;
        rm.extend(marks);
        rm.sort_by_key(|r| r.utc_ticks);
        let cut = rm.len().saturating_sub(READ_MARKS);
        rm.drain(..cut);
        c.emit(Effect::SaveReadMarks(rm.clone()));
    }

    /// N6.
    pub(crate) fn mark_read(&mut self, c: &mut C, k: MessengerKey) {
        if self.m.armed.remove(&k) {
            c.disarm(TimerKey::BadgeWait(k));
        }
        let Some(p) = self.m.per.get_mut(&k) else {
            return;
        };
        let removed = std::mem::take(&mut p.texts);
        if let Some(b) = p.badge.as_mut() {
            b.seen = b.last;
            b.extra = 0;
        }
        if !self.linux && !removed.is_empty() {
            let marks = removed
                .iter()
                .map(|t| ReadMark {
                    id: t.id,
                    app: k,
                    utc_ticks: t.ticks,
                })
                .collect();
            self.add_marks(c, marks);
        }
    }

    fn in_front(&self, k: MessengerKey) -> bool {
        matches!(&self.m.front, Some((p, true)) if match_front(p) == Some(k))
    }

    pub(crate) fn front(&mut self, c: &mut C, program: String, on: bool) {
        self.m.front = Some((program, on));
        for k in MessengerKey::ALL {
            if self.in_front(k) && self.m.per.get(&k).is_some_and(|p| p.unread() > 0) {
                self.mark_read(c, k);
            }
        }
    }

    pub(crate) fn badge_counts(&mut self, c: &mut C, ok: bool) {
        if !ok {
            self.m.kept.clear();
            for k in MessengerKey::ALL {
                if let Some(p) = self.m.per.get_mut(&k) {
                    p.badge = None;
                }
                if self.m.armed.remove(&k) {
                    c.disarm(TimerKey::BadgeWait(k));
                }
            }
        }
    }

    pub(crate) fn badges(&mut self, c: &mut C, set: Vec<(String, Option<u32>, Wall)>) {
        self.m.kept = set
            .into_iter()
            .map(|(a, n, at)| (a, (n, Some(at))))
            .collect();
        for k in MessengerKey::ALL {
            self.apply_key(c, k);
        }
    }

    pub(crate) fn linux_badge(&mut self, c: &mut C, app: String, n: u32) {
        let key = badge_key(&app);
        self.m.kept.insert(app, (Some(n), None));
        if let Some(k) = key {
            self.apply_key(c, k);
        }
    }

    fn arm_wait(&mut self, c: &mut C, k: MessengerKey) {
        let recent = self
            .m
            .per
            .get(&k)
            .and_then(|p| p.last_text)
            .is_some_and(|t| c.now.mono.0 < t.0 + 3_000);
        if !recent && self.m.armed.insert(k) {
            c.arm(TimerKey::BadgeWait(k), after(c, 1_500));
        }
    }

    fn disarm_wait(&mut self, c: &mut C, k: MessengerKey) {
        if self.m.armed.remove(&k) {
            c.disarm(TimerKey::BadgeWait(k));
        }
    }

    /// N4: apply the kept badges of one messenger to its state.
    fn apply_key(&mut self, c: &mut C, k: MessengerKey) {
        if !self.s.messages || self.muted(k) {
            return;
        }
        let entry = self
            .m
            .kept
            .iter()
            .filter(|(a, _)| badge_key(a) == Some(k))
            .max_by_key(|(_, (_, at))| *at)
            .map(|(a, (n, at))| (a.clone(), *n, *at));
        let now = c.now.wall;
        let state = self.m.per.get(&k).and_then(|p| p.badge.clone());
        match (state, entry) {
            (None, None) | (None, Some((_, None, _))) | (Some(_), Some((_, None, _))) => {}
            (None, Some((app, Some(n), at))) => {
                let p = self.m.per.entry(k).or_default();
                p.badge = Some(Badge {
                    app_id: app,
                    last: n,
                    seen: 0,
                    extra: 0,
                    at,
                });
                if n == 0 {
                    self.mark_read(c, k);
                } else {
                    p.newest = Some(at.unwrap_or(now));
                }
            }
            (Some(b), e) => {
                let (app, n, at) = match e {
                    Some((a, Some(n), at)) => (a, n, at),
                    _ => (b.app_id.clone(), 0, None),
                };
                let p = self.m.per.entry(k).or_default();
                let nb = p.badge.as_mut().expect("state");
                nb.app_id = app;
                if n > b.last {
                    nb.last = n;
                    nb.at = at;
                    p.newest = Some(at.unwrap_or(now));
                    self.arm_wait(c, k);
                } else if n == b.last && n > 0 {
                    if at.is_some() && at > b.at {
                        nb.extra += 1;
                        nb.at = at;
                        p.newest = at;
                        self.arm_wait(c, k);
                    }
                } else if n > 0 {
                    nb.last = n;
                    nb.seen = b.seen.min(n);
                    nb.extra = 0;
                    nb.at = at;
                    self.disarm_wait(c, k);
                } else if b.last > 0 || b.extra > 0 || p.unread() > 0 {
                    self.mark_read(c, k);
                    if let Some(b) = self.m.per.get_mut(&k).and_then(|p| p.badge.as_mut()) {
                        b.last = 0;
                        b.seen = 0;
                    }
                }
            }
        }
        if self.in_front(k) && self.m.per.get(&k).is_some_and(|p| p.unread() > 0) {
            self.mark_read(c, k);
        }
    }

    pub(crate) fn badge_wait(&mut self, c: &mut C, k: MessengerKey) {
        self.m.armed.remove(&k);
        let n = self.m.per.get(&k).map_or(0, |p| p.by_badge());
        if n > 0 {
            c.emit(Effect::Popout(message_pop(
                k,
                k.name().into(),
                Some(unread_line(n)),
            )));
        }
    }

    /// N5 `OpenRow`.
    pub(crate) fn open_row(&mut self, c: &mut C, k: MessengerKey) {
        let p = self.m.per.get(&k);
        let newest = p.and_then(|p| p.newest_text()).cloned();
        let badge_app = p.and_then(|p| p.badge.as_ref()).map(|b| b.app_id.clone());
        self.mark_read(c, k);
        c.emit(Effect::CloseNotch);
        let mut tries = Vec::new();
        if let Some(site) = newest.as_ref().and_then(|t| t.site) {
            tries.push(Try::Open(format!("https://{site}")));
        }
        let app = newest
            .map(|t| t.app_id)
            .filter(|a| !a.is_empty())
            .or(badge_app);
        if let Some(a) = app.filter(|a| !a.is_empty()) {
            tries.push(Try::Activate(a));
        }
        if let Some(s) = k.scheme() {
            tries.push(Try::Open(s.into()));
        }
        self.next_try(c, k, tries);
    }

    fn next_try(&mut self, c: &mut C, k: MessengerKey, mut tries: Vec<Try>) {
        if tries.is_empty() {
            let mut p = Popout::peek(
                Some(('\u{E783}', super::Colour::Ink)),
                &format!("Can't open {}", k.name()),
                3_000,
            );
            p.kind = PopKind::ToolLine;
            c.emit(Effect::Popout(p));
            return;
        }
        let t = tries.remove(0);
        let op = c.next_op();
        c.emit(match t {
            Try::Open(x) => Effect::Open(op, x),
            Try::Activate(x) => Effect::Activate(op, x),
        });
        self.m.open_tries.insert(op, (k, tries));
    }

    pub(crate) fn open_failed(&mut self, c: &mut C, op: OpId) {
        match self.m.open_tries.remove(&op) {
            Some((k, rest)) => self.next_try(c, k, rest),
            None => c.system(SystemEffect::Log(Log::Diag {
                area: "notify",
                what: "open-failed",
                number: 0,
            })),
        }
    }

    fn by_newest(&self) -> Vec<MessengerKey> {
        let mut keys: Vec<_> = MessengerKey::ALL
            .into_iter()
            .filter(|k| self.m.per.get(k).is_some_and(|p| p.unread() > 0))
            .collect();
        keys.sort_by_key(|k| std::cmp::Reverse(self.m.per[k].newest));
        keys
    }

    pub(crate) fn counts(&self) -> NotifyCounts {
        let keys = self.by_newest();
        let sum: u32 = keys.iter().map(|k| self.m.per[k].unread()).sum();
        let up = self
            .m
            .update
            .map(|installing| CountLogo::Update { installing });
        let (total, mut logos) = if self.s.closed_notch_messages {
            (sum, keys.into_iter().map(CountLogo::App).collect())
        } else {
            (0, Vec::new())
        };
        let total = total + u32::from(up.is_some());
        match up {
            Some(u @ CountLogo::Update { installing: true }) => logos.insert(0, u),
            Some(u) => logos.push(u),
            None => {}
        }
        NotifyCounts {
            total: (total > 0).then(|| count_text(total)),
            logos,
        }
    }

    pub(crate) fn rows(&self) -> Vec<MessageRow> {
        self.by_newest()
            .into_iter()
            .map(|k| {
                let p = &self.m.per[&k];
                let (title, text) = match p.newest_text() {
                    Some(t) => (
                        if t.title.is_empty() {
                            k.name().to_string()
                        } else {
                            t.title.clone()
                        },
                        t.text.clone().unwrap_or_default(),
                    ),
                    None => (k.name().to_string(), unread_line(p.by_badge())),
                };
                MessageRow {
                    app: k,
                    title,
                    text,
                    count: count_text(p.unread()),
                    tooltip: format!("Open {}", k.name()),
                }
            })
            .collect()
    }

    pub(crate) fn unread_sources(&self) -> (u32, u32, Vec<Sender>) {
        let keys = self.by_newest();
        let sum = keys.iter().map(|k| self.m.per[k].unread()).sum();
        let senders = self
            .rows()
            .into_iter()
            .map(|r| Sender {
                app: Some(r.app),
                title: r.title,
            })
            .collect();
        (sum, keys.len() as u32, senders)
    }

    pub(crate) fn menu(&self) -> MessagesMenu {
        let hint = |text: &str, clickable| {
            Some(Hint {
                text: text.into(),
                clickable,
            })
        };
        let h = if !self.s.messages {
            None
        } else if let Some(ok) = self.m.notify_access {
            if ok {
                None
            } else {
                hint(
                    "Session D-Bus monitoring is unavailable – app badge counts only",
                    false,
                )
            }
        } else if self.m.text_access == Some(TextAccess::NoAccess) || self.m.read_refused {
            hint("Allow notification access…", true)
        } else if self.m.text_access == Some(TextAccess::Missing) {
            hint(
                "Windows doesn't share notification text here – app badge counts only",
                false,
            )
        } else {
            None
        };
        MessagesMenu {
            shown: self.s.messages,
            muted: self.s.muted.clone(),
            hint: h,
        }
    }
}

//! The Outbox (`chat.md` O2 to O8, *State table of an Outbox entry*, *Message (own)*). It keeps entries and their
//! states and says which may leave; the handler builds the note at the moment of sending.

use super::pace::{Class, Pace, Wait};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Message,
    GroupMessage,
    Edit,
    Reaction,
    GroupList,
    GroupLeft,
    OwnCopy,
}

impl Kind {
    /// The pace class; own copies take no recipient bucket (O7).
    pub fn class(self) -> Option<Class> {
        match self {
            Kind::Message => Some(Class::Msg),
            Kind::GroupMessage => Some(Class::Group),
            Kind::Edit | Kind::Reaction | Kind::GroupLeft => Some(Class::Small),
            Kind::GroupList => Some(Class::List),
            Kind::OwnCopy => None,
        }
    }

    fn automatic(self) -> bool {
        matches!(self, Kind::GroupList | Kind::GroupLeft | Kind::OwnCopy)
    }

    fn is_message(self) -> bool {
        matches!(self, Kind::Message | Kind::GroupMessage)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EState {
    Waiting,
    Posting,
    Retrying,
    Failed,
    Gone,
}

/// `to` of the own computers.
pub const OWN: &str = "";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub kind: Kind,
    pub to: String,
    pub chat: String,
    /// The message id, or the group id for a list or leaving.
    pub item: String,
    pub state: EState,
    pub tries: u8,
    /// O7: when an own copy was made; `None` before its message is taken.
    pub since: Option<i64>,
    /// Not before this time (`Later`, a retry time).
    pub not_before: i64,
    /// The post under way.
    pub op: Option<u64>,
    /// How many automatic retries ran (1 min, 5 min, 30 min, then 6 h).
    pub retries: u8,
    /// A member on an untrusted server, or an inbox name S2 refused.
    pub refused: bool,
}

/// How a post ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Posted,
    Later(i64),
    /// `PostFailed`, or the 30 s `Try` timer.
    Failed,
}

/// What an answer did, for the handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// The entry is gone: delivered.
    Delivered(Entry),
    /// A message that failed, for "Not sent · Click to try again".
    MessageFailed(Entry),
    /// An edit or reaction failed twice.
    GaveUp(Entry),
    Again(Entry),
    Nothing,
}

pub const TRY: i64 = 30;
const RETRY: [i64; 4] = [60, 300, 1800, 21_600];
const OWN_COPY_DAYS: i64 = super::WEEK;

#[derive(Debug, Default)]
pub struct Outbox {
    pub entries: Vec<Entry>,
    next: u64,
    pub cut_off: bool,
    pub off: bool,
}

impl Outbox {
    pub fn add(&mut self, kind: Kind, to: &str, chat: &str, item: &str, now: i64) -> u64 {
        // A newer edit, reaction or group list replaces an older one of the same kind and recipient for the same
        // message or group; one that is posting stays and the newer waits behind it.
        if matches!(kind, Kind::Edit | Kind::Reaction | Kind::GroupList) {
            self.entries.retain(|e| {
                !(e.kind == kind
                    && e.to == to
                    && e.item == item
                    && e.state != EState::Posting
                    && e.state != EState::Gone)
            });
        }
        self.next += 1;
        self.entries.push(Entry {
            id: self.next,
            kind,
            to: to.to_owned(),
            chat: chat.to_owned(),
            item: item.to_owned(),
            state: EState::Waiting,
            tries: 0,
            since: None,
            not_before: now,
            op: None,
            retries: 0,
            refused: false,
        });
        self.next
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// O3: the entries that may leave now, in order, and the earliest time another may (for `Pace`). `message_taken`
    /// tells whether the message of an own copy is `Sent` or `Partly` (O7); `first_list_pending(member, group)` whether
    /// the first list of that group still waits for that member (O8).
    pub fn due(
        &self,
        pace: &mut Pace,
        now: i64,
        message_taken: &dyn Fn(&str) -> bool,
        first_list_pending: &dyn Fn(&str, &str) -> bool,
    ) -> (Vec<u64>, Option<i64>) {
        let mut out = Vec::new();
        let mut next: Option<i64> = None;
        let mut soon = |t: i64| next = Some(next.map_or(t, |n: i64| n.min(t)));
        if self.off || self.cut_off {
            return (out, None);
        }
        // For one receiver only one post runs at a time.
        let mut busy: BTreeSet<&str> = self
            .entries
            .iter()
            .filter(|e| e.state == EState::Posting && e.to != OWN)
            .map(|e| e.to.as_str())
            .collect();
        // Entries of one receiver and class leave in the order they were made.
        let mut blocked: BTreeSet<(&str, Option<Class>)> = BTreeSet::new();
        for e in &self.entries {
            if e.state != EState::Waiting {
                if e.state == EState::Posting {
                    blocked.insert((e.to.as_str(), e.kind.class()));
                }
                continue;
            }
            let lane = (e.to.as_str(), e.kind.class());
            if blocked.contains(&lane) || busy.contains(e.to.as_str()) {
                blocked.insert(lane);
                continue;
            }
            if e.not_before > now {
                soon(e.not_before);
                blocked.insert(lane);
                continue;
            }
            if e.kind == Kind::OwnCopy && !message_taken(&e.item) {
                continue;
            }
            if e.kind == Kind::GroupMessage && first_list_pending(&e.to, &e.chat) {
                blocked.insert(lane);
                continue;
            }
            // An edit or reaction for a message that still waits for this receiver waits behind it.
            if matches!(e.kind, Kind::Edit | Kind::Reaction)
                && self.entries.iter().any(|m| {
                    m.kind.is_message()
                        && m.to == e.to
                        && m.item == e.item
                        && matches!(m.state, EState::Waiting | EState::Posting)
                })
            {
                continue;
            }
            if let Some(class) = e.kind.class() {
                match pace.check(&e.to, class, now) {
                    Ok(()) => {}
                    Err(Wait::Token(t)) => {
                        soon(t);
                        blocked.insert(lane);
                        continue;
                    }
                    Err(Wait::Cap) => {
                        blocked.insert(lane);
                        continue;
                    }
                }
            }
            out.push(e.id);
            if e.to != OWN {
                busy.insert(e.to.as_str());
            }
            blocked.insert(lane);
        }
        (out, next)
    }

    /// The turn comes and the post starts (O2): `Posting`, a token taken.
    pub fn start(&mut self, id: u64, op: u64, pace: &mut Pace, now: i64) {
        if let Some(e) = self.get_mut(id) {
            e.state = EState::Posting;
            e.op = Some(op);
            e.tries = e.tries.saturating_add(1);
            if let (Some(c), false) = (e.kind.class(), e.to == OWN) {
                pace.posted(&e.to, c, now);
            }
        }
    }

    /// O2: the server check refused the receiver: messages, edits and reactions `Failed`, others `Retrying`.
    pub fn refuse(&mut self, id: u64, now: i64) {
        if let Some(e) = self.get_mut(id) {
            e.refused = true;
            if e.kind.automatic() {
                retrying(e, now);
            } else {
                e.state = EState::Failed;
            }
        }
    }

    /// An answer to post `op`, or its `Try` timer (as `Answer::Failed`).
    pub fn answer(&mut self, op: u64, answer: Answer, pace: &mut Pace, now: i64) -> Done {
        let cut_off = self.cut_off;
        let Some(e) = self.entries.iter_mut().find(|e| e.op == Some(op)) else {
            return Done::Nothing;
        };
        match e.state {
            EState::Posting => {}
            // A `Posted` after the 30 s timer for the last post of a message still `Failed`: `Sent`.
            EState::Failed if answer == Answer::Posted && e.kind.is_message() => {
                e.state = EState::Gone;
                e.op = None;
                return Done::Delivered(e.clone());
            }
            _ => return Done::Nothing,
        }
        if cut_off {
            // *Cut off*: a message is `Failed` whatever the answer; other kinds wait again, tries unchanged.
            if e.kind.is_message() {
                e.state = EState::Failed;
                return Done::MessageFailed(e.clone());
            }
            e.state = EState::Waiting;
            e.tries = e.tries.saturating_sub(1);
            return Done::Again(e.clone());
        }
        match answer {
            Answer::Posted => {
                e.state = EState::Gone;
                if e.kind != Kind::OwnCopy {
                    e.op = None;
                }
                Done::Delivered(e.clone())
            }
            Answer::Later(at) => {
                e.state = EState::Waiting;
                e.not_before = at;
                e.tries = e.tries.saturating_sub(1);
                e.op = None;
                if let (Some(c), false) = (e.kind.class(), e.to == OWN) {
                    pace.give_back(&e.to, c, now);
                }
                Done::Again(e.clone())
            }
            Answer::Failed => {
                if e.kind.is_message() {
                    e.state = EState::Failed;
                    Done::MessageFailed(e.clone())
                } else if matches!(e.kind, Kind::Edit | Kind::Reaction) {
                    if e.tries < 2 {
                        e.state = EState::Waiting;
                        e.not_before = now;
                        Done::Again(e.clone())
                    } else {
                        e.state = EState::Failed;
                        Done::GaveUp(e.clone())
                    }
                } else {
                    retrying(e, now);
                    Done::Again(e.clone())
                }
            }
        }
    }

    /// Timers and facts that move `Retrying` entries: the retry time, `FriendHeard(to)`, the relay back.
    pub fn wake(&mut self, now: i64, to: Option<&str>) {
        for e in &mut self.entries {
            if e.state == EState::Retrying && (e.not_before <= now || to.is_none_or(|t| t == e.to))
            {
                e.state = EState::Waiting;
                e.not_before = now;
            }
        }
    }

    /// Click *try again* (O5) on every `Failed` entry of message `item` (its edit and reaction included).
    pub fn retry(&mut self, item: &str, now: i64) -> usize {
        let mut n = 0;
        for e in &mut self.entries {
            if e.item == item && matches!(e.state, EState::Failed | EState::Retrying) {
                e.state = EState::Waiting;
                e.tries = 0;
                e.not_before = now;
                e.refused = false;
                n += 1;
            }
        }
        n
    }

    /// *Cancel sending* (messages only): the waiting entries of message `item` become `Failed`.
    pub fn cancel(&mut self, item: &str) -> usize {
        let mut n = 0;
        for e in &mut self.entries {
            if e.item == item && e.kind.is_message() && e.state == EState::Waiting {
                e.state = EState::Failed;
                n += 1;
            }
        }
        n
    }

    /// Not needed any more (conversation or message gone, friend removed, member left): `Gone`.
    pub fn forget(&mut self, pred: impl Fn(&Entry) -> bool) -> Vec<Entry> {
        let mut out = Vec::new();
        for e in &mut self.entries {
            if e.state != EState::Gone && pred(e) {
                e.state = EState::Gone;
                out.push(e.clone());
            }
        }
        out
    }

    /// O7: own copies 7 days after `since` are gone; none before their message is taken.
    pub fn expire(&mut self, now: i64) {
        for e in &mut self.entries {
            if e.kind == Kind::OwnCopy
                && matches!(e.state, EState::Waiting | EState::Retrying)
                && e.since.is_some_and(|s| now - s > OWN_COPY_DAYS)
            {
                e.state = EState::Gone;
            }
        }
    }

    /// The own copy's age starts when a server first takes its message (O7).
    pub fn taken(&mut self, item: &str, now: i64) {
        for e in &mut self.entries {
            if e.kind == Kind::OwnCopy && e.item == item && e.since.is_none() {
                e.since = Some(now);
            }
        }
    }

    /// Drops what is `Gone`.
    pub fn sweep(&mut self) {
        self.entries.retain(|e| e.state != EState::Gone);
    }

    /// `Ending` and the restart rule: `Posting` messages `Failed`, others `Waiting`; `Retrying` `Waiting`.
    pub fn restart(&mut self, now: i64) {
        for e in &mut self.entries {
            match e.state {
                EState::Posting if e.kind.is_message() => e.state = EState::Failed,
                EState::Posting | EState::Retrying => {
                    e.state = EState::Waiting;
                    e.not_before = now;
                }
                _ => {}
            }
            e.op = None;
            e.tries = 0;
        }
    }
}

fn retrying(e: &mut Entry, now: i64) {
    e.state = EState::Retrying;
    e.not_before = now + RETRY[usize::from(e.retries).min(RETRY.len() - 1)];
    e.retries = e.retries.saturating_add(1);
    e.op = None;
}

/// The one state of an own message (*Message (own)*, *Group message*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Held,
    Posting,
    Sent,
    Partly,
    Failed,
    Blocked,
}

/// The group rule: the first line that applies wins. `taken`: at least one server took it. A member on an
/// untrusted server counts as failed, so a group message is never `Blocked`.
pub fn group_state(items: &[EState], taken: bool) -> Own {
    if items.contains(&EState::Waiting) {
        Own::Held
    } else if items.contains(&EState::Posting) {
        Own::Posting
    } else if items
        .iter()
        .any(|s| matches!(s, EState::Failed | EState::Retrying))
    {
        if taken { Own::Partly } else { Own::Failed }
    } else if taken {
        Own::Sent
    } else {
        Own::Failed
    }
}

/// What the file holds for an own message (CHT-041): `Failed` while any item is held or posting, else `Sent` if
/// a server took it.
pub fn file_state(own: Own) -> holm_data::chats::State {
    use holm_data::chats::State;
    match own {
        Own::Sent | Own::Partly => State::Sent,
        _ => State::Failed,
    }
}

/// The message id (O1 step 5, G1): 32 lower-case hex digits from 16 random bytes.
pub fn new_id(bytes: [u8; 16]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

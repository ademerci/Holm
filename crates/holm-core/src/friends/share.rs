//! `friends.md` part 2: profile F1 to F3 (with F5/F6 in `holm-social`), "added you" sending R9, the device id V1,
//! the account merge V6 and presence asking O2, O5 to O7.

use super::route;
use super::*;
use holm_social::friends::{Doing, activity, clean_profile, profile_hash};
use holm_wire::note::{Activity, Profile};

/// F2: bytes of a profile picture that go into a note.
pub const PICTURE_MAX: usize = 1500;
/// O2: the first friends asked on `ShareViewOpened`.
const FIRST: usize = 8;
/// O5 (*proposal*): `ping` notes per 30 s when a round is spread.
const PER_ROUND: usize = 10;
/// O2 (*proposal*): `OwedAsk`.
const OWED_ASK: i64 = 360;

/// `Owed` items of this area's kinds (P3, B1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owe {
    Profile,
    /// R9: "added you" with the own long code.
    InboxMove,
}

/// F2: the answer of the picture job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shrunk {
    /// Encoded bytes (at most 1500) and the decoded pixels' handle for the view.
    Fits {
        bytes: Vec<u8>,
        pixels: u64,
    },
    /// Nothing fits: the 32 × 32 JPEG of quality 40 is kept, friends won't see it.
    NoFit {
        bytes: Vec<u8>,
        pixels: u64,
    },
    TooLarge {
        size: u64,
    },
    Unreadable,
}

/// `ProfileApplied`'s picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureChoice {
    Use(u32),
    Remove,
}

/// O7: one row of *Active now*.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveRow {
    pub key: String,
    pub name: String,
    pub online: bool,
    /// `None` for an unknown `Y` of a newer Holm: shown as just online.
    pub activity: Option<Activity>,
}

/// F3, O2: the own profile and what is owed and asked.
#[derive(Debug, Default)]
pub(super) struct Share {
    /// F2: the candidate picture (number, bytes) until the Holm window closes.
    candidate: Option<(u32, Vec<u8>)>,
    numbers: u32,
    picking: Option<OpId>,
    /// Owed items on their way (key, kind).
    sending: BTreeSet<(String, Owe)>,
    /// O2: asks held back by the once-a-minute rule, with the time they may go.
    held: BTreeMap<String, i64>,
    /// O2: friends for whom chat waits: first `waiting: true` of this run and the next ask.
    waits: BTreeMap<String, (i64, i64)>,
    /// O5: friends still to ask in this round.
    round: VecDeque<String>,
    /// O7: *Active now* is open.
    active: bool,
    /// V3: the last `device` with `H` = true sent on `ShareViewOpened`.
    hello_at: Option<i64>,
    pub(super) doing: Doing,
    share_on: bool,
    /// O6: `Z` stays while kind and title stay the same.
    started: Option<(String, String, i64)>,
    /// Friends' activities (O7), cleared when they go offline.
    pub(super) theirs: HashMap<String, Activity>,
}

/// O2: the next ask for a friend for whom chat waits: every 15 min for 2 hours from `first`, then every hour.
fn next_wait(first: i64, now: i64) -> i64 {
    let d = now - first;
    if d < 7200 {
        first + (d / 900 + 1) * 900
    } else {
        first + 7200 + ((d - 7200) / 3600 + 1) * 3600
    }
}

impl State {
    /// `None`: handled here; else the event goes on to the codes part.
    pub(super) fn share_event(&mut self, c: &mut C, e: Event) -> Option<Event> {
        match e {
            Event::PictureShrunk { op, result } => self.shrunk(c, op, result),
            Event::HubClosed => {
                self.share.candidate = None;
                self.cards.candidate = None;
                self.cards.picture_text = None;
            }
            Event::ShareViewOpened => {
                let first: Vec<String> = self.keys().into_iter().take(FIRST).collect();
                for k in first {
                    self.ping(c, &k, false);
                }
                // V3: opening the share view sends `device` with `H` = true, at most once a minute.
                let now = secs(c);
                if self.loaded.is_some() && self.share.hello_at.is_none_or(|t| now - t >= 60) {
                    self.share.hello_at = Some(now);
                    self.hello(c);
                }
            }
            Event::DevicesWanted => {
                if self.loaded.is_some() {
                    self.hello(c);
                }
            }
            Event::RelayConnected => {
                let keys: Vec<String> = self.share.waits.keys().cloned().collect();
                for k in keys {
                    self.ping(c, &k, false);
                }
            }
            Event::WantsToKnow {
                key,
                waiting,
                after_run,
            } => {
                self.ping(c, &key, after_run);
                let now = secs(c);
                if waiting {
                    self.share
                        .waits
                        .entry(key)
                        .or_insert((now, next_wait(now, now)));
                } else {
                    self.share.waits.remove(&key);
                }
                self.arm_waits(c);
            }
            Event::AskFriend(key) => self.ping(c, &key, false),
            Event::TellWaiting(key) => {
                let now = secs(c);
                let u = self.b().unheard.iter().find(|u| u.key == key);
                if self.may_talk() && self.friend(&key).is_some() && route::waiting_may_go(u, now) {
                    let u = self.unheard_mut(&key);
                    u.waiting.retain(|t| now - *t < 86_400);
                    u.waiting.push(now);
                    u.waiting_unheard += 1;
                    self.save(c, None);
                    self.send(c, &key, Kind::Waiting, None, None, Post::Plain);
                }
            }
            Event::Doing(d) => self.share.doing = d,
            Event::ShareActivity(on) => self.share.share_on = on,
            Event::FriendsMerged(m) => self.merged(c, *m),
            other => return Some(other),
        }
        None
    }

    pub(super) fn share_intent(&mut self, c: &mut C, i: Intent) {
        match i {
            Intent::PickPicture(path) => {
                let op = c.next_op();
                self.share.picking = Some(op);
                c.emit(Effect::ShrinkPicture { op, path });
            }
            Intent::ApplyProfile {
                picture,
                name,
                status,
                colour,
            } => {
                let (name, status) = clean_profile(&name, &status);
                let cand = self.share.candidate.clone();
                let b = self.bm();
                b.own_name = name;
                b.own_status = Some(status).filter(|s| !s.is_empty());
                b.own_colour = colour;
                match picture {
                    Some(PictureChoice::Use(n)) => {
                        // An older or unknown number leaves the picture as it is.
                        if let Some((_, bytes)) = cand.filter(|(m, _)| *m == n) {
                            b.own_picture = Some(bytes);
                        }
                    }
                    Some(PictureChoice::Remove) => b.own_picture = None,
                    None => {}
                }
                self.save(c, None);
                self.profile_check(c, None);
            }
            Intent::ActiveNow(open) => {
                self.share.active = open;
                if open {
                    self.queue(c, self.keys());
                    c.arm(TimerKey::ActiveRound, Due::every(c.now.mono, 60_000, 1_000));
                    self.active_view(c);
                } else {
                    // Closing the page cancels all of it.
                    self.share.round.clear();
                    c.disarm(TimerKey::ActiveRound);
                    c.disarm(TimerKey::PingRound);
                }
            }
            _ => {}
        }
    }

    pub(super) fn share_timer(&mut self, c: &mut C, k: TimerKey) {
        let now = secs(c);
        match k {
            TimerKey::AskDue => {
                let due: Vec<String> = self
                    .share
                    .held
                    .iter()
                    .filter(|(_, t)| **t <= now)
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in due {
                    self.share.held.remove(&k);
                    self.ping(c, &k, false);
                }
                self.arm_held(c);
            }
            TimerKey::WaitAsk => {
                let due: Vec<String> = self
                    .share
                    .waits
                    .iter()
                    .filter(|(_, (_, t))| *t <= now)
                    .map(|(k, _)| k.clone())
                    .collect();
                for k in due {
                    if let Some(w) = self.share.waits.get_mut(&k) {
                        w.1 = next_wait(w.0, now);
                    }
                    self.ping(c, &k, false);
                }
                self.arm_waits(c);
            }
            TimerKey::OwedAsk => {
                let keys: BTreeSet<String> = self
                    .loaded
                    .iter()
                    .flat_map(|b| b.owed.iter().map(|(k, _)| k.clone()))
                    .collect();
                for k in &keys {
                    self.ping(c, k, false);
                }
                if keys.is_empty() {
                    c.disarm(TimerKey::OwedAsk);
                }
            }
            TimerKey::PingRound => self.round(c),
            // O7: offline friends are asked in turns, round after round, so all are asked.
            TimerKey::ActiveRound if self.share.active => {
                if self.share.round.is_empty() {
                    let off: Vec<String> = self
                        .keys()
                        .into_iter()
                        .filter(|k| !self.presence.online(k, now))
                        .collect();
                    self.queue(c, off);
                }
                self.active_view(c);
            }
            _ => {}
        }
    }

    fn may_talk(&self) -> bool {
        self.loaded.as_ref().is_some_and(|b| !b.beam_off) && self.identity() == IdState::Loaded
    }

    fn keys(&self) -> Vec<String> {
        self.loaded
            .iter()
            .flat_map(|b| b.friends.iter().map(|f| f.key.clone()))
            .collect()
    }

    /// O2: one `ping`, only with Beam on and the identity `Loaded`; held back by the once-a-minute rule.
    fn ping(&mut self, c: &mut C, key: &str, after_run: bool) {
        if !self.may_talk() || self.friend(key).is_none() {
            return;
        }
        let now = secs(c);
        if self.presence.may_ask(key, now, after_run) {
            self.share.held.remove(key);
            self.send(c, key, Kind::Ping, None, None, Post::Plain);
        } else {
            let at = self.presence.next_ask(key).unwrap_or(now + 60);
            self.share.held.insert(key.to_string(), at);
            self.arm_held(c);
        }
    }

    fn arm_held(&mut self, c: &mut C) {
        match self.share.held.values().min() {
            Some(t) => c.arm(TimerKey::AskDue, at_secs(c, *t)),
            None => c.disarm(TimerKey::AskDue),
        }
    }

    fn arm_waits(&mut self, c: &mut C) {
        match self.share.waits.values().map(|w| w.1).min() {
            Some(t) => c.arm(TimerKey::WaitAsk, at_secs(c, t)),
            None => c.disarm(TimerKey::WaitAsk),
        }
    }

    /// O5: more than 20 friends are asked 10 per 30 s; fewer at once.
    fn queue(&mut self, c: &mut C, keys: Vec<String>) {
        for k in keys {
            if !self.share.round.contains(&k) {
                self.share.round.push_back(k);
            }
        }
        self.round(c);
    }

    fn round(&mut self, c: &mut C) {
        let n = if self.share.round.len() > 20 {
            PER_ROUND
        } else {
            self.share.round.len()
        };
        let now = secs(c);
        for _ in 0..n {
            if let Some(k) = self.share.round.pop_front() {
                self.ping(c, &k, false);
            }
        }
        // O7: a friend online is asked again 90 s after their last sign of life.
        if self.share.active {
            let again: Vec<String> = self
                .keys()
                .into_iter()
                .filter(|k| self.presence.last(k, now).is_some_and(|t| now - t >= 90))
                .collect();
            for k in again {
                self.ping(c, &k, false);
            }
        }
        if !self.share.round.is_empty() || self.share.active {
            c.arm(
                TimerKey::PingRound,
                Due::mono(Mono(c.now.mono.0 + 30_000), 1_000),
            );
        } else {
            c.disarm(TimerKey::PingRound);
        }
    }

    pub(super) fn sharing(&self) -> bool {
        self.share.share_on
    }

    fn picture_text(&mut self, c: &mut C, t: String) {
        self.cards.picture_text = Some(t.clone());
        c.emit(Effect::PictureText(t));
    }

    fn active_view(&self, c: &mut C) {
        c.emit(Effect::ActiveView(self.active_rows(secs(c))));
    }

    pub(super) fn active_rows(&self, now: i64) -> Vec<ActiveRow> {
        let known = ["stream", "call", "game", "music", "timer"];
        self.loaded
            .iter()
            .flat_map(|b| b.friends.iter())
            .map(|f| ActiveRow {
                key: f.key.clone(),
                name: f.name.clone(),
                online: self.presence.online(&f.key, now),
                activity: self
                    .share
                    .theirs
                    .get(&f.key)
                    .filter(|a| known.contains(&a.kind.as_str()))
                    .cloned(),
            })
            .collect()
    }

    /// V1, V3: `device` with `H` = true to the own inbox.
    fn hello(&mut self, c: &mut C) {
        let own = self.b().own_key.clone();
        self.device_id(c);
        let post = c.next_op();
        self.posts.insert(post, Post::Plain);
        self.out(
            c,
            Effect::SendNote {
                post,
                to: own,
                kind: Kind::Device,
                request: None,
                accepted: None,
                card: None,
                proof: None,
                profile: None,
                activity: None,
                count: None,
                hello: true,
            },
        );
    }

    /// V1: `DeviceId` (32 lower-case hex from the call's seed) before the first note to an own computer.
    pub(super) fn device_id(&mut self, c: &mut C) {
        if self.loaded.as_ref().is_some_and(|b| b.device_id.is_none()) {
            let id: String = c.seed.0[16..].iter().map(|b| format!("{b:02x}")).collect();
            self.bm().device_id = Some(id);
            self.save(c, None);
        }
    }

    /// O6: `Y`, `V`, `W`, `Z` and `Q`, or all null with `ShareActivity` off.
    pub(super) fn shared(&mut self, c: &C) -> (Option<Activity>, Option<i32>) {
        if !self.share.share_on {
            return (None, None);
        }
        let now = secs(c);
        let a = activity(&self.share.doing, now).map(|(kind, title, detail)| {
            let start = match &self.share.started {
                Some((k, t, s)) if *k == kind && *t == title => *s,
                _ => now,
            };
            self.share.started = Some((kind.clone(), title.clone(), start));
            Activity {
                kind,
                title,
                detail,
                start,
            }
        });
        if a.is_none() {
            self.share.started = None;
        }
        (a, Some(self.share.doing.achievements))
    }

    pub(super) fn own_profile(&self) -> (Profile, String) {
        let b = self.b();
        let name = if b.own_name.is_empty() {
            clean_profile(&b.account_name, "").0
        } else {
            b.own_name.clone()
        };
        // F2: a picture that does not fit is not sent.
        let picture = b
            .own_picture
            .clone()
            .filter(|p| !p.is_empty() && p.len() <= PICTURE_MAX);
        let hash = profile_hash(
            &name,
            b.own_status.as_deref().unwrap_or(""),
            b.own_colour.as_deref().unwrap_or(""),
            picture.as_deref().unwrap_or(&[]),
        );
        let p = Profile {
            name: Some(name),
            status: b.own_status.clone(),
            colour: b.own_colour.clone(),
            picture,
        };
        (p, hash)
    }

    /// F3: a friend whose `ProfileSent` differs from the current hash is owed the profile (`None`: every friend).
    pub(super) fn profile_check(&mut self, c: &mut C, key: Option<&str>) {
        if self.loaded.is_none() || self.identity() != IdState::Loaded {
            return;
        }
        let (_, hash) = self.own_profile();
        let owed: Vec<String> = self
            .b()
            .friends
            .iter()
            .filter(|f| key.is_none_or(|k| k == f.key))
            .filter(|f| f.profile_sent.as_deref() != Some(hash.as_str()))
            .map(|f| f.key.clone())
            .collect();
        for k in owed {
            self.owe(c, &k, Owe::Profile);
        }
    }

    pub(super) fn owe(&mut self, c: &mut C, key: &str, what: Owe) {
        let b = self.bm();
        if !b.owed.iter().any(|(k, w)| k == key && *w == what) {
            b.owed.push((key.to_string(), what));
            self.save(c, None);
        }
        c.arm(
            TimerKey::OwedAsk,
            Due::every(c.now.mono, OWED_ASK as u64 * 1000, 5_000),
        );
        if self.presence.online(key, secs(c)) {
            self.flush(c, key);
        }
    }

    /// P3 (simplified): owed items go when the friend is heard; the note is made from the current profile.
    pub(super) fn flush(&mut self, c: &mut C, key: &str) {
        if !self.may_talk() {
            return;
        }
        let items: Vec<Owe> = self
            .b()
            .owed
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, w)| *w)
            .collect();
        // P3: both owed kinds are of the class `card`.
        let u = self.b().unheard.iter().find(|u| u.key == key);
        if !route::card_may_go(u, secs(c)) {
            return;
        }
        for w in items {
            if !self.share.sending.insert((key.to_string(), w)) {
                continue;
            }
            let post = c.next_op();
            match w {
                Owe::Profile => {
                    let (p, hash) = self.own_profile();
                    self.posts.insert(
                        post,
                        Post::Owed {
                            key: key.to_string(),
                            what: w,
                            hash: Some(hash),
                        },
                    );
                    self.out(
                        c,
                        Effect::SendNote {
                            post,
                            to: key.to_string(),
                            kind: Kind::Profile,
                            request: None,
                            accepted: None,
                            card: None,
                            proof: None,
                            profile: Some(Box::new(p)),
                            activity: None,
                            count: None,
                            hello: false,
                        },
                    );
                }
                Owe::InboxMove => {
                    self.posts.insert(
                        post,
                        Post::Owed {
                            key: key.to_string(),
                            what: w,
                            hash: None,
                        },
                    );
                    // R9: `added` with `C` = own long code; the relay area fills `C` (`relay.md` P1).
                    self.out(
                        c,
                        Effect::SendNote {
                            post,
                            to: key.to_string(),
                            kind: Kind::Added,
                            request: None,
                            accepted: None,
                            card: None,
                            proof: None,
                            profile: None,
                            activity: None,
                            count: None,
                            hello: false,
                        },
                    );
                }
            }
        }
    }

    /// F3: `ProfileSent` is set only on `Posted`; a failed item stays owed.
    pub(super) fn owed_answer(
        &mut self,
        c: &mut C,
        key: String,
        what: Owe,
        hash: Option<String>,
        ok: bool,
    ) {
        self.share.sending.remove(&(key.clone(), what));
        if !ok || self.loaded.is_none() {
            return;
        }
        let now = secs(c);
        self.unheard_mut(&key).card += 1;
        self.unheard_mut(&key).last_card = now;
        let b = self.bm();
        b.owed.retain(|(k, w)| !(*k == key && *w == what));
        if let (Some(h), Some(f)) = (hash, b.friends.iter_mut().find(|f| f.key == key)) {
            f.profile_sent = Some(h);
        }
        self.save(c, None);
    }

    /// B1: a removed friend's owed items of this area's kinds go.
    pub(super) fn forget_owed(&mut self, key: &str) {
        if let Some(b) = self.loaded.as_mut() {
            b.owed.retain(|(k, _)| k != key);
        }
        self.share.held.remove(key);
        self.share.waits.remove(key);
        self.share.round.retain(|k| k != key);
        self.share.theirs.remove(key);
    }

    fn shrunk(&mut self, c: &mut C, op: OpId, r: Shrunk) {
        if self.share.picking != Some(op) {
            return;
        }
        self.share.picking = None;
        let (bytes, pixels, fits) = match r {
            Shrunk::Fits { bytes, pixels } => (bytes, pixels, true),
            Shrunk::NoFit { bytes, pixels } => (bytes, pixels, false),
            Shrunk::TooLarge { size } => {
                let mb = size as f64 / 1_048_576.0;
                return self.picture_text(c, format!(
                    "The picture is too large ({mb:.1} MB). Choose one under 8 MB and 8192 pixels."
                ));
            }
            Shrunk::Unreadable => {
                return self
                    .picture_text(c, "Holm can't read this picture. Try a JPEG or PNG.".into());
            }
        };
        self.share.numbers += 1;
        let number = self.share.numbers;
        self.share.candidate = Some((number, bytes));
        self.cards.candidate = Some((number, pixels));
        self.cards.picture_text = None;
        c.emit(Effect::Candidate { number, pixels });
        if !fits {
            // *text wanted*
            self.picture_text(
                c,
                "This picture is too detailed to send; friends won't see it.".into(),
            );
        }
    }

    /// V6: the account area merged the friend lists.
    fn merged(&mut self, c: &mut C, m: Merged) {
        if self.loaded.is_none() {
            return;
        }
        if m.identity_taken {
            // Incoming requests are cleared, the replay ids kept, the last 7 days of the inbox fetched.
            for r in std::mem::take(&mut self.incoming.list) {
                c.emit(Effect::CardDone(r.id));
            }
            self.bm().incoming.clear();
            c.emit(Effect::FetchInbox { days: 7 });
            self.requests_changed(c);
        }
        for k in &m.removed {
            self.drop_friend(c, k);
            self.forget_owed(k);
            self.bm().friends.retain(|f| f.key != *k);
        }
        for f in m.added {
            // Only entries whose key and inbox pass `formats-identity.md`; no verified marks or blocks.
            let ok =
                holm_wire::KeyText::parse(&f.key).is_ok() && holm_wire::is_inbox_name(&f.inbox);
            if ok && self.friend(&f.key).is_none() && f.key != self.b().own_key {
                self.bm().friends.push(f);
            }
        }
        for k in &m.tell {
            if self.friend(k).is_some() {
                self.owe(c, k, Owe::InboxMove);
            }
        }
        self.save(c, None);
        self.profile_check(c, None);
        c.emit(Effect::FriendsChanged);
        c.emit(Effect::FriendsCount {
            n: self.b().friends.len(),
            quiet: true,
        });
    }
}

/// `Account::FriendsMerged` (`account-sync.md`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub identity_taken: bool,
    pub added: Vec<Friend>,
    pub removed: Vec<String>,
    pub updated: Vec<String>,
    pub tell: Vec<String>,
}

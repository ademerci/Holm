//! Shared folder `pacing` (`crates.md` M1): the receiving gate of `friends.md` G1 to G4 with table L2, and the
//! sending rows of table L3 with the reserve of P2. Times are whole seconds of the caller's clock.

use std::collections::{HashMap, VecDeque};

/// A token bucket of L2/L3: starts full, one token back per `spacing` whole seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    cap: u32,
    spacing: i64,
    tokens: u32,
    since: i64,
}

impl Bucket {
    pub fn new(cap: u32, spacing: i64, now: i64) -> Bucket {
        Bucket {
            cap,
            spacing,
            tokens: cap,
            since: now,
        }
    }

    fn refill(&mut self, now: i64) {
        if self.tokens >= self.cap {
            self.since = now;
            return;
        }
        let back = ((now - self.since).max(0) / self.spacing) as u32;
        if back > 0 {
            self.tokens = (self.tokens + back).min(self.cap);
            self.since += i64::from(back) * self.spacing;
            if self.tokens == self.cap {
                self.since = now;
            }
        }
    }

    /// Takes one token if there is one.
    pub fn take(&mut self, now: i64) -> bool {
        self.refill(now);
        if self.tokens == 0 {
            return false;
        }
        self.tokens -= 1;
        true
    }

    /// When the next token is there (`now` if one is there already).
    pub fn next_at(&mut self, now: i64) -> i64 {
        self.refill(now);
        if self.tokens > 0 {
            now
        } else {
            self.since + self.spacing
        }
    }

    /// P3, P5: `heard(to, class, unheard)` sets the bucket to capacity minus the count, at least 0.
    pub fn set_left(&mut self, unheard: u32, now: i64) {
        self.tokens = self.cap.saturating_sub(unheard);
        self.since = now;
    }

    /// At most `max` tokens from `now` on; the refill keeps its schedule.
    pub fn limit(&mut self, max: u32, now: i64) {
        self.refill(now);
        self.tokens = self.tokens.min(max);
    }

    /// Tokens there at `now`.
    pub fn left(&mut self, now: i64) -> u32 {
        self.refill(now);
        self.tokens
    }

    pub fn give_back(&mut self) {
        self.tokens = (self.tokens + 1).min(self.cap);
    }
}

/// Receiving classes of table L2: `friends.md`'s rows and chat's (`chat.md` *Sender gate*). A group list counts
/// once however many parts it has and arrives at once, so `group-invite` is `Free` here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Offer,
    Card,
    Talk,
    Stranger,
    /// `chat` (`chat.md` *Sender gate*, *Limits*: 10, then one per 3 s).
    Msg,
    /// `group-chat`, all shared groups together: 12, then one per 2 s.
    Group,
    /// `react`, `chat-edit`, `group-react`, `group-chat-edit`, `group-leave`: 15, then one per 2 s.
    Small,
    /// `response`, `removed`, `wave`, a matching `cancel-request`, a right proof.
    Free,
}

fn friend_bucket(class: Class, now: i64) -> Option<Bucket> {
    match class {
        Class::Offer => Some(Bucket::new(2, 30, now)),
        Class::Card => Some(Bucket::new(2, 200, now)),
        Class::Talk => Some(Bucket::new(4, 5, now)),
        Class::Msg => Some(Bucket::new(10, 3, now)),
        Class::Group => Some(Bucket::new(12, 2, now)),
        Class::Small => Some(Bucket::new(15, 2, now)),
        Class::Stranger | Class::Free => None,
    }
}

/// Who sent the note, as the door sorted it (D3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Own,
    Friend,
    Stranger,
}

/// A request's proof, as C7 judged it before the gate (C8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proof {
    None,
    Right,
    /// Matches no code.
    Wrong,
    /// Code taken or revoked, or a time check failed: a stranger's request like any other.
    Other,
}

/// One note as the gate sees it. `catch_up`: relay age over 30 s (G1); `ticket` is kept for a note that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub from: From,
    pub class: Class,
    pub proof: Proof,
    pub catch_up: bool,
    pub ticket: u64,
}

/// The gate's answer for one note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Waits in the sender's line (G2) until `GateRelease`.
    Wait,
    /// Line full: answered `NoteHeld` and forgotten (G2).
    Held,
    Drop,
}

const LINE: usize = 300;

/// Classes whose notes above the rate wait in the sender's line instead of being dropped.
fn delays(class: Class) -> bool {
    matches!(
        class,
        Class::Card | Class::Msg | Class::Group | Class::Small
    )
}
const SENDERS: usize = 512;
const TEN_MIN: i64 = 600;
const SILENCE: [i64; 3] = [300, 1800, 86_400];

/// The quiet schedule after a "no" (G3 received side, P4 sent side): 30, 60, 120, 240, 300 s;
/// 10 min without a "no" starts again at 30 s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quiet {
    last_no: Option<i64>,
    step: usize,
}

const QUIET: [i64; 5] = [30, 60, 120, 240, 300];

impl Quiet {
    pub fn no(&mut self, now: i64) {
        self.step = match self.last_no {
            Some(t) if now - t <= TEN_MIN => (self.step + 1).min(QUIET.len() - 1),
            _ => 0,
        };
        self.last_no = Some(now);
    }

    /// The end of the current pause, if one runs.
    pub fn until(&self, now: i64) -> Option<i64> {
        let end = self.last_no? + QUIET[self.step];
        (now < end).then_some(end)
    }
}

#[derive(Debug)]
struct Sender {
    buckets: HashMap<Class, Bucket>,
    line: VecDeque<u64>,
    /// Notes delayed by their class bucket, in arrival order (G2; chat rows of `chat.md` *Sender gate*).
    cards: VecDeque<(Class, u64)>,
    violations: VecDeque<i64>,
    silenced_until: i64,
    silence_step: usize,
    silence_began: Option<i64>,
    last_seen: i64,
    wrong: VecDeque<i64>,
    quiet: Quiet,
    last_offer: Option<i64>,
}

impl Sender {
    fn new(now: i64) -> Sender {
        Sender {
            buckets: HashMap::new(),
            line: VecDeque::new(),
            cards: VecDeque::new(),
            violations: VecDeque::new(),
            silenced_until: i64::MIN,
            silence_step: 0,
            silence_began: None,
            last_seen: now,
            wrong: VecDeque::new(),
            quiet: Quiet::default(),
            last_offer: None,
        }
    }

    fn silenced(&self, now: i64) -> bool {
        now < self.silenced_until
    }

    /// G4: three violations within 10 min silence for 5 min, then 30 min, then 24 h.
    fn violation(&mut self, now: i64) -> bool {
        self.violations.push_back(now);
        while self.violations.front().is_some_and(|t| now - t > TEN_MIN) {
            self.violations.pop_front();
        }
        if self.violations.len() < 3 {
            return false;
        }
        self.violations.clear();
        if self.silence_began.is_some_and(|b| now - b > 86_400) {
            self.silence_step = 0;
        }
        self.silenced_until = now + SILENCE[self.silence_step];
        self.silence_began = Some(now);
        self.silence_step = (self.silence_step + 1).min(SILENCE.len() - 1);
        true
    }
}

/// The one gate state of `friends.md` D1 (owned by `holm-social`, used by `door` and `GateRelease`).
#[derive(Debug, Default)]
pub struct Gate {
    senders: HashMap<String, Sender>,
    strangers_total: Option<Bucket>,
    wrong_total: VecDeque<i64>,
    /// Senders silenced by the last call, for the log (at most one line a minute each, G4).
    pub newly_silenced: Vec<String>,
}

impl Gate {
    pub fn is_silenced(&self, sender: &str, now: i64) -> bool {
        self.senders.get(sender).is_some_and(|s| s.silenced(now))
    }

    /// B4: unblocking clears that person's gate.
    pub fn clear(&mut self, sender: &str) {
        self.senders.remove(sender);
    }

    /// G3: the user declined a friend's offer (not an automatic "no").
    pub fn declined(&mut self, sender: &str, now: i64) {
        self.sender(sender, now).quiet.no(now);
    }

    pub fn tracked(&self) -> usize {
        self.senders.len()
    }

    fn sender(&mut self, key: &str, now: i64) -> &mut Sender {
        if !self.senders.contains_key(key) && self.senders.len() >= SENDERS {
            // G1: the one longest unseen goes first, silenced ones last.
            let out = self
                .senders
                .iter()
                .min_by_key(|(_, s)| (s.silenced(now), s.last_seen))
                .map(|(k, _)| k.clone());
            if let Some(k) = out {
                self.senders.remove(&k);
            }
        }
        let s = self
            .senders
            .entry(key.to_string())
            .or_insert_with(|| Sender::new(now));
        s.last_seen = now;
        s
    }

    /// Counts one violation for `key` (G4).
    pub fn violation(&mut self, key: &str, now: i64) {
        self.violate(key, now);
    }

    fn violate(&mut self, key: &str, now: i64) {
        if self.sender(key, now).violation(now) {
            self.newly_silenced.push(key.to_string());
        }
    }

    /// One note through the gate (G1, G2, G3, C8).
    pub fn pass(&mut self, sender: &str, n: Arrival, now: i64) -> Verdict {
        let Arrival {
            from,
            class,
            proof,
            catch_up,
            ticket,
        } = n;
        if from == From::Own {
            return Verdict::Pass;
        }
        if self.sender(sender, now).silenced(now) {
            return Verdict::Drop;
        }
        match from {
            From::Stranger => self.stranger(sender, class, proof, now),
            _ => self.friend(sender, class, catch_up, ticket, now),
        }
    }

    fn stranger(&mut self, key: &str, class: Class, proof: Proof, now: i64) -> Verdict {
        match (class, proof) {
            (_, Proof::Right) | (Class::Free, _) => return Verdict::Pass,
            (_, Proof::Wrong) => {
                // C8: 5 per sender in 10 min and 60 a minute in all, besides the stranger tokens.
                let s = self.sender(key, now);
                s.wrong.retain(|t| now - t < TEN_MIN);
                let mine = s.wrong.len();
                self.wrong_total.retain(|t| now - t < 60);
                if mine >= 5 || self.wrong_total.len() >= 60 {
                    self.violate(key, now);
                    return Verdict::Drop;
                }
                self.sender(key, now).wrong.push_back(now);
                self.wrong_total.push_back(now);
            }
            (Class::Stranger, _) => {}
            // A friends-only kind from a stranger: dropped, no violation (G4).
            _ => return Verdict::Drop,
        }
        let total = self
            .strangers_total
            .get_or_insert_with(|| Bucket::new(15, 4, now));
        let own_ok = {
            let s = self.senders.get_mut(key).expect("tracked above");
            s.buckets
                .entry(Class::Stranger)
                .or_insert_with(|| Bucket::new(3, 200, now))
                .next_at(now)
                == now
        };
        if own_ok && total.next_at(now) == now {
            total.take(now);
            self.senders
                .get_mut(key)
                .expect("tracked")
                .buckets
                .get_mut(&Class::Stranger)
                .expect("made")
                .take(now);
            Verdict::Pass
        } else {
            self.violate(key, now);
            Verdict::Drop
        }
    }

    fn friend(
        &mut self,
        key: &str,
        class: Class,
        catch_up: bool,
        ticket: u64,
        now: i64,
    ) -> Verdict {
        if class == Class::Offer {
            let s = self.sender(key, now);
            let early = s.quiet.until(now).is_some() || s.last_offer.is_some_and(|t| now - t < 15);
            if early {
                self.violate(key, now);
                return Verdict::Drop;
            }
        }
        if class == Class::Free || catch_up {
            return Verdict::Pass;
        }
        let s = self.sender(key, now);
        let Some(b) = friend_bucket(class, now) else {
            return Verdict::Pass;
        };
        // A card note waits behind an earlier waiting card note, so order holds.
        if delays(class) && s.cards.iter().any(|(c, _)| *c == class) {
            return self.wait(key, class, ticket, now);
        }
        if s.buckets.entry(class).or_insert(b).take(now) {
            if class == Class::Offer {
                s.last_offer = Some(now);
            }
            return Verdict::Pass;
        }
        match class {
            c if delays(c) => self.wait(key, c, ticket, now),
            _ => {
                self.violate(key, now);
                Verdict::Drop
            }
        }
    }

    fn wait(&mut self, key: &str, class: Class, ticket: u64, now: i64) -> Verdict {
        let s = self.sender(key, now);
        if s.line.len() + s.cards.len() >= LINE {
            self.violate(key, now);
            return Verdict::Held;
        }
        s.cards.push_back((class, ticket));
        Verdict::Wait
    }

    /// `GateRelease(sender)`: the tickets of waiting notes that have a token now, in order within each class. Each
    /// goes through D2 and D3 again (G2).
    pub fn release(&mut self, sender: &str, now: i64) -> Vec<u64> {
        let Some(s) = self.senders.get_mut(sender) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut blocked: Vec<Class> = Vec::new();
        let mut keep = VecDeque::new();
        for (class, ticket) in s.cards.drain(..) {
            let b = s.buckets.entry(class).or_insert_with(|| {
                friend_bucket(class, now).expect("delayed classes have a bucket")
            });
            if !blocked.contains(&class) && b.take(now) {
                out.push(ticket);
            } else {
                blocked.push(class);
                keep.push_back((class, ticket));
            }
        }
        s.cards = keep;
        out
    }

    /// When the next waiting note of `sender` can go, for the timer `GateRelease`.
    pub fn release_at(&mut self, sender: &str, now: i64) -> Option<i64> {
        let s = self.senders.get_mut(sender)?;
        let classes: Vec<Class> = s.cards.iter().map(|(c, _)| *c).collect();
        classes
            .into_iter()
            .map(|c| {
                s.buckets
                    .entry(c)
                    .or_insert_with(|| {
                        friend_bucket(c, now).expect("delayed classes have a bucket")
                    })
                    .next_at(now)
            })
            .min()
    }

    /// B1: a removed friend's waiting notes are released through D2 and D3.
    pub fn drain(&mut self, sender: &str) -> Vec<u64> {
        self.senders
            .get_mut(sender)
            .map(|s| {
                s.line
                    .drain(..)
                    .chain(s.cards.drain(..).map(|(_, t)| t))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// P2: the receiver counts whole seconds from arrival, so each spacing is taken 2 s longer when sending.
pub const RESERVE: i64 = 2;

/// Sending rows of table L3 for non-chat kinds, per receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SendClass {
    Offer,
    /// Profile, "added you", request to a friend.
    Card,
    /// `ping`, `here`, `waiting`.
    Talk,
    /// Request or "added you" to a non-friend, and withdrawals (never held, but take a token).
    Stranger,
}

fn send_bucket(class: SendClass, now: i64) -> Bucket {
    match class {
        SendClass::Offer => Bucket::new(2, 30 + RESERVE, now),
        SendClass::Card => Bucket::new(2, 200 + RESERVE, now),
        SendClass::Talk => Bucket::new(4, 5 + RESERVE, now),
        SendClass::Stranger => Bucket::new(3, 200 + RESERVE, now),
    }
}

#[derive(Debug, Default)]
struct Receiver {
    buckets: HashMap<SendClass, Bucket>,
    last_offer: Option<i64>,
    quiet: Quiet,
}

/// The sending pace of one Holm (P1 to P4): "now" or "at t".
#[derive(Debug, Default)]
pub struct Pace {
    receivers: HashMap<String, Receiver>,
}

impl Pace {
    /// When a note of `class` to `to` may leave; `now` means at once. Asking takes no token.
    pub fn at(&mut self, to: &str, class: SendClass, now: i64) -> i64 {
        let r = self.receivers.entry(to.to_string()).or_default();
        let mut t = r
            .buckets
            .entry(class)
            .or_insert_with(|| send_bucket(class, now))
            .next_at(now);
        if class == SendClass::Offer {
            if let Some(last) = r.last_offer {
                t = t.max(last + 15 + RESERVE);
            }
            if let Some(end) = r.quiet.until(now) {
                t = t.max(end + RESERVE);
            }
        }
        t
    }

    /// Records a note that left (the caller asked `at` first).
    pub fn sent(&mut self, to: &str, class: SendClass, now: i64) {
        let r = self.receivers.entry(to.to_string()).or_default();
        r.buckets
            .entry(class)
            .or_insert_with(|| send_bucket(class, now))
            .take(now);
        if class == SendClass::Offer {
            r.last_offer = Some(now);
        }
    }

    /// P4: a "no" from the friend to a file, stream or call.
    pub fn no(&mut self, to: &str, now: i64) {
        self.receivers
            .entry(to.to_string())
            .or_default()
            .quiet
            .no(now);
    }

    /// P3, P5: a friend heard with `unheard` notes of `class` on their way.
    pub fn heard(&mut self, to: &str, class: SendClass, unheard: u32, now: i64) {
        let r = self.receivers.entry(to.to_string()).or_default();
        r.buckets
            .entry(class)
            .or_insert_with(|| send_bucket(class, now))
            .set_left(unheard, now);
    }
}

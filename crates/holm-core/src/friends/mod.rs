//! Area `friends` (`friends.md`): the event handler around the pure parts of `holm-social` (door, gate, Book,
//! presence, devices). Built: the door and its tickets (D1 to D5, G2), received notes, the user's answers, R8,
//! identity and codes (`codes.rs`), profile, R9, V1, V6 and presence asking (`share.rs`). Open: `docs/findings-pkg-2-3.md`.

mod cards;
mod codes;
mod route;
mod share;
#[cfg(test)]
mod tests;

pub use cards::{Pages, view};
pub use codes::{Choice, CodeView, Fetched, IdPage, IdRead, IdState, Why};
use codes::{Codes, invite_result};
use holm_social::friends::Doing;
use holm_wire::note::{Activity, Profile};
pub use route::{NTFY, Route, Unheard, card_server, ntfy_again, own_server, route, tidy};
use share::Share;
pub use share::{ActiveRow, Merged, Owe, PICTURE_MAX, PictureChoice, Shrunk};

use crate::common::{Answer, Ctx, Input, Mono, OpId};
use crate::scheduler::Due;
use holm_social::friends::{
    Devices, InRequest, Incoming, Invite, Limiter, OutRequest, OutState, Outcome, Presence, Typed,
    invite_message, is_sign_of_life, long_result, same_name, typed,
};
use holm_social::inbox::{Door, Known, NoteIn, door, fresh};
use holm_social::pacing::{From, Gate, Proof};
use holm_wire::code::FriendCard;
use holm_wire::note::{Body, Kind, age};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// S2, S8.
pub const RELAY: &str = "https://relay.holmnotch.ch";
/// *State*: while `Settings` is not `Loaded` the gate keeps the first 300 notes.
const HELD_MAX: usize = 300;

/// A friend: the card of `formats-identity.md` 6 and what the Book keeps with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Friend {
    pub key: String,
    pub name: String,
    pub inbox: String,
    pub server: Option<String>,
    /// `AddedByRequestId` (R3, R5, R6).
    pub added_by: Option<String>,
    pub status: Option<String>,
    pub colour: Option<String>,
    pub picture: Option<Vec<u8>>,
    /// F3 `ProfileSent`.
    pub profile_sent: Option<String>,
}

/// The friends part of `settings.json` and `holm3.json` as the disk hands it (`Data::Loaded`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub own_key: String,
    pub device_id: Option<String>,
    pub friends: Vec<Friend>,
    pub incoming: Vec<InRequest>,
    pub outgoing: Vec<OutRequest>,
    /// `BlockedKeys` with `BlockedNames`.
    pub blocked: Vec<(String, String)>,
    /// `holm3.json` `AddedYou`.
    pub offers: Vec<Friend>,
    pub own_server: Option<String>,
    pub waves: bool,
    /// `FriendInvites` (C1, C2, C4).
    pub invites: Vec<Invite>,
    /// `AirDrop` (Beam) off: no code is made or used (C2, C6).
    pub beam_off: bool,
    /// `ProfileName` and the computer account's name for C9.
    pub own_name: String,
    pub account_name: String,
    /// F1: `ProfileStatus`, `ProfileColor`, `ProfilePicture`.
    pub own_status: Option<String>,
    pub own_colour: Option<String>,
    pub own_picture: Option<Vec<u8>>,
    /// P3 `Owed` items of this area's kinds (`Item` null).
    pub owed: Vec<(String, Owe)>,
    /// S6 `AllowLegacyNtfy`.
    pub legacy_ntfy: bool,
    /// S5 `FriendsRelay` (`settings.json`) and `InboxMove` (`holm3.json`).
    pub friends_relay: bool,
    pub inbox_move: bool,
    /// `InboxMove.At` (wall seconds) when `InboxMove.HideInvites` is set (S5, C1).
    pub hide_invites: Option<i64>,
    /// P3, P5 `Unheard` (`holm3.json`).
    pub unheard: Vec<Unheard>,
}

/// `PostAnswer.answer` (`relay.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Posted {
    Posted,
    /// `at` (wall seconds) when the relay gave no status; `None` with a status (C2: a refusal).
    Later(Option<i64>),
    Failed,
}

/// The area a note is handed to (D4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Chat,
    Beam,
    Calls,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Accept(String),
    Decline(String),
    Withdraw(String),
    AddBack(String),
    Remove(String),
    Block(String),
    Unblock(String),
    Answer {
        question: u32,
        yes: bool,
    },
    Wave(String),
    /// C5: *Add friend* or Enter with the typed text.
    AddCode(String),
    CopyCode,
    CopyInviteMessage,
    CopyLongCode,
    RevokeAndRenew,
    /// C2: *Revoke and renew* reads *Try again* while there is no code.
    TryAgain,
    IdentityChoice(Choice),
    /// F2: the file the picker gave.
    PickPicture(String),
    /// F1: `ProfileApplied(ProfileDraft)`.
    ApplyProfile {
        picture: Option<PictureChoice>,
        name: String,
        status: String,
        colour: Option<String>,
    },
    /// O7: *Active now* opened or closed.
    ActiveNow(bool),
    /// N1: `CardAnswered(id, button)` of a friend card.
    CardButton {
        id: String,
        button: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `Data::Loaded(Settings)` with `holm3.json`.
    Loaded(Box<Book>),
    /// `Data::Written(Settings)`: notes waiting for the write get `NoteDone` (D5).
    Written,
    NoteToDoor {
        note: Box<NoteIn>,
        body: Box<Body>,
    },
    PostAnswer {
        post: OpId,
        answer: Posted,
    },
    Ui(Intent),
    ChatHeard(String),
    CallHeard(String),
    SendFailed(String),
    DeviceSendFailed(String),
    OfferDeclined(String),
    NotchCanShow(bool),
    WavesSwitch(bool),
    IdentityRead(IdRead),
    IdentityMade {
        op: OpId,
        key: String,
        inbox: String,
    },
    IdentityFailed {
        op: OpId,
    },
    /// `DiskEvent::Written(Identity)` of the `SaveIdentity` order.
    IdentityWritten {
        op: OpId,
    },
    IdentitySaveFailed {
        op: OpId,
    },
    Resumed,
    /// Signed in, and the last fetch found an identity section (I3 *Take the identity from my Holm account*).
    Account {
        signed_in: bool,
        holds: bool,
    },
    /// `PageShown` / `PageLeft` of *Add a friend*.
    AddFriendPage(bool),
    /// `InviteDerived`: `card` is the sealed own card when the job made the code (C2).
    InviteDerived {
        op: OpId,
        code: String,
        inbox: String,
        proof: String,
        card: Option<String>,
    },
    CardsFetched {
        post: OpId,
        answer: Fetched,
    },
    CardOpened {
        op: OpId,
        card: Box<FriendCard>,
    },
    CardRefused {
        op: OpId,
    },
    ClipboardWritten {
        op: OpId,
        ok: bool,
    },
    PictureShrunk {
        op: OpId,
        result: Shrunk,
    },
    /// `HubWindow(Closed)`: the candidate picture goes (F2).
    HubClosed,
    ShareViewOpened,
    DevicesWanted,
    /// The relay connected again (O2).
    RelayConnected,
    WantsToKnow {
        key: String,
        waiting: bool,
        after_run: bool,
    },
    /// `transfer.md`: `AskFriend(key)` and `TellWaiting(key)` (O2, P5).
    AskFriend(String),
    TellWaiting(String),
    /// O6: what this computer is doing.
    Doing(Doing),
    ShareActivity(bool),
    FriendsMerged(Box<Merged>),
    /// K1: the write permit of `storage.md` S3 is `Open`.
    PermitOpen,
    /// N1: `CardRefused` of `notch-cards.md` for a friend card; `silenced` for full screen or hidden.
    NotchCardRefused {
        id: String,
        silenced: bool,
    },
    /// N3: `ClipboardCopy(seq, text)`.
    ClipboardCopy {
        seq: u64,
        text: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    NoteDone(u64),
    NoteHeld(u64),
    NoteDropped(u64),
    /// Handed to the relay area, which builds, paces and seals the note (`relay.md` P1).
    SendNote {
        post: OpId,
        to: String,
        kind: Kind,
        request: Option<String>,
        accepted: Option<bool>,
        /// R1: the other person's card, for a receiver who is not a friend yet.
        card: Option<Box<FriendCard>>,
        /// C6: `X`, the proof of the invite code.
        proof: Option<String>,
        /// F3: the profile of a `profile` note.
        profile: Option<Box<Profile>>,
        /// O6: `Y`, `V`, `W`, `Z` of `ping` and `here`, and `Q`.
        activity: Option<Box<Activity>>,
        count: Option<i32>,
        /// V2, V3: `H` = true of a `device` note.
        hello: bool,
    },
    /// `Disk::Load(Identity)` again (`Disk::Retry`).
    RetryIdentity,
    /// `Job::MakeIdentity` (A.3) or `Job::ReplaceIdentity` (A.7, `replace`).
    MakeIdentity {
        op: OpId,
        replace: bool,
    },
    /// `Disk::SaveTogether` with the members and the friends values of A.3 or A.7.
    SaveIdentity {
        op: OpId,
    },
    IdentityPage(IdPage),
    /// W2: once per cause.
    IdentityMessage(Why),
    IdentityChanged,
    AccountIdentityWanted,
    /// F.2 / F.3 in a job: `code` `None` draws a new code and seals `card` with `E` = `expires`.
    DeriveInvite {
        op: OpId,
        code: Option<String>,
        card: Option<String>,
        expires: i64,
    },
    /// C2: the sealed card to the invite inbox through the relay (`SendNote` with `class: profile`).
    PostCard {
        post: OpId,
        topic: String,
        card: String,
    },
    FetchCards {
        post: OpId,
        topic: String,
    },
    /// F.3 in a job: the first card that opens and reads wins (`CardOpened`), else `CardRefused`.
    OpenCards {
        op: OpId,
        code: String,
        cards: Vec<String>,
    },
    Clipboard {
        op: OpId,
        text: String,
    },
    CodeView(CodeView),
    SaveSettings,
    /// C5, C10: the result under the code field; `taken` empties the field (the view's `taken`).
    Typed {
        text: String,
        taken: bool,
    },
    NoteForArea {
        area: Area,
        ticket: u64,
    },
    FriendHeard(String),
    FriendOnline(String),
    FriendOffline(String),
    FriendRemoved {
        key: String,
        by_me: bool,
        name: String,
    },
    FriendBlocked(String),
    DeviceGone(String),
    RequestsWaiting(usize),
    /// A request, "added you" or wave card (N1); `warning` as R4 and R10.
    Card {
        id: String,
        text: String,
        warning: bool,
    },
    CardDone(String),
    /// N1: the result of a card's attempt on the same `id`, no buttons, 5 s.
    CardResult {
        id: String,
        text: String,
    },
    /// `Popout(FriendLine)`, or `ToolLine` for W1 (`tool`).
    Line {
        text: String,
        tone: Tone,
        tool: bool,
    },
    Question {
        id: u32,
        title: String,
        text: String,
    },
    /// A log counter (D1: no name, no key).
    Log {
        code: &'static str,
    },
    /// F2: `Job` that reads, checks and shrinks the chosen picture.
    ShrinkPicture {
        op: OpId,
        path: String,
    },
    /// F2: the profile view's `candidate`.
    Candidate {
        number: u32,
        pixels: u64,
    },
    PictureText(String),
    /// O7: *Active now* rebuilt.
    ActiveView(Vec<ActiveRow>),
    /// V6: the last 7 days of the inbox (`relay.md`).
    FetchInbox {
        days: u32,
    },
    FriendsChanged,
    FriendsCount {
        n: usize,
        quiet: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    PresenceEnd,
    GateRelease,
    ExpireLists,
    DeviceEnd,
    /// C10: 25 s after the typed request's `Posted`.
    RequestTimeout,
    IdentityRetry,
    InviteRenew,
    CardLookupAgain,
    FeedbackBack,
    Repost,
    AskDue,
    WaitAsk,
    OwedAsk,
    PingRound,
    ActiveRound,
    /// P1: notes held by the pace.
    Paced,
    /// N1: "Asking…" / "Adding your friend…" asked again every 50 s.
    CardAgain,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match self {
            Event::PostAnswer { post, answer } => Some(Answer {
                op: *post,
                last: !matches!(answer, Posted::Later(_)),
            }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match self {
            Effect::SendNote { post, .. }
            | Effect::PostCard { post, .. }
            | Effect::FetchCards { post, .. } => Some(*post),
            _ => None,
        }
    }
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

/// What a post was for, so its `PostAnswer` can finish it.
#[derive(Clone, Debug)]
enum Post {
    Answer {
        id: String,
        yes: bool,
    },
    Withdraw(String),
    Removed(String),
    Wave(String, String),
    /// C2: the card of a new code.
    Invite {
        code: String,
        expires: i64,
    },
    /// R1: request `id` to `key`; `new` when this try made the entry.
    Request {
        id: String,
        name: String,
        new: bool,
    },
    /// F3, R9.
    Owed {
        key: String,
        what: Owe,
        hash: Option<String>,
    },
    Plain,
}

#[derive(Clone, Debug)]
enum Ask {
    Remove(String),
    Block(String),
    /// B4: unblock, then send the request of this card (with the proof of an invite code, C6).
    Unblock(Box<FriendCard>, Option<String>),
    /// I3: *Make a new identity…* confirmed.
    MakeNew,
}

#[derive(Debug, Default)]
pub struct State {
    loaded: Option<Book>,
    gate: Gate,
    incoming: Incoming,
    presence: Presence,
    devices: Devices,
    waves_sent: Limiter,
    waves_shown: Limiter,
    posts: HashMap<OpId, Post>,
    questions: BTreeMap<u32, Ask>,
    next_question: u32,
    /// Notes held while `Settings` is not loaded, in arrival order.
    held: Vec<(NoteIn, Body)>,
    /// Notes waiting in a gate line, by ticket.
    waiting: BTreeMap<u64, (NoteIn, Body)>,
    /// Tickets answered with `NoteDone` after the next `Written` (D5).
    after_write: Vec<u64>,
    can_show: bool,
    device_answered: Option<i64>,
    /// V5: an own computer was heard from in this run.
    own_heard: bool,
    /// C10, C6: the typed request whose result the field waits for (id, name), whether its 25 s run, and
    /// whether it came from an invite code.
    typed: Option<(String, String, bool, bool)>,
    codes: Codes,
    share: Share,
    /// P1 to P5: the sending pace, and the notes it holds with their time.
    pace: holm_social::pacing::Pace,
    paced: Vec<(i64, Effect)>,
    /// K1, S5.
    permit_open: bool,
    tidied: bool,
    s5_written: bool,
    cards: cards::Cards,
}

fn secs(c: &C) -> i64 {
    c.now.wall.0.div_euclid(1000)
}

fn mono_secs(c: &C) -> i64 {
    (c.now.mono.0 / 1000) as i64
}

fn at_secs(c: &C, s: i64) -> Due {
    let wait = (s - secs(c)).max(0) as u64 * 1000;
    Due::mono(Mono(c.now.mono.0 + wait), 1000)
}

fn line(c: &mut C, text: String, tone: Tone) {
    c.emit(Effect::Line {
        text,
        tone,
        tool: false,
    });
}

/// Ends a note that changed nothing: `NoteDone` from a friend or own computer, `NoteDropped` from a stranger (D5).
fn nothing(c: &mut C, from: From, ticket: u64) {
    c.emit(if from == From::Stranger {
        Effect::NoteDropped(ticket)
    } else {
        Effect::NoteDone(ticket)
    });
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.timer(c, k),
            Input::System(_) | Input::Fact(_) => {}
        }
    }

    /// The Book as it stands, with the incoming list (views and tests).
    /// V5: `chat.md` O7 sends copies of own messages only when signed in to an account or an own computer was heard.
    pub fn copies_wanted(&self, signed_in: bool) -> bool {
        signed_in || self.own_heard
    }

    pub fn snapshot(&self) -> Option<(&Book, &[InRequest])> {
        self.loaded
            .as_ref()
            .map(|b| (b, self.incoming.list.as_slice()))
    }

    fn b(&self) -> &Book {
        self.loaded.as_ref().expect("loaded")
    }

    fn bm(&mut self) -> &mut Book {
        self.loaded.as_mut().expect("loaded")
    }

    fn known(&self) -> Known {
        let b = self.b();
        let mut requests: HashMap<String, String> = self
            .incoming
            .list
            .iter()
            .map(|r| (r.id.clone(), r.key.clone()))
            .collect();
        for f in &b.friends {
            if let Some(r) = &f.added_by {
                requests.insert(r.clone(), f.key.clone());
            }
        }
        Known {
            own_key: b.own_key.clone(),
            device_id: b.device_id.clone(),
            blocked: b.blocked.iter().map(|(k, _)| k.clone()).collect(),
            friends: b
                .friends
                .iter()
                .map(|f| (f.key.clone(), f.server.clone()))
                .collect(),
            requests,
        }
    }

    fn friend(&self, key: &str) -> Option<&Friend> {
        self.loaded.as_ref()?.friends.iter().find(|f| f.key == key)
    }

    fn name_of(&self, key: &str) -> String {
        self.friend(key).map(|f| f.name.clone()).unwrap_or_default()
    }

    /// S2: none, the relay, ntfy.sh (which counts as none while the switch is off) or the own server (S4).
    fn trusted(&self, server: Option<&str>) -> bool {
        match server.map(|s| s.trim_end_matches('/')) {
            None | Some(RELAY) | Some("https://ntfy.sh") => true,
            Some(s) => {
                self.b()
                    .own_server
                    .as_deref()
                    .map(|o| o.trim_end_matches('/'))
                    == Some(s)
            }
        }
    }

    fn save(&mut self, c: &mut C, ticket: Option<u64>) {
        c.emit(Effect::SaveSettings);
        self.after_write.extend(ticket);
    }

    fn send(
        &mut self,
        c: &mut C,
        to: &str,
        kind: Kind,
        request: Option<String>,
        accepted: Option<bool>,
        why: Post,
    ) {
        let (activity, count) = if matches!(kind, Kind::Ping | Kind::Here) {
            self.shared(c)
        } else {
            (None, None)
        };
        if kind == Kind::Device {
            self.device_id(c);
        }
        let post = c.next_op();
        self.posts.insert(post, why);
        self.out(
            c,
            Effect::SendNote {
                post,
                to: to.to_string(),
                kind,
                request,
                accepted,
                card: None,
                proof: None,
                profile: None,
                activity: activity.map(Box::new),
                count,
                hello: false,
            },
        );
    }

    fn requests_changed(&self, c: &mut C) {
        c.emit(Effect::RequestsWaiting(self.incoming.list.len()));
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Loaded(b) => self.load(c, *b),
            Event::Written => {
                for t in std::mem::take(&mut self.after_write) {
                    c.emit(Effect::NoteDone(t));
                }
                self.s5_after_write(c);
            }
            Event::PermitOpen => {
                self.permit_open = true;
                self.tidy_once(c);
            }
            Event::NotchCardRefused { id, silenced } => self.card_refused(id, silenced),
            Event::ClipboardCopy { seq, text } => self.copied(c, seq, &text),
            Event::NoteToDoor { note, body } => self.note(c, *note, *body),
            Event::PostAnswer { post, answer } => self.post_answer(c, post, answer),
            Event::Ui(Intent::IdentityChoice(ch)) => self.identity_intent(c, ch),
            Event::Ui(i) => {
                // *Load state*: the Book refuses every change.
                if self.loaded.is_some() && self.gate_identity(c, &i) {
                    self.intent(c, i);
                }
            }
            Event::ChatHeard(k) | Event::CallHeard(k) => self.heard(c, &k),
            Event::SendFailed(k) => {
                if self.presence.failed(&k, secs(c)) {
                    self.share.theirs.remove(&k);
                    c.emit(Effect::FriendOffline(k));
                }
            }
            Event::DeviceSendFailed(id) => {
                if self.devices.failed(&id) {
                    c.emit(Effect::DeviceGone(id));
                }
            }
            Event::OfferDeclined(k) => {
                self.gate.declined(&k, secs(c));
                self.pace.no(&k, secs(c));
            }
            Event::NotchCanShow(b) => {
                self.can_show = b;
                if b {
                    self.silenced_again(c);
                }
            }
            Event::WavesSwitch(on) => {
                if let Some(b) = self.loaded.as_mut() {
                    b.waves = on;
                }
            }
            other => {
                if let Some(o) = self.share_event(c, other) {
                    self.codes_event(c, o);
                }
            }
        }
    }

    fn load(&mut self, c: &mut C, b: Book) {
        self.incoming.list = b.incoming.clone();
        self.incoming.tidy();
        self.loaded = Some(b);
        if let Some(k) = self.codes_key() {
            self.bm().own_key = k;
        }
        c.arm(
            TimerKey::ExpireLists,
            Due::every(c.now.mono, 3_600_000, 60_000),
        );
        self.expire_lists(c);
        self.requests_changed(c);
        self.profile_check(c, None);
        self.tidy_once(c);
        // *State*: held notes run through the door again, in arrival order.
        for (n, body) in std::mem::take(&mut self.held) {
            self.note(c, n, body);
        }
    }

    fn note(&mut self, c: &mut C, n: NoteIn, body: Body) {
        if self.loaded.is_none() {
            // Over 300 the note is not kept: the relay delivers it again after the next start.
            c.emit(Effect::NoteHeld(n.ticket));
            if self.held.len() < HELD_MAX {
                self.held.push((n, body));
            }
            return;
        }
        let known = self.known();
        match door(&mut self.gate, &known, secs(c), &n) {
            Err(_) | Ok(Door::Drop) => {
                c.emit(Effect::Log { code: "door" });
                c.emit(Effect::NoteDropped(n.ticket));
            }
            Ok(Door::Queued) => {
                c.emit(Effect::NoteHeld(n.ticket));
                self.waiting.insert(n.ticket, (n, body));
                self.arm_release(c);
            }
            Ok(Door::Pass(from)) => self.act(c, from, n, body),
        }
    }

    fn waiting_senders(&self) -> BTreeSet<String> {
        self.waiting
            .values()
            .map(|(n, _)| n.sender.clone())
            .collect()
    }

    fn arm_release(&mut self, c: &mut C) {
        let now = secs(c);
        let next = self
            .waiting_senders()
            .iter()
            .filter_map(|s| self.gate.release_at(s, now))
            .min();
        match next {
            Some(t) => c.arm(TimerKey::GateRelease, at_secs(c, t)),
            None => c.disarm(TimerKey::GateRelease),
        }
    }

    fn gate_release(&mut self, c: &mut C) {
        let now = secs(c);
        for s in self.waiting_senders() {
            for t in self.gate.release(&s, now) {
                if let Some((n, body)) = self.waiting.remove(&t) {
                    self.again(c, n, body);
                }
            }
        }
        self.arm_release(c);
    }

    /// G2, B1: a released note goes through D2 and D3 again.
    fn again(&mut self, c: &mut C, n: NoteIn, body: Body) {
        if self.b().blocked.iter().any(|(k, _)| *k == n.sender) {
            return c.emit(Effect::NoteDropped(n.ticket));
        }
        let from = if self.friend(&n.sender).is_some() {
            From::Friend
        } else {
            From::Stranger
        };
        if from == From::Stranger && !matches!(n.kind, Kind::Request | Kind::Added) {
            return c.emit(Effect::NoteDropped(n.ticket));
        }
        self.act(c, from, n, body);
    }

    fn act(&mut self, c: &mut C, from: From, n: NoteIn, body: Body) {
        let now = secs(c);
        let t = n.ticket;
        // D4: other areas' kinds.
        let area = match n.kind {
            Kind::Chat
            | Kind::React
            | Kind::ChatEdit
            | Kind::GroupInvite
            | Kind::GroupChat
            | Kind::GroupReact
            | Kind::GroupLeave
            | Kind::GroupChatEdit => Some(Area::Chat),
            Kind::Files => Some(Area::Beam),
            Kind::Stream | Kind::VideoCall => Some(Area::Calls),
            _ => None,
        };
        if let Some(area) = area {
            return c.emit(Effect::NoteForArea { area, ticket: t });
        }
        if !fresh(n.kind, now, n.t, n.relay_age) {
            return nothing(c, from, t);
        }
        if from == From::Friend && matches!(n.kind, Kind::Ping | Kind::Here) {
            match &body.activity {
                Some(a) => self.share.theirs.insert(n.sender.clone(), a.clone()),
                None => self.share.theirs.remove(&n.sender),
            };
        }
        if from == From::Friend && is_sign_of_life(n.kind, age(now, n.t, n.relay_age), n.waited) {
            self.heard(c, &n.sender);
        }
        match (from, n.kind) {
            (From::Own, Kind::Device) => self.device(c, &n, &body),
            (From::Friend, Kind::Ping | Kind::Waiting) => {
                // O3: `here` at most once per 10 s per friend.
                if self.presence.may_answer(&n.sender, now) {
                    self.send(c, &n.sender, Kind::Here, None, None, Post::Plain);
                }
                c.emit(Effect::NoteDone(t));
            }
            (From::Friend, Kind::Wave) => self.wave_in(c, &n),
            (_, Kind::Request) => self.request(c, from, &n, &body),
            (_, Kind::Response) => self.response(c, from, &n, &body),
            (_, Kind::CancelRequest) => self.cancel_in(c, from, &n),
            (_, Kind::Added) => self.added(c, from, &n, &body),
            (From::Friend, Kind::Removed) => {
                let name = self.name_of(&n.sender);
                self.drop_friend(c, &n.sender);
                c.emit(Effect::FriendRemoved {
                    key: n.sender.clone(),
                    by_me: false,
                    name: name.clone(),
                });
                line(c, format!("{name} removed you"), Tone::Plain);
                self.save(c, Some(t));
            }
            (From::Friend, Kind::Profile) => self.profile(c, &n, &body),
            _ => nothing(c, from, t),
        }
    }

    fn heard(&mut self, c: &mut C, key: &str) {
        if self.friend(key).is_none() {
            return;
        }
        c.emit(Effect::FriendHeard(key.to_string()));
        if self.presence.heard(key, secs(c)) {
            c.emit(Effect::FriendOnline(key.to_string()));
        }
        if let Some(t) = self.presence.next_end() {
            c.arm(TimerKey::PresenceEnd, at_secs(c, t));
        }
        self.heard_pace(c, key);
        self.flush(c, key);
    }

    fn device(&mut self, c: &mut C, n: &NoteIn, body: &Body) {
        let now = secs(c);
        let id = n.device.clone().unwrap_or_default();
        self.own_heard = true;
        for gone in self.devices.heard(&id, &body.name, now) {
            c.emit(Effect::DeviceGone(gone));
        }
        // V2: an own `device` with `H` = true gets one back, at most every 10 s.
        if body.question && self.device_answered.is_none_or(|t| now - t >= 10) {
            self.device_answered = Some(now);
            let own = self.b().own_key.clone();
            self.send(c, &own, Kind::Device, None, None, Post::Plain);
        }
        c.arm(TimerKey::DeviceEnd, at_secs(c, now + 1800));
        c.emit(Effect::NoteDone(n.ticket));
    }

    fn wave_in(&mut self, c: &mut C, n: &NoteIn) {
        let old = age(secs(c), n.t, n.relay_age);
        // W2: at most 120 s old, `Waves` on, once per friend in 30 s and 20 an hour shown; the rest ignored.
        if self.b().waves
            && old <= 120
            && self.waves_shown.try_take(&n.sender, mono_secs(c)).is_ok()
        {
            let text = format!("{} waves at you", self.name_of(&n.sender));
            if self.can_show {
                c.emit(Effect::Card {
                    id: format!("wave:{}", n.ticket),
                    text,
                    warning: false,
                });
            } else {
                line(c, text, Tone::Plain);
            }
        }
        c.emit(Effect::NoteDone(n.ticket));
    }

    fn request(&mut self, c: &mut C, from: From, n: &NoteIn, body: &Body) {
        let t = n.ticket;
        let (Some(card), Some(id)) = (&body.card, &body.request) else {
            return nothing(c, from, t);
        };
        if card.key.as_str() != n.sender || !self.trusted(card.server.as_deref()) {
            return nothing(c, from, t);
        }
        if from == From::Friend {
            // R4, R7: a request from a friend repairs: card refreshed, "yes" posted without asking.
            self.refresh(&n.sender, &card.name, card.server.as_deref());
            self.send(
                c,
                &n.sender,
                Kind::Response,
                Some(id.clone()),
                Some(true),
                Post::Plain,
            );
            return self.save(c, Some(t));
        }
        let twin = self
            .b()
            .friends
            .iter()
            .any(|f| same_name(&f.name, &card.name));
        let r = InRequest {
            id: id.clone(),
            key: n.sender.clone(),
            name: card.name.clone(),
            sent: secs(c) - n.relay_age,
            by_invite: n.proof == Proof::Right,
        };
        let listed = self
            .incoming
            .list
            .iter()
            .any(|o| o.id == r.id && o.key == r.key);
        if !self.incoming.add(r) {
            return c.emit(Effect::NoteDropped(t));
        }
        if !listed {
            c.emit(Effect::Card {
                id: id.clone(),
                text: format!("{} wants to be your friend", card.name),
                warning: twin,
            });
        }
        self.requests_changed(c);
        self.save(c, Some(t));
    }

    fn refresh(&mut self, key: &str, name: &str, server: Option<&str>) {
        if let Some(f) = self.bm().friends.iter_mut().find(|f| f.key == key) {
            if !name.is_empty() {
                f.name = name.to_string();
            }
            // R10: a server replaces the saved one only if that has none, and never moves a friend off the relay.
            if let Some(s) = server
                && f.server.is_none()
                && s.trim_end_matches('/') == RELAY
            {
                f.server = Some(s.to_string());
            }
        }
    }

    fn response(&mut self, c: &mut C, from: From, n: &NoteIn, body: &Body) {
        let now = secs(c);
        let t = n.ticket;
        let (Some(r), Some(yes)) = (&body.request, body.accepted) else {
            return nothing(c, from, t);
        };
        let b = self.bm();
        // R3: an unmatched answer is dropped.
        let Some(i) = b
            .outgoing
            .iter()
            .position(|o| o.answered_by(r, &n.sender, now))
        else {
            return nothing(c, from, t);
        };
        b.outgoing.remove(i);
        let card = body.card.as_ref();
        let name = card.map(|c| c.name.clone()).unwrap_or_default();
        if yes {
            if let Some(f) = b.friends.iter_mut().find(|f| f.key == n.sender) {
                if !name.is_empty() {
                    f.name = name.clone();
                }
            } else {
                b.friends.push(Friend {
                    key: n.sender.clone(),
                    name: name.clone(),
                    inbox: card.map(|c| c.inbox.clone()).unwrap_or_default(),
                    server: card.and_then(|c| c.server.clone()),
                    added_by: Some(r.clone()),
                    ..Friend::default()
                });
            }
            b.offers.retain(|o| o.key != n.sender);
            self.profile_check(c, Some(&n.sender));
        }
        if let Some((_, tname, true, inv)) = self.typed.take_if(|t| t.0 == *r) {
            // C10: within the 25 s the result stands under the field, not as a line.
            c.disarm(TimerKey::RequestTimeout);
            let o = if yes { Outcome::Yes } else { Outcome::No };
            self.typed_out(
                c,
                Effect::Typed {
                    text: if inv {
                        invite_result(&tname, o)
                    } else {
                        long_result(&tname, o)
                    },
                    taken: yes,
                },
            );
        } else if yes {
            line(c, format!("You and {name} are now friends"), Tone::Good);
        } else {
            line(c, format!("{name} declined your request"), Tone::Bad);
        }
        self.save(c, Some(t));
    }

    fn cancel_in(&mut self, c: &mut C, from: From, n: &NoteIn) {
        let t = n.ticket;
        let Some(r) = &n.request_id else {
            return nothing(c, from, t);
        };
        if let Some(gone) = self.incoming.cancel(r, &n.sender) {
            c.emit(Effect::CardDone(gone.id));
            line(
                c,
                format!("{} cancelled the friend request", gone.name),
                Tone::Plain,
            );
            self.requests_changed(c);
            return self.save(c, Some(t));
        }
        if from == From::Friend
            && self.friend(&n.sender).and_then(|f| f.added_by.as_deref()) == Some(r.as_str())
        {
            // R6: removed without `FriendRemoved`, so the conversation stays.
            let name = self.name_of(&n.sender);
            self.drop_friend(c, &n.sender);
            line(
                c,
                format!("{name} cancelled the friend request"),
                Tone::Plain,
            );
            return self.save(c, Some(t));
        }
        nothing(c, from, t);
    }

    fn added(&mut self, c: &mut C, from: From, n: &NoteIn, body: &Body) {
        let t = n.ticket;
        let Some(card) = &body.card else {
            return nothing(c, from, t);
        };
        // R10: the code must name the sender; an untrusted server is ignored.
        if card.key.as_str() != n.sender || !self.trusted(card.server.as_deref()) {
            return nothing(c, from, t);
        }
        if from == From::Friend {
            self.refresh(&n.sender, &card.name, card.server.as_deref());
            return self.save(c, Some(t));
        }
        let b = self.bm();
        let twin = b.friends.iter().any(|f| same_name(&f.name, &card.name));
        b.offers.retain(|o| o.key != n.sender);
        if b.offers.len() >= 32 {
            b.offers.remove(0);
        }
        b.offers.push(Friend {
            key: n.sender.clone(),
            name: card.name.clone(),
            inbox: card.inbox.clone(),
            server: card.server.clone(),
            ..Friend::default()
        });
        let text = format!("{} added you as a friend", card.name);
        if self.can_show {
            c.emit(Effect::Card {
                id: format!("added:{}", n.sender),
                text,
                warning: twin,
            });
        } else {
            line(c, text, Tone::Plain);
        }
        // Handled only after `holm3.json` holds the offer.
        self.save(c, Some(t));
    }

    fn profile(&mut self, c: &mut C, n: &NoteIn, body: &Body) {
        let Some(p) = &body.profile else {
            return c.emit(Effect::NoteDone(n.ticket));
        };
        if let Some(f) = self.bm().friends.iter_mut().find(|f| f.key == n.sender) {
            // F4: name only if not empty; status, colour, picture replaced, null clears.
            if let Some(name) = p.name.as_ref().filter(|s| !s.is_empty()) {
                f.name = name.clone();
            }
            f.status = p.status.clone();
            f.colour = p.colour.clone();
            f.picture = p.picture.clone();
        }
        self.save(c, Some(n.ticket));
        self.profile_check(c, Some(&n.sender));
    }

    /// B1: what this area holds for a friend goes (requests, presence); waiting notes pass D2 and D3 again.
    fn drop_friend(&mut self, c: &mut C, key: &str) {
        let b = self.bm();
        b.friends.retain(|f| f.key != key);
        b.outgoing.retain(|o| o.key != key);
        self.incoming.drop_key(key);
        self.presence.forget(key);
        self.forget_owed(key);
        for t in self.gate.drain(key) {
            if let Some((n, body)) = self.waiting.remove(&t) {
                self.again(c, n, body);
            }
        }
    }

    fn intent(&mut self, c: &mut C, i: Intent) {
        match i {
            Intent::AddCode(text) => self.add_code(c, &text),
            Intent::CardButton { id, button } => self.card_button(c, id, button),
            Intent::Accept(id) => self.answer(c, id, true),
            Intent::Decline(id) => self.answer(c, id, false),
            Intent::Withdraw(id) => {
                let Some(o) = self
                    .bm()
                    .outgoing
                    .iter_mut()
                    .find(|o| o.id == id && o.state == OutState::Sent)
                else {
                    return;
                };
                o.state = OutState::Withdrawing;
                let key = o.key.clone();
                self.send(
                    c,
                    &key,
                    Kind::CancelRequest,
                    Some(id.clone()),
                    None,
                    Post::Withdraw(id),
                );
            }
            Intent::AddBack(key) => {
                let b = self.bm();
                let Some(i) = b.offers.iter().position(|o| o.key == key) else {
                    return;
                };
                let o = b.offers.remove(i);
                let name = o.name.clone();
                if b.friends.iter().any(|f| f.key == key) {
                    line(c, format!("{name} is already your friend"), Tone::Plain);
                } else {
                    b.friends.push(o);
                    line(c, format!("{name} is now a friend"), Tone::Good);
                }
                self.save(c, None);
                self.profile_check(c, Some(&key));
            }
            Intent::Remove(key) => {
                if let Some(f) = self.friend(&key) {
                    let title = format!("Remove {}?", f.name);
                    let text =
                        "This removes the friend and deletes your local conversation history.";
                    self.ask(c, Ask::Remove(key), title, text.into());
                }
            }
            Intent::Block(key) => {
                if key == self.b().own_key {
                    return; // B2: the own key can't be blocked.
                }
                let title = format!("Block {}?", self.any_name(&key));
                let text = "This removes the friend, deletes your local conversation history, and blocks all \
                            future messages, requests, and offers from their key.";
                self.ask(c, Ask::Block(key), title, text.into());
            }
            Intent::Unblock(key) => {
                self.bm().blocked.retain(|(k, _)| *k != key);
                // B4: unblocking clears that person's gate.
                self.gate.clear(&key);
                self.save(c, None);
            }
            Intent::Answer { question, yes } => {
                self.cards.asked.remove(&question);
                match self.questions.remove(&question) {
                    Some(Ask::Remove(k)) if yes => self.remove(c, k),
                    Some(Ask::Block(k)) if yes => self.block(c, k),
                    Some(Ask::Unblock(card, proof)) if yes => {
                        self.intent(c, Intent::Unblock(card.key.as_str().to_owned()));
                        self.send_request(c, *card, proof);
                    }
                    Some(Ask::MakeNew) if yes => self.make_new_confirmed(c),
                    _ => {}
                }
            }
            Intent::CopyCode
            | Intent::CopyInviteMessage
            | Intent::CopyLongCode
            | Intent::RevokeAndRenew
            | Intent::TryAgain
            | Intent::IdentityChoice(_) => self.codes_intent(c, i),
            Intent::PickPicture(_) | Intent::ApplyProfile { .. } | Intent::ActiveNow(_) => {
                self.share_intent(c, i)
            }
            Intent::Wave(key) => {
                let Some(name) = self.friend(&key).map(|f| f.name.clone()) else {
                    return;
                };
                // W1: once per friend in 30 s and 20 an hour, on the monotonic clock.
                match self.waves_sent.try_take(&key, mono_secs(c)) {
                    Err(n) => c.emit(Effect::Line {
                        text: format!("You just waved at {name} / again in {n} s"),
                        tone: Tone::Plain,
                        tool: true,
                    }),
                    Ok(()) => self.send(
                        c,
                        &key,
                        Kind::Wave,
                        None,
                        None,
                        Post::Wave(key.clone(), name),
                    ),
                }
            }
        }
    }

    /// C5 and C10. shortcut: the server check is S2's `trusted`, stricter than 6.4 (which lives in `holm-net`, not
    /// reachable from the core); move to 6.4 when `check_server` is in `holm-base` as the doc places it.
    fn add_code(&mut self, c: &mut C, text: &str) {
        if self.typed.is_some() || self.codes.attempt.is_some() {
            return; // C5: no second add while one runs.
        }
        let b = self.b();
        let kind = typed(
            text,
            &b.own_key,
            &b.invites.iter().map(|i| i.code.clone()).collect::<Vec<_>>(),
            &|s| self.trusted(Some(s)),
            &|k| b.blocked.iter().any(|(x, _)| x == k),
            &|k| b.friends.iter().any(|f| f.key == k),
        );
        if let Some(text) = kind.line() {
            return self.typed_out(c, Effect::Typed { text, taken: false });
        }
        // C6 invite codes: `docs/findings-pkg-2-3.md`.
        match kind {
            Typed::Long(card) => self.send_request(c, card, None),
            Typed::Invite(code) => self.use_code(c, code),
            Typed::Blocked(card) => {
                // B4 (*text wanted*): nothing is sent before *Unblock*.
                let title = format!("{} is blocked. Unblock and send a request?", card.name);
                self.ask(c, Ask::Unblock(Box::new(card), None), title, String::new());
            }
            _ => {}
        }
    }

    /// R1: the entry is saved before the note is handed on; the same person's open entry keeps its id.
    fn send_request(&mut self, c: &mut C, card: FriendCard, proof: Option<String>) {
        let now = secs(c);
        let key = card.key.as_str().to_owned();
        let fresh_id: String = c.seed.0[..16].iter().map(|b| format!("{b:02x}")).collect();
        let b = self.bm();
        let (id, new) = match b
            .outgoing
            .iter_mut()
            .find(|o| o.key == key && o.state != OutState::Withdrawing)
        {
            Some(o) => {
                o.sent = now;
                (o.id.clone(), false)
            }
            None => {
                b.outgoing.push(OutRequest {
                    id: fresh_id.clone(),
                    key: key.clone(),
                    sent: now,
                    by_invite: proof.is_some(),
                    state: OutState::Posting,
                });
                (fresh_id, true)
            }
        };
        self.save(c, None);
        let name = card.name.clone();
        self.typed = Some((id.clone(), name.clone(), false, proof.is_some()));
        let post = c.next_op();
        self.posts.insert(
            post,
            Post::Request {
                id: id.clone(),
                name,
                new,
            },
        );
        self.out(
            c,
            Effect::SendNote {
                post,
                to: key,
                kind: Kind::Request,
                request: Some(id),
                accepted: None,
                card: Some(Box::new(card)),
                proof,
                profile: None,
                activity: None,
                count: None,
                hello: false,
            },
        );
    }

    fn ask(&mut self, c: &mut C, a: Ask, title: String, text: String) {
        self.next_question += 1;
        let id = self.next_question;
        self.questions.insert(id, a);
        self.cards.asked.insert(id, (title.clone(), text.clone()));
        c.emit(Effect::Question { id, title, text });
    }

    fn answer(&mut self, c: &mut C, id: String, yes: bool) {
        let Some(key) = self
            .incoming
            .list
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.key.clone())
        else {
            return;
        };
        // T2 `Answering`: a second answer is ignored.
        if self
            .posts
            .values()
            .any(|p| matches!(p, Post::Answer { id: i, .. } if *i == id))
        {
            return;
        }
        self.send(
            c,
            &key,
            Kind::Response,
            Some(id.clone()),
            Some(yes),
            Post::Answer { id, yes },
        );
    }

    fn remove(&mut self, c: &mut C, key: String) {
        let name = self.name_of(&key);
        self.drop_friend(c, &key);
        c.emit(Effect::FriendRemoved {
            key: key.clone(),
            by_me: true,
            name: name.clone(),
        });
        self.save(c, None);
        self.send(c, &key, Kind::Removed, None, None, Post::Removed(name));
    }

    /// A friend's or a requester's name.
    fn any_name(&self, key: &str) -> String {
        self.friend(key)
            .map(|f| f.name.clone())
            .or_else(|| {
                self.incoming
                    .list
                    .iter()
                    .find(|r| r.key == key)
                    .map(|r| r.name.clone())
            })
            .unwrap_or_default()
    }

    fn block(&mut self, c: &mut C, key: String) {
        let name = self.any_name(&key);
        for r in self.incoming.list.iter().filter(|r| r.key == key) {
            c.emit(Effect::CardDone(r.id.clone()));
        }
        self.drop_friend(c, &key);
        let b = self.bm();
        b.offers.retain(|o| o.key != key);
        if !b.blocked.iter().any(|(k, _)| *k == key) {
            b.blocked.push((key.clone(), name));
        }
        c.emit(Effect::FriendBlocked(key));
        self.requests_changed(c);
        self.save(c, None);
    }

    fn post_answer(&mut self, c: &mut C, post: OpId, answer: Posted) {
        if let Some(Post::Invite { .. }) = self.posts.get(&post) {
            let Some(Post::Invite { code, expires }) = self.posts.remove(&post) else {
                return;
            };
            return self.invite_posted(c, code, expires, answer);
        }
        if matches!(answer, Posted::Later(_)) {
            return; // P1: `Later` is no failure; the note is posted again at `at`.
        }
        let Some(p) = self.posts.remove(&post) else {
            return;
        };
        let ok = answer == Posted::Posted;
        match p {
            Post::Owed { key, what, hash } => self.owed_answer(c, key, what, hash, ok),
            Post::Answer { id, yes } => {
                // R5: an answer whose entry is gone when the answer comes does nothing.
                let Some(i) = self.incoming.list.iter().position(|r| r.id == id) else {
                    return;
                };
                if !ok {
                    return line(c, "Couldn't answer friend request".into(), Tone::Bad);
                }
                let r = self.incoming.list.remove(i);
                c.emit(Effect::CardDone(id.clone()));
                if yes {
                    let b = self.bm();
                    b.offers.retain(|o| o.key != r.key);
                    if !b.friends.iter().any(|f| f.key == r.key) {
                        b.friends.push(Friend {
                            key: r.key.clone(),
                            name: r.name.clone(),
                            added_by: Some(id),
                            ..Friend::default()
                        });
                    }
                    line(c, format!("You and {} are now friends", r.name), Tone::Good);
                    self.profile_check(c, Some(&r.key));
                } else {
                    line(c, format!("Declined {}'s request", r.name), Tone::Plain);
                }
                self.requests_changed(c);
                self.save(c, None);
            }
            Post::Withdraw(id) => {
                let b = self.bm();
                let i = b.outgoing.iter().position(|o| o.id == id);
                if !ok {
                    if let Some(i) = i {
                        b.outgoing[i].state = OutState::Sent;
                    }
                    return line(c, "Couldn't withdraw the request".into(), Tone::Bad);
                }
                if let Some(i) = i {
                    b.outgoing.remove(i);
                }
                // R6: a friend made by a "yes" to this request goes too, without a line or `FriendRemoved`.
                let made = b
                    .friends
                    .iter()
                    .find(|f| f.added_by.as_deref() == Some(id.as_str()));
                if let Some(k) = made.map(|f| f.key.clone()) {
                    self.drop_friend(c, &k);
                }
                self.save(c, None);
            }
            Post::Removed(name) if !ok => {
                let (title, text) = (
                    format!("Couldn't notify {name}."),
                    "They may still have you as a friend.".to_string(),
                );
                self.cards.asked.insert(0, (title.clone(), text.clone()));
                c.emit(Effect::Question { id: 0, title, text })
            }
            Post::Wave(key, name) => {
                let text = if ok {
                    format!("You waved at {name}")
                } else {
                    self.waves_sent.give_back(&key);
                    format!("Couldn't deliver the wave to {name}")
                };
                let tone = if ok { Tone::Good } else { Tone::Bad };
                c.emit(Effect::Line {
                    text,
                    tone,
                    tool: true,
                });
            }
            Post::Request { id, name, new } => {
                let b = self.bm();
                if ok {
                    if let Some(o) = b.outgoing.iter_mut().find(|o| o.id == id) {
                        o.state = OutState::Sent;
                    }
                    if self.cancel_posted(c, &id) {
                        return;
                    }
                    if let Some(t) = self.typed.as_mut().filter(|t| t.0 == id) {
                        t.2 = true;
                        // C10: 25 s under the field; N3: up to 2 min on a card.
                        let wait = if self.cards.asking().is_some() {
                            120
                        } else {
                            25
                        };
                        c.arm(TimerKey::RequestTimeout, at_secs(c, secs(c) + wait));
                    }
                } else {
                    if new {
                        b.outgoing.retain(|o| o.id != id);
                        self.save(c, None);
                    }
                    self.typed = None;
                    // shortcut: the reason words of *Reasons* (after S8) are not built; one general reason.
                    self.typed_out(c, Effect::Typed {
                        text: format!("Couldn't send the request to {name}. Check your connection and try again."),
                        taken: false,
                    });
                }
            }
            Post::Removed(_) | Post::Plain | Post::Invite { .. } => {}
        }
    }

    fn timer(&mut self, c: &mut C, k: TimerKey) {
        let now = secs(c);
        match k {
            TimerKey::PresenceEnd => {
                for key in self.presence.expire(now) {
                    self.share.theirs.remove(&key);
                    c.emit(Effect::FriendOffline(key));
                }
                if let Some(t) = self.presence.next_end() {
                    c.arm(TimerKey::PresenceEnd, at_secs(c, t));
                }
            }
            TimerKey::GateRelease => self.gate_release(c),
            TimerKey::Paced => self.paced_due(c),
            TimerKey::CardAgain => self.card_again(c),
            TimerKey::AskDue
            | TimerKey::WaitAsk
            | TimerKey::OwedAsk
            | TimerKey::PingRound
            | TimerKey::ActiveRound => self.share_timer(c, k),
            TimerKey::IdentityRetry
            | TimerKey::InviteRenew
            | TimerKey::CardLookupAgain
            | TimerKey::FeedbackBack
            | TimerKey::Repost => self.codes_timer(c, k),
            TimerKey::ExpireLists => {
                if self.loaded.is_some() {
                    self.expire_lists(c);
                }
            }
            TimerKey::DeviceEnd => {
                for id in self.devices.expire(now) {
                    c.emit(Effect::DeviceGone(id));
                }
            }
            TimerKey::RequestTimeout => {
                if let Some((_, name, true, inv)) = self.typed.take() {
                    let o = Outcome::Waiting;
                    self.typed_out(
                        c,
                        Effect::Typed {
                            text: if inv {
                                invite_result(&name, o)
                            } else {
                                long_result(&name, o)
                            },
                            taken: true,
                        },
                    );
                }
            }
        }
    }

    /// R8: incoming requests older than 2 days and own entries older than 11 days go.
    fn expire_lists(&mut self, c: &mut C) {
        let now = secs(c);
        let gone = self.incoming.expire(now);
        let b = self.bm();
        let before = b.outgoing.len();
        b.outgoing.retain(|o| o.kept(now));
        let changed = !gone.is_empty() || before != b.outgoing.len();
        for id in gone {
            c.emit(Effect::CardDone(id));
        }
        if changed {
            self.requests_changed(c);
            self.save(c, None);
        }
    }
}

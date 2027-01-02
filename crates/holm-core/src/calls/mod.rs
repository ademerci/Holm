//! Area `calls` (`docs/design/streams-and-calls.md`): the Desk of the one Holm call (steps P, M, C, R.6 to R.9,
//! S.8 and the state table *Call*) and, in `stream.rs`, of streams (H, V, R.1 to R.5 and their four tables). Facts of other areas that the core fact table does not carry yet arrive as events and
//! leave as `Effect::Fact`, as other areas do until their owners are built.

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent};
use crate::facts::Fact;
use crate::scheduler::Due;
use holm_base::msg::{Mono, Wall};
use holm_social::calls::{
    Activity, AutoAnswer, CallAsk, Refusal, Seen, auto_call_answer, check_call, duration_text,
    keep_own_call, note_dropped, wait_text,
};
use holm_social::pacing::{Pace, SendClass};
use std::collections::{BTreeSet, VecDeque};

mod stream;
#[cfg(test)]
mod tests;

/// A friend: public key (91 bytes, formats-identity 3) and shown name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Friend {
    pub key: Vec<u8>,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAnswer {
    Accepted,
    Busy,
    NoAnswer,
    Declined,
    HungUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    RelayReached,
    Met,
    Answer(CallAnswer),
    AcceptSent,
    /// Streamer: the viewer's first message was Watch.
    Watching {
        paced: bool,
    },
    /// Streamer: the first message was not Watch (X23).
    NotNow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEnd {
    Clean,
    Lost,
    /// `Lost` with `UnexpectedEof` or `ConnectionReset`: the other side closed without End.
    Closed,
    Refused,
    Dropped,
    NobodyCame {
        reached_relay: bool,
    },
    AddressRefused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostAnswer {
    Posted,
    /// `Later { at, status }`: `at` in wall ms; a `status` is the relay's error code.
    Later {
        at: i64,
        status: Option<u16>,
    },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Device {
    Microphone,
    Speakers,
    Camera,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAnswer {
    Opened,
    Blocked,
    Missing,
    InUse,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    StreamOffer,
    Call,
    CallWait,
    CallInfo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    // Intents.
    CallFriend(Friend),
    HangUp,
    ToggleMic,
    ToggleCamera,
    /// An opened `video-call` note (relay R6 or friends G2); `ticket` is answered with `Done` at once.
    CallNote {
        from: Friend,
        age_s: i64,
        secret: Vec<u8>,
        ticket: u64,
    },
    PostAnswer {
        post: OpId,
        answer: PostAnswer,
    },
    LinkPhase {
        op: OpId,
        phase: Phase,
    },
    LinkEnded {
        op: OpId,
        end: LinkEnd,
    },
    PeerState {
        op: OpId,
        camera: bool,
        mic: bool,
    },
    CallDevice(OpId, Device, DeviceAnswer),
    CardShown {
        kind: CardKind,
        id: u32,
        sound: bool,
    },
    CardRefused {
        kind: CardKind,
        id: u32,
    },
    CardAnswered {
        kind: CardKind,
        id: u32,
        button: u8,
    },
    CardDismissed {
        kind: CardKind,
        id: u32,
    },
    DeclineGranted(bool),
    // Facts and settings of other areas, as events until the fact table carries them.
    FriendRemoved(Vec<u8>),
    FriendBlocked(Vec<u8>),
    IdentityChanged,
    /// The own public key and whether an identity handle is held.
    Identity {
        key: Vec<u8>,
        held: bool,
    },
    PermitOpen(bool),
    Beam(bool),
    Busy(bool),
    UpdateInstalling(bool),
    QuietHours(bool),
    /// `Capability(CallSound)` and `Capability(Camera)`: true when `Missing`.
    Missing {
        sound: bool,
        camera: bool,
    },
    // Streams (`stream.rs`).
    StreamTo(Friend),
    StopStreaming,
    StopWatching(u32),
    ToggleFullScreen(u32),
    BadgeMeasured {
        window: u32,
        width: u32,
        height: u32,
    },
    /// An opened `stream` note; `ticket` is answered with `Done` at once.
    StreamNote {
        from: Friend,
        age_s: i64,
        secret: Vec<u8>,
        ticket: u64,
    },
    Ack {
        op: OpId,
        rtt_ms: u32,
    },
    Picture {
        op: OpId,
        width: u32,
        height: u32,
    },
    CaptureFailed {
        op: OpId,
        kind: CaptureFail,
    },
    /// Desktop device px, `[x, y, width, height]`.
    BlackRects(Vec<[i32; 4]>),
    NotchScreen(u32),
    NotchAnchor {
        cx: i32,
        top: i32,
        /// The scaling in percent (100 is 1.0).
        scale_pct: u32,
    },
    ScreenShare(Share),
    ShareActivity(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureFail {
    Skipped,
    NoScreen,
    TooLarge,
}

/// The capability `ScreenShare`: `Wayland` is `Limited("X11 windows only")` (H.4); any other limit is `Missing` (G.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Share {
    #[default]
    Available,
    Wayland,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Badge,
    Viewer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Caller,
    Callee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Call(Role),
    /// One try, meet, send the Decline with this reason byte, shut (C.6).
    AutoNo(u8),
    /// The same for a stream invitation: one try, meet, send Not now, shut.
    AutoNotNow,
    Viewer,
    Watch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Send {
    /// `None` is Accept, `Some(reason)` Decline.
    Answer(Option<u8>),
    State {
        camera: bool,
        mic: bool,
    },
    End,
    Watch,
    NotNow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub kind: CardKind,
    pub id: u32,
    pub title: String,
    pub line: String,
    pub buttons: Vec<&'static str>,
    pub hide_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CallView {
    pub name: String,
    pub friend_muted: bool,
    pub friend_camera: bool,
    /// The duration, or "Reconnecting (n/3)…".
    pub time: String,
    pub ended: Option<String>,
    pub connected: bool,
    pub mic_on: bool,
    pub camera_on: bool,
    pub lines: Vec<String>,
}

/// One viewer window of `StreamView`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchView {
    pub window: u32,
    pub title: String,
    pub fps: String,
    /// The text over the picture, empty while pictures show.
    pub text: String,
    /// Opacity of the last picture in percent.
    pub opacity: u8,
    pub full_screen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StreamView {
    /// Text and tooltip of the badge (H.7), or none.
    pub badge: Option<(String, String)>,
    pub windows: Vec<WatchView>,
}

/// Facts this area raises that the core fact table does not carry yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallFact {
    IdentityNeed,
    CallHeard(Vec<u8>),
    SendFailed(Vec<u8>),
    OfferDeclined(Vec<u8>),
    TakeDecline,
    ReturnDecline,
    AcceptClicked,
    CallStarted,
    CallEnded,
    CallsBusy(bool),
    CallsRunning(bool),
    /// `pacing::no` changed the pace record: `Save(Holm3)`.
    SaveHolm3,
    ShareStarted,
    ShareEnded,
    WentLive,
    StreamedMinutes(u64),
    FirstPictureWatched,
    Activity(Activity),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A `video-call` note, or a `stream` note when `stream`.
    SendNote {
        post: OpId,
        to: Vec<u8>,
        secret: [u8; 16],
        stream: bool,
    },
    Done(u64),
    Start {
        op: OpId,
        link: Link,
        secret: [u8; 16],
        attempt: u32,
        wait_ms: u64,
        number: u32,
    },
    Send {
        op: OpId,
        what: Send,
    },
    OpenCallDevices(OpId, Vec<Device>, u32),
    CloseCallDevices(Vec<Device>),
    DropCallQueues(u32),
    CreateCallWindow(u32),
    DestroyWindow(u32),
    CallView(CallView),
    Chime,
    Card(Card),
    CardDone(CardKind, u32),
    /// A pop-out: `call` is the `CallEnded` kind, else `Status`.
    Popout {
        call: bool,
        text: String,
        ms: u64,
    },
    Fact(CallFact),
    CaptureStart {
        op: OpId,
        screen: u32,
    },
    CaptureMask(Vec<[i32; 4]>),
    CaptureQuality(i32),
    CaptureStop(OpId),
    CreateWindow(u32, WindowKind),
    /// `[x, y, width, height]` in desktop device px.
    Place(u32, [i32; 4]),
    Show(u32),
    SetFullscreen(u32, bool),
    StreamView(StreamView),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    AskEnd,
    Repost,
    Ring,
    RingEnd,
    AnswerEnd,
    BusyHold,
    Devices,
    CloseWindow(u32),
    Second,
    StreamAskEnd,
    StreamRepost,
    InviteEnd,
    /// R.3: the next attempt of the viewer with this id after the 1 s pause.
    ViewerRetry(u32),
    /// R.2: the next attempt of the watch window after the 1 s pause.
    WatchRetry(u32),
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {
            Event::PostAnswer { post, .. } => Some(Answer {
                op: post,
                last: true,
            }),
            Event::LinkEnded { op, .. } => Some(Answer { op, last: true }),
            Event::LinkPhase { op, .. }
            | Event::PeerState { op, .. }
            | Event::Ack { op, .. }
            | Event::Picture { op, .. }
            | Event::CaptureFailed { op, .. }
            | Event::CallDevice(op, ..) => Some(Answer { op, last: false }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        match self {
            Event::CallNote { ticket, .. } | Event::StreamNote { ticket, .. } => {
                Some(Effect::Done(*ticket))
            }
            _ => None,
        }
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {
            Effect::SendNote { post, .. } => Some(post),
            Effect::Start { op, .. }
            | Effect::OpenCallDevices(op, ..)
            | Effect::CaptureStart { op, .. } => Some(op),
            _ => None,
        }
    }
}

/// The states of the table *Call*; `None` is no call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    Calling,
    RingingOut,
    RingingIn,
    Accepting,
    BusyHold,
    InCall,
    Reconnecting,
}

#[derive(Debug)]
struct Held {
    secret: [u8; 16],
    op: OpId,
}

#[derive(Debug)]
struct Call {
    number: u32,
    friend: Friend,
    role: Role,
    secret: [u8; 16],
    op: Option<OpId>,
    post: Option<OpId>,
    state: St,
    attempt: u32,
    tries_left: u32,
    clicked: Mono,
    card: Option<(CardKind, u32)>,
    shown: bool,
    mic_on: bool,
    camera_on: bool,
    friend_mic: bool,
    friend_camera: bool,
    audio_op: Option<OpId>,
    camera_op: Option<OpId>,
    answered: BTreeSet<Device>,
    state_sent: bool,
    problems: Vec<String>,
    window: Option<u32>,
    started: Option<Mono>,
    held: Option<Held>,
}

/// One "no" waiting for `DeclineGranted` (C.6).
#[derive(Debug)]
enum No {
    Auto { secret: [u8; 16], link: Link },
    Op { op: OpId, what: Send },
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

#[derive(Debug)]
pub struct State {
    permit: bool,
    identity: bool,
    own_key: Vec<u8>,
    beam: bool,
    busy: bool,
    update: bool,
    quiet: bool,
    sound_missing: bool,
    camera_missing: bool,
    call: Option<Call>,
    pub(crate) s: stream::Streams,
    next_number: u32,
    next_id: u32,
    seen: Seen,
    noes: VecDeque<No>,
    /// Links that hold a granted decline place: `ReturnDecline` on their end.
    places: BTreeSet<OpId>,
    guard_until: Mono,
    flags: (bool, bool),
    /// shortcut: the pace record belongs to `relay.md` P2; kept here until the relay area shares it.
    pace: Pace,
}

impl Default for State {
    fn default() -> Self {
        Self {
            permit: false,
            identity: false,
            own_key: Vec::new(),
            beam: true,
            busy: false,
            update: false,
            quiet: false,
            sound_missing: false,
            camera_missing: false,
            call: None,
            s: stream::Streams::default(),
            next_number: 1,
            next_id: 1,
            seen: Seen::default(),
            noes: VecDeque::new(),
            places: BTreeSet::new(),
            guard_until: Mono(0),
            flags: (false, false),
            pace: Pace::default(),
        }
    }
}

const S: u64 = 1000;
const R02: &str = "Error HM-R02 · offline, Holm closed, or the call didn't reach them";

fn after(c: &C, ms: u64) -> Due {
    Due::mono(Mono(c.now.mono.0 + ms), 0)
}

fn popout(c: &mut C, call: bool, text: String, ms: u64) {
    c.emit(Effect::Popout { call, text, ms });
}

fn send(c: &mut C, op: OpId, what: Send) {
    c.emit(Effect::Send { op, what });
}

/// Sends End on a link and makes its later events late.
fn end_link(c: &mut C, op: Option<OpId>) {
    if let Some(op) = op {
        send(c, op, Send::End);
        c.forget(op);
    }
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.timer(c, k),
            Input::Fact(Fact::PermitOpen) => self.permit = true,
            Input::System(SystemEvent::Ending { .. }) => {
                self.stop_all(c, true);
                self.streams_ending(c);
            }
            Input::System(SystemEvent::WorkerDied { ops, .. }) => {
                let k = self.call.as_ref();
                let mine = k.map_or(Vec::new(), |k| {
                    [k.op, k.audio_op, k.camera_op]
                        .into_iter()
                        .flatten()
                        .collect()
                });
                if mine.iter().any(|op| ops.contains(op)) {
                    self.end(c, Some("The call stopped because of an error".into()));
                }
            }
            _ => {}
        }
        self.publish_flags(c);
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    fn new_number(&mut self) -> u32 {
        self.next_number += 1;
        self.next_number - 1
    }

    fn name(&self) -> String {
        self.call
            .as_ref()
            .map(|k| k.friend.name.clone())
            .unwrap_or_default()
    }

    /// `CallsBusy` before the answer, `CallsRunning` while a call exists (*Inputs and outputs*).
    fn publish_flags(&mut self, c: &mut C) {
        let st = self.call.as_ref().map(|k| k.state);
        let busy = matches!(
            st,
            Some(St::Calling | St::RingingOut | St::RingingIn | St::Accepting | St::BusyHold)
        );
        let busy = busy || self.s.asking.is_some() || self.s.invite.is_some();
        let running = st.is_some() || self.s.host.is_some() || self.s.asking.is_some();
        if busy != self.flags.0 {
            c.emit(Effect::Fact(CallFact::CallsBusy(busy)));
        }
        if running != self.flags.1 {
            c.emit(Effect::Fact(CallFact::CallsRunning(running)));
        }
        self.flags = (busy, running);
    }

    fn event(&mut self, c: &mut C, e: Event) {
        let Some(e) = self.stream_event(c, e) else {
            return;
        };
        match e {
            Event::CallFriend(f) => self.call_friend(c, f),
            Event::HangUp => self.cancel_or_hang_up(c),
            Event::ToggleMic => {
                if let Some(k) = self.call.as_mut().filter(|k| k.started.is_some()) {
                    k.mic_on = !k.mic_on;
                    self.send_state(c);
                    self.view(c, None);
                }
            }
            Event::ToggleCamera => self.toggle_camera(c),
            Event::CallNote {
                from,
                age_s,
                secret,
                ticket,
            } => self.note(c, from, age_s, secret, ticket),
            Event::PostAnswer { post, answer } => self.post_answer(c, post, answer),
            Event::LinkPhase { op, phase } => self.phase(c, op, phase),
            Event::LinkEnded { op, end } => self.link_ended(c, op, end),
            Event::PeerState { op, camera, mic } => {
                if let Some(k) = self.call.as_mut().filter(|k| k.op == Some(op)) {
                    k.friend_camera = camera;
                    k.friend_mic = mic;
                    self.view(c, None);
                }
            }
            Event::CallDevice(op, d, a) => self.device(c, op, d, a),
            Event::CardShown {
                kind: CardKind::Call,
                id,
                sound,
            } => self.ring_shown(c, id, sound),
            Event::CardRefused {
                kind: CardKind::Call,
                id,
            } if self.ringing_card(id) => self.decline_ringing(c, 0x02, false),
            Event::CardDismissed {
                kind: CardKind::Call,
                id,
            } if self.ringing_card(id) => {
                let name = self.name();
                c.emit(Effect::Card(ring_card(id, &name)));
            }
            Event::CardAnswered { kind, id, button } => self.card_answered(c, kind, id, button),
            Event::DeclineGranted(ok) => self.granted(c, ok),
            Event::FriendRemoved(key) | Event::FriendBlocked(key) => {
                if self.call.as_ref().is_some_and(|k| k.friend.key == key) {
                    self.friend_gone(c);
                }
                self.streams_friend_gone(c, Some(&key));
            }
            Event::IdentityChanged => {
                if self.call.is_some() {
                    self.friend_gone(c);
                }
                self.streams_friend_gone(c, None);
            }
            Event::Identity { key, held } => {
                self.own_key = key;
                self.identity = held;
            }
            Event::PermitOpen(p) => self.permit = p,
            Event::Beam(on) => {
                self.beam = on;
                if !on {
                    self.stop_all(c, false);
                    self.streams_off(c, false);
                }
            }
            Event::Busy(b) => self.busy = b,
            Event::UpdateInstalling(u) => {
                self.update = u;
                if u {
                    self.stop_all(c, false);
                    self.streams_off(c, true);
                }
            }
            Event::QuietHours(q) => self.quiet = q,
            Event::Missing { sound, camera } => {
                self.sound_missing = sound;
                self.camera_missing = camera;
            }
            _ => {}
        }
    }

    fn ringing_card(&self, id: u32) -> bool {
        self.call
            .as_ref()
            .is_some_and(|k| k.state == St::RingingIn && k.card == Some((CardKind::Call, id)))
    }

    // ---- P.1, C.1 to C.4: calling out ----

    fn call_friend(&mut self, c: &mut C, f: Friend) {
        let ask = CallAsk {
            permit_open: self.permit,
            identity: self.identity,
            beam_on: self.beam,
            call_exists: self.call.is_some(),
            busy: self.busy,
            own_invitation_waits: self.s.asking.is_some(),
            update_installs: self.update,
        };
        if let Err(r) = check_call(&ask) {
            if r == Refusal::NeedIdentity {
                c.emit(Effect::Fact(CallFact::IdentityNeed));
            }
            if let Some(t) = r.text(false, &f.name) {
                popout(c, false, t, 4 * S);
            }
            return;
        }
        let key = hex(&f.key);
        let now_s = c.now.wall.0.div_euclid(1000);
        let at_s = self.pace.at(&key, SendClass::Offer, now_s);
        if at_s > now_s {
            let t = wait_text(false, &f.name, c.now.wall.0, at_s * 1000);
            popout(c, false, t, 4 * S);
            return;
        }
        self.pace.sent(&key, SendClass::Offer, now_s);
        let secret: [u8; 16] = c.seed.0[..16].try_into().expect("32-byte seed");
        let post = c.next_op();
        c.emit(Effect::SendNote {
            post,
            to: f.key.clone(),
            secret,
            stream: false,
        });
        let id = self.id();
        let number = self.new_number();
        c.emit(Effect::Card(wait_card(
            id,
            format!("Calling {}…", f.name),
            "Sending the call",
            "Cancel",
        )));
        c.arm(TimerKey::AskEnd, after(c, 70 * S));
        let mut k = Call::new(number, f, Role::Caller, secret, St::Calling, c.now.mono);
        k.card = Some((CardKind::CallWait, id));
        k.post = Some(post);
        self.call = Some(k);
    }

    fn post_answer(&mut self, c: &mut C, post: OpId, answer: PostAnswer) {
        let Some(k) = self.call.as_mut().filter(|k| k.post == Some(post)) else {
            return;
        };
        k.post = None;
        let since = c.now.mono.0 - k.clicked.0;
        match answer {
            PostAnswer::Posted => {
                let op = c.next_op();
                k.op = Some(op);
                c.emit(Effect::Start {
                    op,
                    link: Link::Call(Role::Caller),
                    secret: k.secret,
                    attempt: 0,
                    wait_ms: (60 * S).min((69 * S).saturating_sub(since)),
                    number: k.number,
                });
                let (_, id) = k.card.expect("calling card");
                let t = format!("Calling {}…", k.friend.name);
                c.emit(Effect::Card(wait_card(
                    id,
                    t,
                    "Their notch rings once the call reaches it",
                    "Cancel",
                )));
            }
            PostAnswer::Later { at, status: None } => {
                if since + ((at - c.now.wall.0).max(0) as u64) < 70 * S {
                    c.arm(TimerKey::Repost, Due::wall(Wall(at), 0));
                }
            }
            PostAnswer::Later {
                status: Some(code), ..
            } => {
                c.emit(Effect::Fact(CallFact::SendFailed(k.friend.key.clone())));
                self.fail(c, &format!("Error HM-R{code:02}"));
            }
            PostAnswer::Failed => {
                c.emit(Effect::Fact(CallFact::SendFailed(k.friend.key.clone())));
                self.fail(c, "Error HM-R01");
            }
        }
    }

    /// M.2 and C.2: "Couldn't call {name}" with its line, 10 s.
    fn fail(&mut self, c: &mut C, line: &str) {
        let title = format!("Couldn't call {}", self.name());
        self.close_attempt(c, Some((title, line.to_string(), 10 * S)));
    }

    /// Ends a call before its answer: its link and post are dropped, the card becomes the result or goes.
    fn close_attempt(&mut self, c: &mut C, result: Option<(String, String, u64)>) {
        let Some(k) = self.call.take() else {
            return;
        };
        for op in [k.op, k.post].into_iter().flatten() {
            c.cancel(op);
        }
        for t in [
            TimerKey::AskEnd,
            TimerKey::Repost,
            TimerKey::AnswerEnd,
            TimerKey::BusyHold,
            TimerKey::Ring,
            TimerKey::RingEnd,
        ] {
            c.disarm(t);
        }
        if let Some((kind, id)) = k.card {
            c.emit(Effect::CardDone(kind, id));
        }
        if let Some((title, line, ms)) = result {
            let id = self.id();
            c.emit(Effect::Card(Card {
                kind: CardKind::CallInfo,
                id,
                title,
                line,
                buttons: Vec::new(),
                hide_ms: Some(ms),
            }));
        }
        c.emit(Effect::DropCallQueues(k.number));
        if let Some(h) = k.held {
            self.accept_held(c, k.friend, h);
        }
    }

    /// P.3: `pacing::no` on "declined" and "didn't answer".
    fn paced_no(&mut self, c: &mut C, key: &[u8]) {
        let now_s = c.now.wall.0.div_euclid(1000);
        self.pace.no(&hex(key), now_s);
        c.emit(Effect::Fact(CallFact::SaveHolm3));
    }

    fn didnt_answer(&mut self, c: &mut C, line: &str, ms: u64) {
        let Some(key) = self.call.as_ref().map(|k| k.friend.key.clone()) else {
            return;
        };
        self.paced_no(c, &key);
        let title = format!("{} didn't answer", self.name());
        self.close_attempt(c, Some((title, line.into(), ms)));
    }

    fn phase(&mut self, c: &mut C, op: OpId, phase: Phase) {
        let Some(k) = self.call.as_mut().filter(|k| k.op == Some(op)) else {
            return;
        };
        match (k.state, phase) {
            (St::Calling, Phase::Met) => {
                k.state = St::RingingOut;
                let (_, id) = k.card.expect("calling card");
                let t = format!("Ringing {}…", k.friend.name);
                c.emit(Effect::Card(wait_card(
                    id,
                    t,
                    "Waiting for them to answer",
                    "Hang up",
                )));
                c.disarm(TimerKey::AskEnd);
                c.arm(TimerKey::AnswerEnd, after(c, 60 * S));
            }
            (St::RingingOut, Phase::Answer(a)) => self.answer(c, op, a),
            (St::Accepting, Phase::AcceptSent) => self.in_call(c),
            (St::Reconnecting, Phase::Met) => {
                // R.7: paired is a success; R.9: State first.
                k.state = St::InCall;
                k.tries_left = 3;
                k.state_sent = false;
                self.send_state(c);
                self.view(c, None);
            }
            _ => {}
        }
    }

    /// C.2 and C.9: the answer read by the caller's link.
    fn answer(&mut self, c: &mut C, op: OpId, a: CallAnswer) {
        c.disarm(TimerKey::AnswerEnd);
        let k = self.call.as_mut().expect("call");
        if a == CallAnswer::Accepted {
            if let Some(h) = k.held.take() {
                send(c, h.op, Send::Answer(Some(0x01)));
            }
            if let Some((kind, id)) = k.card.take() {
                c.emit(Effect::CardDone(kind, id));
            }
            self.in_call(c);
            return;
        }
        // An answer that is not Accept: later events of the link are late.
        c.forget(op);
        k.op = None;
        let key = k.friend.key.clone();
        let held = k.held.is_some();
        match a {
            CallAnswer::Busy if held => self.close_attempt(c, None),
            CallAnswer::Busy => {
                k.state = St::BusyHold;
                c.arm(TimerKey::BusyHold, after(c, 3 * S));
            }
            _ if held => {
                self.paced_no(c, &key);
                self.close_attempt(c, None);
            }
            CallAnswer::Declined => {
                self.paced_no(c, &key);
                let t = format!("{} declined the call", self.name());
                self.close_attempt(c, Some((t, String::new(), 5 * S)));
            }
            _ => self.didnt_answer(c, "", 5 * S),
        }
    }

    // ---- P.2, C.5, C.6, C.9: calls coming in ----

    fn note(&mut self, c: &mut C, from: Friend, age_s: i64, secret: Vec<u8>, ticket: u64) {
        c.emit(Effect::Done(ticket));
        c.emit(Effect::Fact(CallFact::CallHeard(from.key.clone())));
        if note_dropped(true, age_s, &secret, &mut self.seen, c.now.mono.0) {
            return;
        }
        let secret: [u8; 16] = secret.try_into().expect("checked by note_dropped");
        let same = self
            .call
            .as_ref()
            .filter(|k| k.friend.key == from.key && k.held.is_none())
            .map(|k| k.state);
        match same {
            Some(St::BusyHold) => {
                // C.9: their note after their busy answer is accepted at once; P.3 counts the busy as a no.
                let old = self.call.take().expect("call");
                c.disarm(TimerKey::BusyHold);
                if let Some((kind, id)) = old.card {
                    c.emit(Effect::CardDone(kind, id));
                }
                c.emit(Effect::DropCallQueues(old.number));
                self.paced_no(c, &from.key);
                let op = self.callee_link(c, secret, 0);
                self.accept_held(c, from, Held { secret, op });
                return;
            }
            Some(St::Calling | St::RingingOut) => {
                let number = self.call.as_ref().map_or(0, |k| k.number);
                let op = self.callee_link(c, secret, number);
                let keep = keep_own_call(&self.own_key, &from.key);
                let k = self.call.as_mut().expect("call");
                k.held = Some(Held { secret, op });
                if !keep {
                    // This side gives up its call (End if met, else cancelled; no card text).
                    let own = k.op.take();
                    if k.state == St::RingingOut {
                        end_link(c, own);
                    } else if let Some(own) = own {
                        c.cancel(own);
                    }
                    self.close_attempt(c, None);
                }
                return;
            }
            _ => {}
        }
        let auto = auto_call_answer(&AutoAnswer {
            beam_on: self.beam,
            sound_missing: self.sound_missing,
            camera_missing: self.camera_missing,
            call_exists: self.call.is_some(),
            busy: self.busy,
            own_invitation_waits: self.s.asking.is_some(),
            update_installs: self.update,
            stream_invitation_waits: self.s.invite.is_some(),
            card_refused: false,
        });
        if let Some(reason) = auto {
            self.take_no(
                c,
                No::Auto {
                    secret,
                    link: Link::AutoNo(reason),
                },
            );
            return;
        }
        let id = self.id();
        c.emit(Effect::Card(ring_card(id, &from.name)));
        c.arm(TimerKey::RingEnd, after(c, 45 * S));
        let number = self.new_number();
        let mut k = Call::new(
            number,
            from,
            Role::Callee,
            secret,
            St::RingingIn,
            c.now.mono,
        );
        k.card = Some((CardKind::Call, id));
        self.call = Some(k);
    }

    fn callee_link(&mut self, c: &mut C, secret: [u8; 16], number: u32) -> OpId {
        let op = c.next_op();
        c.emit(Effect::Start {
            op,
            link: Link::Call(Role::Callee),
            secret,
            attempt: 0,
            wait_ms: 20 * S,
            number,
        });
        op
    }

    /// C.9: the held call is accepted at once, without a ringing card.
    fn accept_held(&mut self, c: &mut C, friend: Friend, h: Held) {
        let number = self.new_number();
        let mut k = Call::new(
            number,
            friend,
            Role::Callee,
            h.secret,
            St::Accepting,
            c.now.mono,
        );
        k.op = Some(h.op);
        k.shown = true;
        self.call = Some(k);
        send(c, h.op, Send::Answer(None));
    }

    /// C.5: the callee link starts at the first `CardShown`; the chime only with `sound` and outside quiet hours.
    fn ring_shown(&mut self, c: &mut C, id: u32, sound: bool) {
        if !self.ringing_card(id) || self.call.as_ref().is_some_and(|k| k.shown) {
            return;
        }
        let k = self.call.as_ref().expect("call");
        let (secret, number) = (k.secret, k.number);
        let op = self.callee_link(c, secret, number);
        let k = self.call.as_mut().expect("call");
        k.shown = true;
        k.op = Some(op);
        if sound && !self.quiet {
            c.emit(Effect::Chime);
            c.arm(
                TimerKey::Ring,
                Due::every(Mono(c.now.mono.0 + 3 * S), 3 * S, 0),
            );
        }
    }

    fn take_no(&mut self, c: &mut C, no: No) {
        self.noes.push_back(no);
        c.emit(Effect::Fact(CallFact::TakeDecline));
    }

    /// C.6: each answer belongs to the oldest waiting no.
    fn granted(&mut self, c: &mut C, ok: bool) {
        let Some(no) = self.noes.pop_front() else {
            return;
        };
        match (no, ok) {
            (No::Auto { secret, link }, true) => {
                let op = c.next_op();
                c.emit(Effect::Start {
                    op,
                    link,
                    secret,
                    attempt: 0,
                    wait_ms: 5 * S,
                    number: 0,
                });
                self.places.insert(op);
            }
            (No::Op { op, what }, true) => {
                send(c, op, what);
                self.places.insert(op);
            }
            (No::Op { op, .. }, false) => c.cancel(op),
            (No::Auto { .. }, false) => {}
        }
    }

    /// Ringing in ends with a Decline through a decline place (C.6); `missed` asks for the C.8 card.
    fn decline_ringing(&mut self, c: &mut C, reason: u8, missed: bool) {
        let Some(k) = self.call.take() else {
            return;
        };
        c.disarm(TimerKey::Ring);
        c.disarm(TimerKey::RingEnd);
        if let Some((kind, id)) = k.card {
            c.emit(Effect::CardDone(kind, id));
        }
        match k.op {
            Some(op) => self.take_no(
                c,
                No::Op {
                    op,
                    what: Send::Answer(Some(reason)),
                },
            ),
            None => self.take_no(
                c,
                No::Auto {
                    secret: k.secret,
                    link: Link::AutoNo(reason),
                },
            ),
        }
        if missed {
            self.missed(c, &k.friend.name);
        }
        c.emit(Effect::DropCallQueues(k.number));
    }

    /// C.8: "Missed call from {name}", 10 s, *OK*; nothing is kept.
    fn missed(&mut self, c: &mut C, name: &str) {
        let id = self.id();
        c.emit(Effect::Card(Card {
            kind: CardKind::CallInfo,
            id,
            title: format!("Missed call from {name}"),
            line: String::new(),
            buttons: vec!["OK"],
            hide_ms: Some(10 * S),
        }));
    }

    fn card_answered(&mut self, c: &mut C, kind: CardKind, id: u32, button: u8) {
        match kind {
            CardKind::Call if self.ringing_card(id) => {
                let key = self.call.as_ref().expect("call").friend.key.clone();
                if button != 1 {
                    c.emit(Effect::Fact(CallFact::OfferDeclined(key)));
                    self.decline_ringing(c, 0x00, false);
                    return;
                }
                if !self.permit {
                    popout(c, false, "first.not-yet".into(), 4 * S);
                    return;
                }
                self.guard_until = Mono(c.now.mono.0 + 600);
                c.emit(Effect::Fact(CallFact::AcceptClicked));
                c.disarm(TimerKey::Ring);
                c.disarm(TimerKey::RingEnd);
                let k = self.call.as_mut().expect("call");
                if let Some((kind, id)) = k.card.take() {
                    c.emit(Effect::CardDone(kind, id));
                }
                k.state = St::Accepting;
                if let Some(op) = k.op {
                    send(c, op, Send::Answer(None));
                }
            }
            CardKind::CallWait
                if self
                    .call
                    .as_ref()
                    .is_some_and(|k| k.card == Some((kind, id))) =>
            {
                // CAL-001: *Cancel* and *Hang up* do nothing within 600 ms of an accept click.
                if c.now.mono >= self.guard_until {
                    self.cancel_or_hang_up(c);
                }
            }
            _ => {}
        }
    }

    /// *Cancel*, *Hang up*, the window closed.
    fn cancel_or_hang_up(&mut self, c: &mut C) {
        let Some(k) = self.call.as_mut() else {
            return;
        };
        match k.state {
            St::RingingIn => {}
            St::InCall | St::Reconnecting => {
                // Hanging up while reconnecting cannot be told: the try is cancelled by `end`.
                if k.state == St::InCall {
                    end_link(c, k.op.take());
                }
                self.end(c, Some("Call ended".into()));
            }
            _ => {
                if let Some(h) = k.held.take() {
                    send(c, h.op, Send::Answer(Some(0x01)));
                    self.places.insert(h.op);
                }
                if k.state == St::RingingOut {
                    end_link(c, k.op.take());
                }
                self.close_attempt(c, Some(("Call cancelled".into(), String::new(), 5 * S)));
            }
        }
    }

    /// Beam off, `UpdateInstalling(true)` and `Ending` (C.7, C.10, table *Call*).
    fn stop_all(&mut self, c: &mut C, ending: bool) {
        let Some(k) = self.call.as_mut() else {
            return;
        };
        match k.state {
            St::RingingIn if !self.beam => self.decline_ringing(c, 0x02, false),
            St::RingingIn => {
                // Update or Ending: no card, no missed call.
                let k = self.call.take().expect("call");
                if let Some((kind, id)) = k.card {
                    c.emit(Effect::CardDone(kind, id));
                }
                if let Some(op) = k.op {
                    c.cancel(op);
                }
                c.disarm(TimerKey::Ring);
                c.disarm(TimerKey::RingEnd);
                c.emit(Effect::DropCallQueues(k.number));
            }
            St::InCall | St::Reconnecting => {
                if k.state == St::InCall {
                    end_link(c, k.op.take());
                }
                self.end(c, Some("Call ended".into()));
            }
            _ => {
                if k.state == St::RingingOut {
                    end_link(c, k.op.take());
                }
                let t = (!ending).then(|| ("Call cancelled".into(), String::new(), 5 * S));
                self.close_attempt(c, t);
            }
        }
    }

    /// P.4: hang up as C.10 with "Call ended"; a ringing or held call just goes; no pause starts.
    fn friend_gone(&mut self, c: &mut C) {
        let k = self.call.as_mut().expect("call");
        if let Some(h) = k.held.take() {
            c.cancel(h.op);
        }
        if matches!(k.state, St::InCall | St::RingingOut) {
            end_link(c, k.op.take());
        }
        if k.started.is_some() {
            self.end(c, Some("Call ended".into()));
        } else {
            self.close_attempt(c, None);
            popout(c, true, "Call ended".into(), 4 * S);
        }
    }

    fn link_ended(&mut self, c: &mut C, op: OpId, end: LinkEnd) {
        if self.places.remove(&op) {
            c.emit(Effect::Fact(CallFact::ReturnDecline));
            return;
        }
        let Some(k) = self.call.as_mut() else {
            return;
        };
        if k.held.as_ref().is_some_and(|h| h.op == op) {
            k.held = None;
            return;
        }
        if k.op != Some(op) {
            return;
        }
        k.op = None;
        let name = k.friend.name.clone();
        let key = k.friend.key.clone();
        let state = k.state;
        if end == LinkEnd::AddressRefused {
            c.emit(Effect::Fact(CallFact::SendFailed(key)));
            if matches!(state, St::InCall | St::Reconnecting) {
                self.end(c, Some("The connection was lost".into()));
            } else {
                self.fail(c, "this relay address is not allowed");
            }
            return;
        }
        match state {
            St::Calling | St::RingingOut => match end {
                LinkEnd::NobodyCame {
                    reached_relay: true,
                } => self.didnt_answer(c, R02, 10 * S),
                LinkEnd::Clean if state == St::RingingOut => self.didnt_answer(c, "", 5 * S),
                LinkEnd::NobodyCame { .. } => {
                    c.emit(Effect::Fact(CallFact::SendFailed(key)));
                    self.fail(c, "Error HM-R01");
                }
                _ => {
                    c.emit(Effect::Fact(CallFact::SendFailed(key)));
                    self.fail(c, "Error HM-P01");
                }
            },
            St::RingingIn => {
                // C.5: any end while ringing is a missed call.
                let k = self.call.take().expect("call");
                c.disarm(TimerKey::Ring);
                c.disarm(TimerKey::RingEnd);
                if let Some((kind, id)) = k.card {
                    c.emit(Effect::CardDone(kind, id));
                }
                c.emit(Effect::DropCallQueues(k.number));
                self.missed(c, &name);
            }
            St::Accepting => {
                self.close_attempt(c, None);
                popout(c, false, format!("Couldn't reach {name}"), 4 * S);
            }
            St::BusyHold => {}
            St::InCall | St::Reconnecting => match end {
                LinkEnd::Clean => self.end(c, Some(format!("{name} hung up"))),
                _ => self.reconnect(c),
            },
        }
    }

    /// R.7: the next try at once on `reconnect_secret(attempt)`, 18 s meeting wait, 3 tries in a row.
    fn reconnect(&mut self, c: &mut C) {
        let k = self.call.as_mut().expect("call");
        if k.state == St::InCall {
            k.tries_left = 3;
        }
        if k.tries_left == 0 {
            self.end(c, Some("The connection was lost".into()));
            return;
        }
        k.state = St::Reconnecting;
        k.tries_left -= 1;
        k.attempt += 1;
        let op = c.next_op();
        k.op = Some(op);
        c.emit(Effect::Start {
            op,
            link: Link::Call(k.role),
            secret: k.secret,
            attempt: k.attempt,
            wait_ms: 18 * S,
            number: k.number,
        });
        self.view(c, None);
    }

    // ---- W, S.8: in the call ----

    fn in_call(&mut self, c: &mut C) {
        let k = self.call.as_mut().expect("call");
        k.state = St::InCall;
        k.started = Some(c.now.mono);
        let number = k.number;
        let (a, v) = (c.next_op(), c.next_op());
        k.audio_op = Some(a);
        k.camera_op = Some(v);
        k.window = Some(number);
        c.emit(Effect::CreateCallWindow(number));
        c.emit(Effect::OpenCallDevices(
            a,
            vec![Device::Microphone, Device::Speakers],
            number,
        ));
        c.emit(Effect::OpenCallDevices(v, vec![Device::Camera], number));
        c.emit(Effect::Fact(CallFact::CallStarted));
        c.arm(TimerKey::Devices, after(c, 10 * S));
        c.arm(TimerKey::Second, Due::every(Mono(c.now.mono.0 + S), S, 0));
        self.view(c, None);
    }

    fn device(&mut self, c: &mut C, op: OpId, d: Device, a: DeviceAnswer) {
        let Some(k) = self.call.as_mut() else {
            return;
        };
        if k.audio_op != Some(op) && k.camera_op != Some(op) {
            return;
        }
        let name = match d {
            Device::Microphone => "Microphone",
            Device::Speakers => "Speakers",
            Device::Camera => "Camera",
        };
        let why = match a {
            DeviceAnswer::Opened => None,
            DeviceAnswer::Missing => Some("none found"),
            DeviceAnswer::Blocked => Some("blocked by the system's privacy settings"),
            DeviceAnswer::InUse => Some("another app is using it"),
            DeviceAnswer::Failed => Some("couldn't be opened"),
        };
        if let Some(w) = why {
            k.problems.push(format!("{name}: {w}"));
            if d == Device::Camera {
                k.camera_on = false;
            }
        }
        k.answered.insert(d);
        if !k.state_sent && self.devices_ready() {
            c.disarm(TimerKey::Devices);
            self.send_state(c);
        }
        self.view(c, None);
    }

    fn devices_ready(&self) -> bool {
        self.call.as_ref().is_some_and(|k| {
            k.answered.contains(&Device::Microphone) && k.answered.contains(&Device::Speakers)
        })
    }

    /// CAL-019: the camera closes with `CloseCallDevices`; switched on again it takes a new number.
    fn toggle_camera(&mut self, c: &mut C) {
        let Some(k) = self.call.as_mut().filter(|k| k.started.is_some()) else {
            return;
        };
        k.camera_on = !k.camera_on;
        if k.camera_on {
            let op = c.next_op();
            k.camera_op = Some(op);
            c.emit(Effect::OpenCallDevices(op, vec![Device::Camera], k.number));
        } else {
            if let Some(op) = k.camera_op.take() {
                c.forget(op);
            }
            c.emit(Effect::CloseCallDevices(vec![Device::Camera]));
        }
        self.send_state(c);
        self.view(c, None);
    }

    /// `Send State`: the first only after microphone and speakers answered or `Devices` fired (S.8).
    fn send_state(&mut self, c: &mut C) {
        let ready = self.devices_ready();
        let Some(k) = self.call.as_mut() else {
            return;
        };
        if k.started.is_none() || !(k.state_sent || ready) || k.state != St::InCall {
            return;
        }
        k.state_sent = true;
        if let Some(op) = k.op {
            let what = Send::State {
                camera: k.camera_on,
                mic: k.mic_on,
            };
            send(c, op, what);
        }
    }

    fn view(&mut self, c: &mut C, ended: Option<String>) {
        let Some(k) = &self.call else {
            return;
        };
        let Some(started) = k.started else {
            return;
        };
        let time = if k.state == St::Reconnecting {
            format!("Reconnecting ({}/3)…", 3 - k.tries_left)
        } else {
            duration_text((c.now.mono.0 - started.0) / 1000)
        };
        c.emit(Effect::CallView(CallView {
            name: k.friend.name.clone(),
            friend_muted: !k.friend_mic,
            friend_camera: k.friend_camera,
            time,
            ended,
            connected: true,
            mic_on: k.mic_on,
            camera_on: k.camera_on,
            lines: k.problems.clone(),
        }));
    }

    /// C.10: the devices close, the queues go, the notch shows the end with the length; the window 3 s later.
    fn end(&mut self, c: &mut C, why: Option<String>) {
        if self.call.as_ref().is_some_and(|k| k.started.is_none()) {
            self.close_attempt(c, None);
            return;
        }
        self.view(c, why.clone());
        let Some(k) = self.call.take() else {
            return;
        };
        if let Some(op) = k.op {
            c.cancel(op);
        }
        c.disarm(TimerKey::Second);
        c.disarm(TimerKey::Devices);
        let secs = (c.now.mono.0 - k.started.expect("started").0) / 1000;
        for op in [k.audio_op, k.camera_op].into_iter().flatten() {
            c.forget(op);
        }
        c.emit(Effect::CloseCallDevices(vec![
            Device::Microphone,
            Device::Speakers,
            Device::Camera,
        ]));
        c.emit(Effect::DropCallQueues(k.number));
        c.emit(Effect::Fact(CallFact::CallEnded));
        if let Some(w) = k.window {
            c.arm(TimerKey::CloseWindow(w), after(c, 3 * S));
        }
        if let Some(t) = why {
            popout(c, true, format!("{t} · {}", duration_text(secs)), 4 * S);
        }
    }

    fn timer(&mut self, c: &mut C, key: TimerKey) {
        match key {
            TimerKey::AskEnd => self.didnt_answer(c, R02, 10 * S),
            TimerKey::Repost => self.repost(c),
            TimerKey::Ring => {
                if self.call.as_ref().is_some_and(|k| k.state == St::RingingIn) && !self.quiet {
                    c.emit(Effect::Chime);
                }
            }
            TimerKey::RingEnd => {
                if let Some(k) = self.call.as_ref().filter(|k| k.state == St::RingingIn) {
                    c.emit(Effect::Fact(CallFact::OfferDeclined(k.friend.key.clone())));
                    self.decline_ringing(c, 0x02, true);
                }
            }
            TimerKey::AnswerEnd => {
                let op = self.call.as_mut().and_then(|k| k.op.take());
                end_link(c, op);
                self.didnt_answer(c, R02, 10 * S);
            }
            TimerKey::BusyHold => {
                let t = format!("{} is busy", self.name());
                let line = "They're in another call or can't take calls now".to_string();
                self.close_attempt(c, Some((t, line, 5 * S)));
            }
            TimerKey::Devices => {
                if let Some(k) = self.call.as_mut() {
                    k.answered.insert(Device::Microphone);
                    k.answered.insert(Device::Speakers);
                }
                self.send_state(c);
            }
            TimerKey::CloseWindow(w) => c.emit(Effect::DestroyWindow(w)),
            TimerKey::Second => self.view(c, None),
            TimerKey::StreamAskEnd
            | TimerKey::StreamRepost
            | TimerKey::InviteEnd
            | TimerKey::ViewerRetry(_)
            | TimerKey::WatchRetry(_) => self.stream_timer(c, key),
        }
    }

    /// M.2 / `relay.md` P3: ask the pacer again; send with the same secret or wait within the 70 s.
    fn repost(&mut self, c: &mut C) {
        let Some(k) = self.call.as_mut().filter(|k| k.state == St::Calling) else {
            return;
        };
        let key = hex(&k.friend.key);
        let now_s = c.now.wall.0.div_euclid(1000);
        let at_s = self.pace.at(&key, SendClass::Offer, now_s);
        if at_s <= now_s {
            self.pace.sent(&key, SendClass::Offer, now_s);
            let post = c.next_op();
            k.post = Some(post);
            c.emit(Effect::SendNote {
                post,
                to: k.friend.key.clone(),
                secret: k.secret,
                stream: false,
            });
        } else if ((at_s - now_s) as u64) * S + (c.now.mono.0 - k.clicked.0) < 70 * S {
            c.arm(TimerKey::Repost, Due::wall(Wall(at_s * 1000), 0));
        }
    }
}

impl Call {
    fn new(
        number: u32,
        friend: Friend,
        role: Role,
        secret: [u8; 16],
        state: St,
        clicked: Mono,
    ) -> Self {
        Call {
            number,
            friend,
            role,
            secret,
            op: None,
            post: None,
            state,
            attempt: 0,
            tries_left: 3,
            clicked,
            card: None,
            shown: false,
            mic_on: true,
            camera_on: true,
            friend_mic: true,
            friend_camera: true,
            audio_op: None,
            camera_op: None,
            answered: BTreeSet::new(),
            state_sent: false,
            problems: Vec::new(),
            window: None,
            started: None,
            held: None,
        }
    }
}

fn wait_card(id: u32, title: String, line: &str, button: &'static str) -> Card {
    Card {
        kind: CardKind::CallWait,
        id,
        title,
        line: line.into(),
        buttons: vec![button],
        hide_ms: None,
    }
}

fn ring_card(id: u32, name: &str) -> Card {
    Card {
        kind: CardKind::Call,
        id,
        title: format!("{name} is calling"),
        line: "Video call".into(),
        buttons: vec!["Accept", "Decline"],
        hide_ms: None,
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

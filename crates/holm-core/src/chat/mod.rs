//! Area `chat` (`chat.md`): the event handler around the pure parts of `holm-social::chat` (Book, Outbox, pace,
//! groups, inbox rules). Built: B1 to B6, O1 to O8, G1 to G5, I3 to I9, the GIF load, store and search steps the
//! core owns (F2, F4, F6), and the view, cards and pop-outs of P1 to P5. Open: `docs/findings-pkg-2-4.md`.

mod gifs;
#[cfg(test)]
mod tests;
mod view;

pub use gifs::{GifState, Search, job};
pub use view::{BoxState, Bubble, Open, Panel, Row, View};

use crate::common::{Answer, Ctx, Input, Mono, OpId};
use crate::scheduler::Due;
use holm_data::chats::{Chats, Group, Member, Message, State as FileState};
use holm_social::chat::book::{Book, Placed};
use holm_social::chat::groups::{self, FriendCard, Outcome, Sender};
use holm_social::chat::inbox::{MAX_GROUP_REACTIONS, may_edit, shown_time, sign_of_life};
use holm_social::chat::outbox::{self, Done, EState, Kind as OKind, OWN, Outbox, Own};
use holm_social::chat::pace::{Class, Pace, Stored, Wait};
use holm_social::chat::{WEEK, group_key, reactions};
use holm_wire::group::{GroupList, Pending};
use holm_wire::note::{Body, Kind, Note, b64};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Notes kept while the Book is not `Loaded` (B3, *proposal*).
const SIDE_MAX: usize = 500;
/// Group messages held before their list (I8).
const HELD_MAX: usize = 64;
const HELD_SECS: i64 = 600;
/// Unfinished lists (I7): per sender and in all.
const PARTS_PER_SENDER: usize = 4;
const PARTS_ALL: usize = 32;
/// O4: the ask after a run.
const ASK_AFTER: i64 = 12;

/// One friend as `friends.md` last sent the snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Friend {
    pub key: String,
    pub name: String,
    pub inbox: String,
    pub server: Option<String>,
    /// `friends.md` S2: the server is trusted.
    pub trusted: bool,
    /// S2 refuses the inbox name ("{name} must send you a new code.").
    pub bad_inbox: bool,
    pub online: bool,
}

/// `FriendsChanged(snapshot)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub friends: Vec<Friend>,
    pub blocked: Vec<String>,
    pub own_name: String,
    pub own_key: String,
    pub own_inbox: String,
    pub own_server: Option<String>,
    pub device: Option<String>,
    /// `copies_wanted()` (O7).
    pub copies: bool,
}

/// One `Owed` item of the kinds chat uses (`holm3.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    pub kind: String,
    pub to: Option<String>,
    pub chat: String,
    pub item: String,
    pub since: Option<i64>,
    /// `group-left`: the member's inbox name and server (the record is gone).
    pub inbox: Option<String>,
    pub server: Option<String>,
}

/// One row of `Unheard` (*Recipient pace*): `Inbox` is the recipient's inbox name, `Kind` the class name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnheardRow {
    pub inbox: String,
    pub kind: String,
    pub unheard: u32,
    pub posts: Vec<i64>,
}

/// Chat's part of `holm3.json` as the disk hands it and takes it back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holm3 {
    /// `Waiting` {`Chat`, `Id`}.
    pub waiting: Vec<(String, String)>,
    pub owed: Vec<Owed>,
    /// `Former`: key → name.
    pub former: Vec<(String, String)>,
    pub unheard: Vec<UnheardRow>,
    pub gif_auto: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Chats,
    Holm3,
}

/// `LoadFailed` of `chats.json` (`storage.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    Busy,
    Damaged,
    /// Sealed and no identity yet.
    NoKey,
}

/// The load state of the Book (B1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    NotRead,
    Loaded,
    Busy,
    Bad,
    Waiting,
}

/// `RelayState` as chat reads it (O2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Relay {
    #[default]
    Connected,
    CutOff,
    Off,
    Stopped,
}

/// `HubWindow` (B2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Window {
    #[default]
    Closed,
    Locked,
    Open,
}

/// A note the friends area let through (`NoteForArea`), already opened and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteIn {
    pub sender: String,
    pub kind: Kind,
    pub body: Body,
    pub waited: bool,
    pub ticket: u64,
    pub relay_age: i64,
    /// Arrival, wall seconds.
    pub arrival: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardButton {
    Button(u8),
    Picture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Send {
        chat: String,
        text: String,
    },
    Edit {
        chat: String,
        id: String,
        text: String,
    },
    BeginEdit {
        chat: String,
        id: String,
    },
    CancelEdit,
    React {
        chat: String,
        id: String,
        emoji: Option<String>,
    },
    Retry {
        chat: String,
        id: String,
    },
    CancelWaiting {
        chat: String,
        id: String,
    },
    Open {
        chat: String,
    },
    Front(bool),
    ShowEarlier {
        chat: String,
    },
    Draft {
        chat: String,
        text: String,
    },
    NewGroup {
        name: String,
        members: Vec<String>,
    },
    AddMember {
        group: String,
        key: String,
    },
    Leave {
        group: String,
    },
    DeleteConversation {
        chat: String,
    },
    CopyMessage {
        chat: String,
        id: String,
    },
    LoadGif {
        link: String,
    },
    SearchGifs {
        words: String,
    },
    Search {
        text: String,
    },
    SetGifKey {
        key: String,
    },
    SetQuickReaction {
        place: usize,
        emoji: String,
    },
    ResetQuickReactions,
    /// P6: the "+" of a 1:1 chat (CHT-032).
    PickFiles {
        chat: String,
    },
    /// P3: *Copy* in the safety number window (CHT-031).
    CopySafetyNumber {
        chat: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `Loaded(Chats)` with `holm3.json`; `chats` `None` when there is no file yet (`Absent`).
    Loaded {
        chats: Option<Box<Chats>>,
        not_understood: usize,
        holm3: Box<Holm3>,
    },
    LoadFailed(LoadError),
    /// `Disk::SetAside(Chats)` done: the Book is `Loaded` and empty.
    SetAsideDone,
    Written(File),
    SaveFailed(File),
    PermitOpen,
    Note(Box<NoteIn>),
    Posted {
        op: OpId,
    },
    Later {
        op: OpId,
        at: i64,
    },
    PostFailed {
        op: OpId,
    },
    RelayState(Relay),
    CaughtUp,
    FriendHeard(String),
    FriendRemoved {
        key: String,
        by_me: bool,
        name: String,
    },
    FriendBlocked(String),
    IdentityChanged {
        key: String,
    },
    FriendsChanged(Box<Snapshot>),
    OpenWindow(Option<String>),
    PageShown,
    PageLeft,
    HubWindow(Window),
    CardAnswered {
        id: String,
        button: CardButton,
    },
    CardRefused {
        id: String,
    },
    CardTimedOut {
        id: String,
    },
    CardDismissed {
        id: String,
    },
    AnimationsInForce(bool),
    /// Beam's fact `Busy(bool)` (`transfer.md`): the slot is not free.
    BeamBusy(bool),
    /// The settings snapshot: `AirDrop` (Beam), `ChatPopups`, `QuickReactions`, `RecentGifs`, `GifSearchKey`.
    Settings {
        beam: bool,
        popups: bool,
        quick: Vec<String>,
        recent_gifs: Vec<String>,
        gif_key: Option<String>,
    },
    /// `SettingsChanged` with `GifAutoLoad`.
    GifAutoLoad(bool),
    GifRead {
        op: OpId,
        bytes: Option<Vec<u8>>,
    },
    GifFetched {
        op: OpId,
        bytes: Option<Vec<u8>>,
    },
    /// The job walked and decoded; `ok` false when the walk refused it.
    GifDecoded {
        op: OpId,
        ok: bool,
    },
    GifSearched {
        op: OpId,
        result: Search,
    },
    /// `DiskEvent::PlainGif`: the next old plain file of `gifs/` (name, bytes), or `None` when none is left (F4).
    PlainGif {
        op: OpId,
        found: Option<(String, Vec<u8>)>,
    },
    /// The `CheckGif` job walked the file: `ok` when it is a good GIF (F4).
    GifChecked {
        op: OpId,
        ok: bool,
    },
    ClipboardWritten {
        op: OpId,
        ok: bool,
    },
    Ui(Intent),
}

/// The pop-out kinds of P5.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopKind {
    ChatLine,
    ChatReaction,
    ChatReacted,
    ChatAdded,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// `Relay::Post`: the note is built here; the relay area adds `J` and seals it (`relay.md` P1).
    Post {
        op: OpId,
        to: String,
        inbox: String,
        server: Option<String>,
        note: Box<Note>,
        class: Option<Class>,
        friend_on_relay: bool,
    },
    Done(u64),
    Hold(u64),
    Drop(u64),
    SaveChats(Box<Chats>),
    SaveHolm3(Box<Holm3>),
    /// `holm3.json` first, then `chats.json` (G1, G4, G5).
    SaveTogether(Box<Holm3>, Box<Chats>),
    SetAside,
    MessageCounted,
    ChatHeard(String),
    WantsToKnow {
        key: String,
        waiting: bool,
        after_run: bool,
    },
    ChatUnread(i32),
    SendFailed(String),
    /// `GroupsChanged(membership)`: group id, member keys, left.
    GroupsChanged(Vec<(String, Vec<String>, bool)>),
    OpenWindow(String),
    /// `transfer.md`'s intent `PickFiles { to: friend }` (P6, CHT-032).
    PickFiles(String),
    Card {
        id: String,
        chat: String,
        name: String,
        text: String,
        buttons: Vec<String>,
        gif: Option<String>,
    },
    CardDone(String),
    Popout {
        kind: PopKind,
        text: String,
        secs: u32,
    },
    Clipboard {
        op: OpId,
        text: String,
    },
    /// One line ("One message couldn't be read. ...", "Nothing was copied").
    Line(String),
    View(Box<View>),
    ReadGif {
        op: OpId,
        link: String,
    },
    WriteGif {
        link: String,
        bytes: Vec<u8>,
    },
    FetchGif {
        op: OpId,
        link: String,
    },
    Decode {
        op: OpId,
        bytes: Vec<u8>,
        first_only: bool,
    },
    SearchGifs {
        op: OpId,
        words: String,
        key: String,
    },
    /// `Disk::NextPlainGif`: the next file of `gifs/` by name after `after` not starting with `HMG1` (F4).
    NextPlainGif {
        op: OpId,
        after: Option<String>,
    },
    /// `Chat::CheckGif`: the walk of `formats-neighbours.md` 8.2 in a job (F4).
    CheckGif {
        op: OpId,
        bytes: Vec<u8>,
    },
    /// `Disk::SealGif`: sealed in place under its name.
    SealGif {
        name: String,
        bytes: Vec<u8>,
    },
    /// `Disk::DeleteGif`: an old plain file that is not a good GIF.
    DeleteGif {
        name: String,
    },
    /// `Disk::Save(Settings, change)`.
    SaveQuick(Vec<String>),
    SaveRecentGifs(Vec<String>),
    SaveGifKey(Option<String>),
}

// `Note` derives no `Eq`, but all its fields are `Eq`.
impl Eq for Effect {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Save,
    /// 30 s per try.
    Try(u64),
    /// The earliest moment a waiting or retrying entry may leave.
    Pace,
    Ask,
    /// Unfinished lists and held group messages, 10 minutes.
    Old,
    GifSearch,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match self {
            Event::Posted { op }
            | Event::PostFailed { op }
            | Event::Later { op, .. }
            | Event::GifRead { op, .. }
            | Event::GifFetched { op, .. }
            | Event::GifDecoded { op, .. }
            | Event::GifSearched { op, .. }
            | Event::PlainGif { op, .. }
            | Event::GifChecked { op, .. }
            | Event::ClipboardWritten { op, .. } => Some(Answer {
                op: *op,
                last: true,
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
            Effect::Post { op, .. }
            | Effect::Clipboard { op, .. }
            | Effect::ReadGif { op, .. }
            | Effect::FetchGif { op, .. }
            | Effect::Decode { op, .. }
            | Effect::SearchGifs { op, .. }
            | Effect::NextPlainGif { op, .. }
            | Effect::CheckGif { op, .. } => Some(*op),
            _ => None,
        }
    }
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

fn secs(c: &C) -> i64 {
    c.now.wall.0.div_euclid(1000)
}

fn at_secs(c: &C, s: i64) -> Due {
    let wait = (s - secs(c)).max(0) as u64 * 1000;
    Due::mono(Mono(c.now.mono.0 + wait), 1000)
}

fn after_ms(c: &C, ms: u64) -> Due {
    Due::mono(Mono(c.now.mono.0 + ms), 50)
}

/// CHT-012 (`docs/features/chat.md`): the group colour from the name, as old Holm makes it.
pub fn group_colour(name: &str) -> &'static str {
    const COLOURS: [&str; 6] = [
        "#FF7A59", "#34C759", "#5E5CE6", "#FF2D55", "#32ADE6", "#FF9F0A",
    ];
    let mut n: i32 = 0;
    for u in name.encode_utf16() {
        n = n.wrapping_mul(31).wrapping_add(i32::from(u));
    }
    COLOURS[((n & 0x7fff_ffff) % 6) as usize]
}

fn is_group(chat: &str) -> bool {
    chat.starts_with("group:")
}

fn group_id(chat: &str) -> &str {
    chat.strip_prefix("group:").unwrap_or(chat)
}

#[derive(Debug)]
struct Parts {
    pending: Pending,
    tickets: Vec<u64>,
    friend: bool,
    arrival: i64,
}

#[derive(Debug, Default)]
pub struct State {
    load: Load,
    holm3_read: bool,
    book: Book,
    former: Vec<(String, String)>,
    gif_auto: bool,
    /// `chat-delete` items written while the Book was not `Loaded` (B6).
    chat_delete: Vec<String>,
    outbox: Outbox,
    pace: Pace,
    /// Group message ids some server took (`Waiting` with the group as `Chat`).
    taken: BTreeSet<String>,
    /// (member, group id) whose first list was not accepted yet (`first:`).
    first: BTreeSet<(String, String)>,
    /// `group-left` entries: inbox name and server of the member.
    left_cards: HashMap<u64, (String, Option<String>)>,
    /// Memory-only lines under a failed message (O2): id → line.
    fail_lines: HashMap<String, String>,
    snap: Option<Snapshot>,
    side: Vec<NoteIn>,
    parts: BTreeMap<(String, String, i64), Parts>,
    held_group: Vec<NoteIn>,
    /// Tickets answered `Done` after the next `Written(Chats)`; `in_flight` those of the save under way.
    after_write: Vec<u64>,
    in_flight: Vec<u64>,
    dirty_since: Option<u64>,
    dirty: bool,
    /// O2: posts that wait for the disk, and which files it must still answer for.
    after_disk: Vec<u64>,
    wait_chats: bool,
    wait_holm3: bool,
    /// Post op → entry id.
    posts: HashMap<OpId, u64>,
    /// `Unheard` rows not yet matched to a recipient (the friends snapshot was not there).
    unheard: Vec<UnheardRow>,
    relay: Relay,
    /// O4: friends held by the cap, and the asks due after a run.
    capped: BTreeSet<String>,
    ask_at: BTreeMap<String, i64>,
    last_post: HashMap<String, i64>,
    heard_at: HashMap<String, i64>,
    beam: bool,
    /// Beam's slot is not free (`Busy`, P6).
    beam_busy: bool,
    popups: bool,
    quick: Vec<String>,
    id_count: u64,
    // Page.
    page: bool,
    front: bool,
    window: Window,
    open: Option<String>,
    wanted: Option<String>,
    show: usize,
    editing: Option<(String, String)>,
    edit_line: Option<String>,
    draft_parts: usize,
    search: String,
    orphan_line: BTreeSet<String>,
    last_view: Option<View>,
    last_sum: Option<i32>,
    // Cards.
    card_count: u64,
    card: Option<(String, String)>,
    caught_up: Vec<(String, String)>,
    /// Reaction entry → emoji, and post op → emoji, for "Reacted {emoji}" after `Posted`.
    pending_reacted: HashMap<u64, String>,
    reacted_ops: HashMap<OpId, String>,
    clip_ops: BTreeSet<OpId>,
    gifs: gifs::Gifs,
    /// The write permit is open (F4 seals old GIFs only then).
    permit: bool,
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.timer(c, k),
            Input::System(crate::common::SystemEvent::Ending { .. }) => self.ending(c),
            // Facts other areas raise for chat (architecture 2.6); the rest of `friends.md`'s and `relay.md`'s
            // facts still come as chat's own events (findings 2.4, gap 1).
            Input::Fact(crate::facts::Fact::PermitOpen) => self.event(c, Event::PermitOpen),
            Input::System(_) | Input::Fact(_) => {}
        }
        self.after(c);
    }

    fn loaded(&self) -> bool {
        self.load == Load::Loaded && self.holm3_read
    }

    /// F4: old plain GIFs are sealed once the permit is open and the key is there (an identity).
    fn seal_gifs(&mut self, c: &mut C) {
        if self.permit && self.snap.is_some() {
            self.gifs.seal_old(c);
        }
    }

    fn me(&self) -> &str {
        self.snap.as_ref().map_or("", |s| s.own_key.as_str())
    }

    fn friend(&self, key: &str) -> Option<&Friend> {
        self.snap.as_ref()?.friends.iter().find(|f| f.key == key)
    }

    fn blocked(&self, key: &str) -> bool {
        self.snap
            .as_ref()
            .is_some_and(|s| s.blocked.iter().any(|b| b == key))
    }

    fn group(&self, id: &str) -> Option<&Group> {
        self.book.0.groups.iter().find(|g| g.id == id)
    }

    fn fresh_id(&mut self, c: &C) -> String {
        // Ids need no secrecy: the call's seed with a running number (O1 step 5, *proposal*).
        self.id_count += 1;
        let mut b = [0u8; 16];
        for (i, x) in b.iter_mut().enumerate() {
            let s = u64::from(c.seed.0[i]) << 8 | u64::from(c.seed.0[16 + i]);
            *x = (splitmix(s ^ self.id_count.wrapping_mul(0x9e37_79b9) ^ ((i as u64) << 40)) & 0xff)
                as u8;
        }
        outbox::new_id(b)
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Loaded {
                chats,
                not_understood,
                holm3,
            } => self.on_loaded(c, chats, not_understood, *holm3),
            Event::LoadFailed(why) => {
                self.load = match why {
                    LoadError::Busy => Load::Busy,
                    LoadError::Damaged => Load::Bad,
                    LoadError::NoKey => Load::Waiting,
                };
            }
            Event::PermitOpen => {
                self.permit = true;
                if self.load == Load::Bad {
                    c.emit(Effect::SetAside);
                }
                self.seal_gifs(c);
            }
            Event::SetAsideDone => {
                if self.load == Load::Bad {
                    self.book = Book::default();
                    self.load = Load::Loaded;
                    self.holm3_read = true;
                    self.dirty = true;
                    self.ready(c);
                }
            }
            Event::Written(f) => self.written(c, f),
            // O2: a failed save does not stop the post.
            Event::SaveFailed(f) => self.disk_answered(c, f),
            Event::Note(n) => self.note_in(c, *n, false),
            Event::Posted { op } => self.answer(c, op, outbox::Answer::Posted),
            Event::Later { op, at } => self.answer(c, op, outbox::Answer::Later(at)),
            Event::PostFailed { op } => self.answer(c, op, outbox::Answer::Failed),
            Event::RelayState(r) => {
                let was = self.relay;
                self.relay = r;
                self.outbox.cut_off = r == Relay::CutOff;
                self.outbox.off = r == Relay::Off;
                if r == Relay::Connected && was != Relay::Connected {
                    self.outbox.wake(secs(c), None);
                }
            }
            Event::CaughtUp => self.caught_up(c),
            Event::FriendHeard(key) => {
                let now = secs(c);
                self.pace.heard(&key, now);
                self.heard_at.insert(key.clone(), now);
                self.ask_at.remove(&key);
                self.outbox.wake(now, Some(&key));
            }
            Event::FriendRemoved { key, by_me, name } => self.removed(c, &key, by_me, name),
            Event::FriendBlocked(key) => {
                if let Some((id, chat)) = self.card.clone()
                    && chat == key
                {
                    c.emit(Effect::CardDone(id));
                    self.card = None;
                }
                self.removed(c, &key, true, String::new());
            }
            Event::IdentityChanged { key } => self.identity(c, &key),
            Event::FriendsChanged(s) => self.friends(c, *s),
            Event::OpenWindow(target) => self.wanted = target,
            Event::PageShown => {
                self.page = true;
                if let Some(chat) = self.wanted.take().or_else(|| self.first_open()) {
                    self.open_chat(chat);
                    self.mark_if_dirty(c);
                }
            }
            Event::PageLeft => {
                self.page = false;
                self.search.clear();
            }
            Event::HubWindow(w) => {
                self.window = w;
                if w == Window::Closed {
                    self.gifs.window_closed(c);
                }
            }
            Event::CardAnswered { id, button } => self.card_answer(c, &id, button),
            Event::CardRefused { id } => self.card_refused(c, &id),
            Event::CardTimedOut { id } | Event::CardDismissed { id } => {
                if self.card.as_ref().is_some_and(|(i, _)| *i == id) {
                    self.card = None;
                }
            }
            Event::AnimationsInForce(on) => self.gifs.animations = on,
            Event::Settings {
                beam,
                popups,
                quick,
                recent_gifs,
                gif_key,
            } => {
                self.beam = beam;
                self.popups = popups;
                self.quick = reactions::quick(&quick);
                self.gifs.recent = recent_gifs;
                self.gifs.user_key = gif_key;
            }
            Event::GifAutoLoad(on) => self.gif_auto = on,
            Event::GifRead { op, bytes } => self.gifs.read(c, op, bytes),
            Event::GifFetched { op, bytes } => self.gifs.fetched(c, op, bytes),
            Event::GifDecoded { op, ok } => {
                let key = self.snap.is_some();
                self.gifs.decoded(c, op, ok, key);
            }
            Event::GifSearched { op, result } => self.gifs.searched(c, op, result),
            Event::PlainGif { op, found } => self.gifs.plain(c, op, found),
            Event::GifChecked { op, ok } => self.gifs.checked(c, op, ok),
            Event::BeamBusy(b) => self.beam_busy = b,
            Event::ClipboardWritten { op, ok } => {
                if self.clip_ops.remove(&op) && !ok {
                    c.emit(Effect::Line("Nothing was copied".into()));
                }
            }
            Event::Ui(i) => self.intent(c, i),
        }
    }

    fn timer(&mut self, c: &mut C, k: TimerKey) {
        match k {
            TimerKey::Save => self.save(c),
            TimerKey::Try(entry) => {
                if let Some(op) = self.outbox.get(entry).and_then(|e| e.op)
                    && self
                        .outbox
                        .get(entry)
                        .is_some_and(|e| e.state == EState::Posting)
                {
                    self.answer(c, OpId(op), outbox::Answer::Failed);
                }
            }
            // Only by time: a key no recipient has.
            TimerKey::Pace => self.outbox.wake(secs(c), Some("\u{0}")),
            TimerKey::Ask => self.asks(c),
            TimerKey::Old => self.expire_old(c),
            TimerKey::GifSearch => self.gifs.search_now(c),
        }
    }

    // ------------------------------------------------------------------ Book (B1 to B6)

    fn on_loaded(&mut self, c: &mut C, chats: Option<Box<Chats>>, not_understood: usize, h: Holm3) {
        let mut chats = chats.map(|b| *b).unwrap_or_default();
        // A `Sending` read from the file is `Failed` (CHT-006, CHT-041).
        for (_, list) in &mut chats.chats {
            for m in list.iter_mut() {
                if m.mine && m.state == FileState::Sending {
                    m.state = FileState::Failed;
                }
            }
        }
        self.book = Book(chats);
        self.former = h.former.clone();
        self.gif_auto = h.gif_auto;
        self.holm3_read = true;
        self.load = Load::Loaded;
        if not_understood > 0 {
            c.emit(Effect::Line(
                "One message couldn't be read. The original file is kept.".into(),
            ));
        }
        self.rebuild(c, &h);
        self.ready(c);
    }

    /// B1: rebuilding the Outbox from the Book and `holm3.json`.
    fn rebuild(&mut self, c: &C, h: &Holm3) {
        let now = secs(c);
        self.outbox = Outbox::default();
        self.outbox.cut_off = self.relay == Relay::CutOff;
        self.outbox.off = self.relay == Relay::Off;
        self.taken.clear();
        self.first.clear();
        // A group with a `group-left` entry is removed (a stop inside G5).
        for o in h.owed.iter().filter(|o| o.kind == "group-left") {
            groups::leave(&mut self.book.0.groups, &mut self.book.0.left, &o.item);
            let chat = group_key(&o.item);
            self.book.0.chats.retain(|(k, _)| *k != chat);
            self.book.0.unread.retain(|(k, _)| *k != chat);
        }
        for (chat, id) in &h.waiting {
            let failed = self
                .book
                .conversation(chat)
                .and_then(|l| l.iter().find(|m| m.id == *id))
                .is_some_and(|m| m.mine && m.state == FileState::Failed);
            if !failed {
                continue;
            }
            if is_group(chat) {
                self.taken.insert(id.clone());
            } else {
                self.outbox.add(OKind::Message, chat, chat, id, now);
            }
        }
        for o in &h.owed {
            if o.kind == "chat-delete" {
                if !self.chat_delete.contains(&o.chat) {
                    self.chat_delete.push(o.chat.clone());
                }
                continue;
            }
            let kind = match o.kind.as_str() {
                "edit" => OKind::Edit,
                "reaction" => OKind::Reaction,
                "group-message" => OKind::GroupMessage,
                "group-list" => OKind::GroupList,
                "group-left" => OKind::GroupLeft,
                "own-copy" => OKind::OwnCopy,
                _ => continue,
            };
            let (failed, item) = match o.item.strip_prefix("failed:") {
                Some(rest) => (true, rest.to_owned()),
                None => (false, o.item.clone()),
            };
            // An item of another kind whose group is not in the Book is dropped, except `own-copy` `leave:`.
            if is_group(&o.chat)
                && kind != OKind::GroupLeft
                && !item.starts_with("leave:")
                && self.group(group_id(&o.chat)).is_none()
            {
                continue;
            }
            let to = o.to.clone().unwrap_or_default();
            let first = kind == OKind::GroupList && item.starts_with("first:");
            let item = match kind {
                OKind::GroupList | OKind::GroupLeft => group_id(&o.chat).to_owned(),
                OKind::OwnCopy => item
                    .strip_prefix("msg:")
                    .map_or(item.clone(), str::to_owned),
                _ => item,
            };
            if first {
                self.first.insert((to.clone(), item.clone()));
            }
            let id = self.outbox.add(kind, &to, &o.chat, &item, now);
            if let Some(e) = self.outbox.get_mut(id) {
                e.since = o.since;
                if failed {
                    e.state = EState::Failed;
                }
            }
            if kind == OKind::GroupLeft {
                self.left_cards
                    .insert(id, (o.inbox.clone().unwrap_or_default(), o.server.clone()));
            }
        }
        self.unheard = h.unheard.clone();
    }

    /// The pace from `Unheard`, by inbox name, once the inboxes can be told (Book and friends snapshot).
    fn restore_pace(&mut self, now: i64) {
        for row in std::mem::take(&mut self.unheard) {
            if let (Some(class), Some(key)) =
                (Class::parse(&row.kind), self.key_of_inbox(&row.inbox))
            {
                let s = Stored {
                    unheard: row.unheard,
                    posts: row.posts.clone(),
                };
                self.pace.restore(&key, class, &s, now);
                self.last_post
                    .insert(key, row.posts.last().copied().unwrap_or(now));
            }
        }
    }

    fn key_of_inbox(&self, inbox: &str) -> Option<String> {
        if let Some(f) = self
            .snap
            .as_ref()
            .and_then(|s| s.friends.iter().find(|f| f.inbox == inbox))
        {
            return Some(f.key.clone());
        }
        self.book
            .0
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .find(|m| m.topic == inbox)
            .map(|m| m.key.clone())
    }

    /// The card a post goes to: inbox, server, trusted, inbox name refused.
    fn inbox_of(&self, key: &str) -> Option<(String, Option<String>, bool, bool)> {
        if let Some(f) = self.friend(key) {
            return Some((f.inbox.clone(), f.server.clone(), f.trusted, f.bad_inbox));
        }
        self.book
            .0
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .find(|m| m.key == key)
            .map(|m| (m.topic.clone(), m.server.clone(), true, false))
    }

    /// At `Loaded` with the friends snapshot: `chat-delete`, `GroupsChanged`, the side list.
    fn ready(&mut self, c: &mut C) {
        if !self.loaded() || self.snap.is_none() {
            return;
        }
        let now = secs(c);
        self.restore_pace(now);
        for chat in std::mem::take(&mut self.chat_delete) {
            self.delete_chat(&chat);
            self.dirty = true;
        }
        self.groups_changed(c);
        let side = std::mem::take(&mut self.side);
        let replayed = !side.is_empty();
        for n in side {
            self.note_in(c, n, true);
        }
        if replayed || self.dirty {
            self.save(c);
        }
    }

    fn groups_changed(&self, c: &mut C) {
        let mut out: Vec<(String, Vec<String>, bool)> = self
            .book
            .0
            .groups
            .iter()
            .map(|g| {
                (
                    g.id.clone(),
                    g.members.iter().map(|m| m.key.clone()).collect(),
                    false,
                )
            })
            .collect();
        out.extend(
            self.book
                .0
                .left
                .iter()
                .map(|l| (l.clone(), Vec::new(), true)),
        );
        c.emit(Effect::GroupsChanged(out));
    }

    /// B3: 0.75 s after the last change, never later than 1 s after the first unsaved one.
    fn mark(&mut self, c: &mut C) {
        self.dirty = true;
        let now = c.now.mono.0;
        let first = *self.dirty_since.get_or_insert(now);
        let at = (now + 750).min(first + 1000);
        c.arm(TimerKey::Save, Due::mono(Mono(at), 50));
    }

    fn holm3(&mut self, c: &C) -> Holm3 {
        let now = secs(c);
        let mut waiting = Vec::new();
        let mut owed = Vec::new();
        let plain = |kind: &str, to: &str, chat: &str, item: String| Owed {
            kind: kind.into(),
            to: Some(to.to_owned()),
            chat: chat.to_owned(),
            item,
            since: None,
            inbox: None,
            server: None,
        };
        for e in &self.outbox.entries {
            match (e.kind, e.state) {
                (_, EState::Gone) => {}
                (OKind::Message, s) => {
                    if s == EState::Waiting {
                        waiting.push((e.chat.clone(), e.item.clone()));
                    }
                }
                (OKind::GroupMessage, s) => owed.push(plain(
                    "group-message",
                    &e.to,
                    &e.chat,
                    if s == EState::Waiting {
                        e.item.clone()
                    } else {
                        format!("failed:{}", e.item)
                    },
                )),
                (OKind::Edit | OKind::Reaction, s) => owed.push(plain(
                    if e.kind == OKind::Edit {
                        "edit"
                    } else {
                        "reaction"
                    },
                    &e.to,
                    &e.chat,
                    if s == EState::Failed {
                        format!("failed:{}", e.item)
                    } else {
                        e.item.clone()
                    },
                )),
                (OKind::GroupList, _) => {
                    let v = self.group(&e.item).map_or(0, |g| g.version);
                    let first = self.first.contains(&(e.to.clone(), e.item.clone()));
                    owed.push(plain(
                        "group-list",
                        &e.to,
                        &group_key(&e.item),
                        if first {
                            format!("first:{v}")
                        } else {
                            v.to_string()
                        },
                    ));
                }
                (OKind::GroupLeft, _) => {
                    let (inbox, server) = self.left_cards.get(&e.id).cloned().unwrap_or_default();
                    let mut o = plain("group-left", &e.to, &group_key(&e.item), e.item.clone());
                    o.inbox = Some(inbox);
                    o.server = server;
                    owed.push(o);
                }
                (OKind::OwnCopy, _) => owed.push(Owed {
                    kind: "own-copy".into(),
                    to: None,
                    chat: e.chat.clone(),
                    item: if e.item.contains(':') {
                        e.item.clone()
                    } else {
                        format!("msg:{}", e.item)
                    },
                    since: e.since,
                    inbox: None,
                    server: None,
                }),
            }
        }
        // A group message a server took while the file says `Failed`: the id stands in `Waiting`.
        for id in &self.taken {
            if let Some(chat) = self.chat_of(id)
                && self.file_state_of(&chat, id) == FileState::Failed
            {
                waiting.push((chat, id.clone()));
            }
        }
        for chat in &self.chat_delete {
            owed.push(Owed {
                kind: "chat-delete".into(),
                to: None,
                chat: chat.clone(),
                item: String::new(),
                since: None,
                inbox: None,
                server: None,
            });
        }
        // `Unheard` by inbox name and class, with the post times.
        let keys: BTreeSet<String> = self.last_post.keys().cloned().collect();
        let mut unheard = self.unheard.clone();
        for k in keys {
            let Some((inbox, ..)) = self.inbox_of(&k) else {
                continue;
            };
            for class in Class::ALL {
                let s = self.pace.stored(&k, class, now);
                if s.unheard > 0 || !s.posts.is_empty() {
                    unheard.push(UnheardRow {
                        inbox: inbox.clone(),
                        kind: class.name().into(),
                        unheard: s.unheard,
                        posts: s.posts,
                    });
                }
            }
        }
        Holm3 {
            waiting,
            owed,
            former: self.former.clone(),
            unheard,
            gif_auto: self.gif_auto,
        }
    }

    fn chat_of(&self, id: &str) -> Option<String> {
        self.book
            .0
            .chats
            .iter()
            .find(|(_, l)| l.iter().any(|m| m.id == id))
            .map(|(k, _)| k.clone())
    }

    /// The Book's file form: each own message's state from its items (CHT-041).
    fn file_chats(&self) -> Chats {
        let mut out = self.book.0.clone();
        for (chat, list) in &mut out.chats {
            for m in list.iter_mut() {
                if m.mine {
                    m.state = outbox::file_state(self.own_state(chat, m));
                }
            }
        }
        out
    }

    fn file_state_of(&self, chat: &str, id: &str) -> FileState {
        self.book
            .conversation(chat)
            .and_then(|l| l.iter().find(|m| m.id == id))
            .map_or(FileState::Failed, |m| {
                outbox::file_state(self.own_state(chat, m))
            })
    }

    /// *Message (own)*: the one state from the Outbox entries of this message.
    fn own_state(&self, chat: &str, m: &Message) -> Own {
        let items: Vec<(EState, bool)> = self
            .outbox
            .entries
            .iter()
            .filter(|e| {
                e.item == m.id
                    && matches!(e.kind, OKind::Message | OKind::GroupMessage)
                    && e.state != EState::Gone
            })
            .map(|e| (e.state, e.refused))
            .collect();
        if is_group(chat) {
            let taken = m.state == FileState::Sent || self.taken.contains(&m.id);
            if items.is_empty() {
                return if taken { Own::Sent } else { Own::Failed };
            }
            let states: Vec<EState> = items.iter().map(|(s, _)| *s).collect();
            return outbox::group_state(&states, taken);
        }
        match items.first() {
            Some((EState::Waiting, _)) => Own::Held,
            Some((EState::Posting, _)) => Own::Posting,
            Some((EState::Failed, true)) => Own::Blocked,
            Some(_) => Own::Failed,
            None if m.state == FileState::Sent => Own::Sent,
            None => Own::Failed,
        }
    }

    fn save(&mut self, c: &mut C) {
        c.disarm(TimerKey::Save);
        self.dirty_since = None;
        if !self.loaded() {
            return;
        }
        let chats = self.file_chats();
        let h = self.holm3(c);
        self.in_flight.append(&mut self.after_write);
        self.dirty = false;
        c.emit(Effect::SaveChats(Box::new(chats)));
        c.emit(Effect::SaveHolm3(Box::new(h)));
    }

    /// G1, G4, G5: `holm3.json` first.
    fn save_together(&mut self, c: &mut C) {
        c.disarm(TimerKey::Save);
        self.dirty_since = None;
        let chats = self.file_chats();
        let h = self.holm3(c);
        self.in_flight.append(&mut self.after_write);
        self.dirty = false;
        c.emit(Effect::SaveTogether(Box::new(h), Box::new(chats)));
    }

    fn written(&mut self, c: &mut C, f: File) {
        if f == File::Chats {
            for t in std::mem::take(&mut self.in_flight) {
                c.emit(Effect::Done(t));
            }
        }
        self.disk_answered(c, f);
    }

    fn disk_answered(&mut self, c: &mut C, f: File) {
        match f {
            File::Chats => self.wait_chats = false,
            File::Holm3 => self.wait_holm3 = false,
        }
        if !self.wait_chats && !self.wait_holm3 {
            for id in std::mem::take(&mut self.after_disk) {
                self.emit_post(c, id);
            }
        }
    }

    fn ending(&mut self, c: &mut C) {
        // Posts under way are cancelled; the file is written as under *restart*.
        let ops: Vec<OpId> = self.posts.keys().copied().collect();
        for op in ops {
            c.cancel(op);
        }
        self.posts.clear();
        self.after_disk.clear();
        self.outbox.restart(secs(c));
        if self.loaded() {
            self.save(c);
        }
    }

    fn delete_chat(&mut self, chat: &str) {
        self.book.0.chats.retain(|(k, _)| k != chat);
        self.book.0.unread.retain(|(k, _)| k != chat);
        self.former.retain(|(k, _)| k != chat);
        self.outbox
            .forget(|e| e.chat == chat && e.kind != OKind::OwnCopy);
        self.outbox.sweep();
    }

    /// B6.
    fn removed(&mut self, c: &mut C, key: &str, by_me: bool, name: String) {
        // Only the 1:1 entries of a removed or blocked friend are not needed any more.
        self.outbox
            .forget(|e| !is_group(&e.chat) && e.chat == key && e.kind != OKind::OwnCopy);
        self.outbox.sweep();
        if !self.loaded() {
            if by_me {
                self.chat_delete.retain(|x| x != key);
                self.chat_delete.push(key.to_owned());
                let (keep, drop): (Vec<NoteIn>, Vec<NoteIn>) = std::mem::take(&mut self.side)
                    .into_iter()
                    .partition(|n| n.sender != key);
                self.side = keep;
                for n in drop {
                    c.emit(Effect::Done(n.ticket));
                }
                // Written to `holm3.json` at once.
                let h = self.holm3(c);
                c.emit(Effect::SaveHolm3(Box::new(h)));
            }
            return;
        }
        if by_me {
            self.delete_chat(key);
            if self.open.as_deref() == Some(key) {
                self.open = None;
            }
        } else if self.book.conversation(key).is_some() {
            self.former.retain(|(k, _)| k != key);
            self.former.push((key.to_owned(), name));
        }
        self.save(c);
    }

    fn friends(&mut self, c: &mut C, s: Snapshot) {
        self.friends_in(c, s);
        self.seal_gifs(c);
    }

    fn friends_in(&mut self, c: &mut C, s: Snapshot) {
        let first = self.snap.is_none();
        let gone: Vec<(String, String)> = self
            .snap
            .as_ref()
            .map(|old| {
                old.friends
                    .iter()
                    .filter(|f| !s.friends.iter().any(|n| n.key == f.key))
                    .map(|f| (f.key.clone(), f.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        // Adding the person again removes the `Former` entry.
        let before = self.former.len();
        self.former
            .retain(|(k, _)| !s.friends.iter().any(|f| f.key == *k));
        let mut changed = before != self.former.len();
        for (k, n) in gone {
            if self.book.conversation(&k).is_some() && !self.former.iter().any(|(x, _)| *x == k) {
                self.former.push((k, n));
                changed = true;
            }
        }
        self.snap = Some(s);
        if changed && self.loaded() {
            self.mark(c);
        }
        if first {
            self.ready(c);
        }
    }

    /// B5.
    fn identity(&mut self, c: &mut C, key: &str) {
        if let Some(s) = self.snap.as_mut() {
            s.own_key = key.to_owned();
        }
        self.orphan_line = self
            .book
            .0
            .groups
            .iter()
            .filter(|g| !g.members.iter().any(|m| m.key == key))
            .map(|g| g.id.clone())
            .collect();
        if self.loaded() {
            // Sealed again under the new key.
            self.mark(c);
        }
    }

    // ------------------------------------------------------------------ Outbox (O1 to O8)

    /// P2: the line of a box that is `Off`.
    fn box_off(&self, chat: &str) -> Option<&'static str> {
        if !self.loaded() {
            return Some(match self.load {
                Load::Bad => "Holm can't read your chats. The old file is kept.",
                _ => "Your chats aren't open yet.",
            });
        }
        if !self.beam {
            return Some("Turn on Beam to send messages");
        }
        if is_group(chat) {
            let id = group_id(chat);
            let Some(g) = self.group(id) else {
                return Some("Nobody else is left in this group.");
            };
            if self.orphan_line.contains(id) || !g.members.iter().any(|m| m.key == self.me()) {
                return Some(
                    "You have a new identity. A member has to add you to this group again.",
                );
            }
            if !g.members.iter().any(|m| m.key != self.me()) {
                return Some("Nobody else is left in this group.");
            }
            return None;
        }
        if self.friend(chat).is_none() {
            return Some("You're no longer friends.");
        }
        None
    }

    fn receivers(&self, chat: &str) -> Vec<String> {
        if !is_group(chat) {
            return vec![chat.to_owned()];
        }
        let me = self.me();
        self.group(group_id(chat))
            .map(|g| {
                g.members
                    .iter()
                    .filter(|m| m.key != me)
                    .map(|m| m.key.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn copies(&self) -> bool {
        self.snap.as_ref().is_some_and(|s| s.copies)
    }

    /// O1.
    fn send(&mut self, c: &mut C, chat: &str, text: &str) {
        if !self.loaded() {
            return;
        }
        let Some(clean) = holm_wire::chat::clean(text) else {
            return;
        };
        let now = secs(c);
        let off = self.box_off(chat).is_some();
        let pieces: Vec<(String, Option<String>)> = match holm_wire::chat::typed_gif(clean.trim()) {
            Some(link) => {
                self.gifs.remember(c, &link);
                vec![(link.clone(), Some(link))]
            }
            None => holm_wire::chat::split(&clean)
                .into_iter()
                .map(|p| (p, None))
                .collect(),
        };
        let group = is_group(chat);
        let me = self.me().to_owned();
        let mut asked = BTreeSet::new();
        for (text, gif) in pieces {
            let id = self.fresh_id(c);
            let m = Message {
                id: id.clone(),
                mine: true,
                text,
                sent: now,
                state: FileState::Failed,
                my_reaction: None,
                their_reaction: None,
                gif,
                sender_key: group.then(|| me.clone()),
                sender_name: None,
                group_reactions: None,
                edited: false,
            };
            c.emit(Effect::MessageCounted);
            // Own waiting messages never go for the limit; a new own message is placed last by its time.
            let busy: BTreeSet<String> = self.busy_ids(chat);
            self.book.place(chat, m, true, &|i| busy.contains(i));
            if off {
                continue;
            }
            let kind = if group {
                OKind::GroupMessage
            } else {
                OKind::Message
            };
            for to in self.receivers(chat) {
                self.outbox.add(kind, &to, chat, &id, now);
                if asked.insert(to.clone()) {
                    self.ask_once(c, &to, now);
                }
            }
            if self.copies() {
                self.outbox.add(OKind::OwnCopy, OWN, chat, &id, now);
            }
        }
        self.save(c);
    }

    fn busy_ids(&self, chat: &str) -> BTreeSet<String> {
        self.outbox
            .entries
            .iter()
            .filter(|e| e.chat == chat && matches!(e.state, EState::Waiting | EState::Posting))
            .map(|e| e.item.clone())
            .collect()
    }

    /// O4: one ask when an entry is made for a friend whose `unheard` is above 0.
    fn ask_once(&mut self, c: &mut C, to: &str, now: i64) {
        if self.friend(to).is_none() || self.capped.contains(to) {
            return;
        }
        if Class::ALL
            .into_iter()
            .any(|cl| self.pace.unheard(to, cl, now) > 0)
        {
            c.emit(Effect::WantsToKnow {
                key: to.to_owned(),
                waiting: false,
                after_run: false,
            });
        }
    }

    /// O3: what may leave now, and the `Pace` timer.
    fn pump(&mut self, c: &mut C) {
        if !self.loaded() || self.snap.is_none() {
            return;
        }
        let now = secs(c);
        self.outbox.expire(now);
        let (due, next) = {
            let State {
                outbox,
                pace,
                book,
                taken,
                first,
                ..
            } = self;
            let taken_fn = |item: &str| -> bool {
                // Copies of edits, reactions, groups and leavings go at once.
                item.contains(':')
                    || taken.contains(item)
                    || book
                        .0
                        .chats
                        .iter()
                        .flat_map(|(_, l)| l)
                        .any(|m| m.id == item && m.mine && m.state == FileState::Sent)
            };
            let first_fn = |member: &str, chat: &str| {
                first.contains(&(member.to_owned(), group_id(chat).to_owned()))
            };
            outbox.due(pace, now, &taken_fn, &first_fn)
        };
        let mut disk = false;
        for id in due {
            let Some(e) = self.outbox.get(id).cloned() else {
                continue;
            };
            // O2: the server check of `friends.md` S2 on the receiver's card.
            if e.to != OWN && e.kind != OKind::GroupLeft {
                match self.inbox_of(&e.to) {
                    None => {
                        self.outbox.forget(|x| x.id == id);
                        disk = true;
                        continue;
                    }
                    Some((_, _, false, _)) => {
                        self.outbox.refuse(id, now);
                        disk = true;
                        continue;
                    }
                    Some((_, _, _, true)) => {
                        let name = self.name_of(&e.to);
                        self.fail_lines
                            .insert(e.item.clone(), format!("{name} must send you a new code."));
                        self.outbox.refuse(id, now);
                        if let Some(x) = self.outbox.get_mut(id) {
                            x.refused = false;
                        }
                        disk = true;
                        continue;
                    }
                    Some(_) => {}
                }
            }
            let is_msg = matches!(e.kind, OKind::Message | OKind::GroupMessage);
            if is_msg {
                self.week_rule(c, &e);
            }
            let op = c.next_op();
            self.outbox.start(id, op.0, &mut self.pace, now);
            self.posts.insert(op, id);
            if is_msg {
                // The post starts only when the disk has answered for the files that hold the message.
                self.after_disk.push(id);
                disk = true;
            } else {
                self.emit_post(c, id);
            }
        }
        if disk {
            self.wait_chats = true;
            self.wait_holm3 = true;
            self.save(c);
        }
        let retry = self
            .outbox
            .entries
            .iter()
            .filter(|e| e.state == EState::Retrying)
            .map(|e| e.not_before)
            .min();
        match [next, retry].into_iter().flatten().min() {
            Some(t) => {
                let d = at_secs(c, t);
                c.arm(TimerKey::Pace, d);
            }
            None => c.disarm(TimerKey::Pace),
        }
        self.wait_asks(c, now);
    }

    /// O4 `waiting: true` / `false` as a friend goes into and out of being held by the cap.
    fn wait_asks(&mut self, c: &mut C, now: i64) {
        let entries: Vec<(String, Class)> = self
            .outbox
            .entries
            .iter()
            .filter(|e| e.state == EState::Waiting && e.to != OWN)
            .filter_map(|e| Some((e.to.clone(), e.kind.class()?)))
            .collect();
        let mut held = BTreeSet::new();
        for (to, class) in entries {
            if self.friend(&to).is_some() && self.pace.check(&to, class, now) == Err(Wait::Cap) {
                held.insert(to);
            }
        }
        for k in held.difference(&self.capped) {
            c.emit(Effect::WantsToKnow {
                key: k.clone(),
                waiting: true,
                after_run: false,
            });
        }
        for k in self.capped.difference(&held) {
            c.emit(Effect::WantsToKnow {
                key: k.clone(),
                waiting: false,
                after_run: false,
            });
        }
        self.capped = held;
    }

    /// O2: a message more than 604,800 s old goes with the present time; 1:1 under a fresh id.
    fn week_rule(&mut self, c: &mut C, e: &outbox::Entry) {
        let now = secs(c);
        let Some(sent) = self
            .book
            .conversation(&e.chat)
            .and_then(|l| l.iter().find(|m| m.id == e.item))
            .map(|m| m.sent)
        else {
            return;
        };
        if now - sent <= WEEK {
            return;
        }
        let same: Vec<String> = self
            .book
            .conversation(&e.chat)
            .map(|l| {
                l.iter()
                    .filter(|m| m.mine && m.sent == sent)
                    .map(|m| m.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for old in same {
            // Every other waiting piece of the same text (same receiver, same time) takes the new time too.
            let waits = self
                .outbox
                .entries
                .iter()
                .any(|x| x.item == old && x.to == e.to && x.state == EState::Waiting);
            if !waits && old != e.item {
                continue;
            }
            let new = if is_group(&e.chat) {
                old.clone()
            } else {
                self.fresh_id(c)
            };
            let list = self.book.conversation_mut(&e.chat);
            if let Some(i) = list.iter().position(|m| m.id == old) {
                let mut m = list.remove(i);
                m.id = new.clone();
                m.sent = now;
                list.push(m);
            }
            if is_group(&e.chat) {
                continue;
            }
            for x in &mut self.outbox.entries {
                if x.item == old {
                    x.item = new.clone();
                }
                if x.item == format!("edit:{old}") {
                    x.item = format!("edit:{new}");
                }
                if x.item == format!("react:{old}") {
                    x.item = format!("react:{new}");
                }
            }
        }
        self.dirty = true;
    }

    fn name_of(&self, key: &str) -> String {
        if let Some(f) = self.friend(key) {
            return f.name.clone();
        }
        if let Some((_, n)) = self.former.iter().find(|(k, _)| k == key)
            && !n.is_empty()
        {
            return n.clone();
        }
        if let Some(m) = self
            .book
            .0
            .groups
            .iter()
            .flat_map(|g| &g.members)
            .find(|m| m.key == key)
        {
            return m.name.clone();
        }
        let short: String = key.chars().take(8).collect();
        format!("{short}…")
    }

    /// Builds the note at the moment of sending, from what the Book says then (`architecture.md` 7.1).
    fn emit_post(&mut self, c: &mut C, id: u64) {
        let Some(e) = self.outbox.get(id).cloned() else {
            return;
        };
        if e.state != EState::Posting {
            return;
        }
        let Some(op) = e.op.map(OpId) else { return };
        let Some(snap) = self.snap.clone() else {
            return;
        };
        let now = secs(c);
        let msg = self
            .book
            .conversation(&e.chat)
            .and_then(|l| l.iter().find(|m| m.id == e.item))
            .cloned();
        let gid = group_id(&e.chat).to_owned();
        let group = is_group(&e.chat);
        let base = |k: Kind, t: i64| Note {
            k,
            f: snap.own_name.clone(),
            t,
            b: Some("holm".into()),
            ..Note::default()
        };
        let mut notes: Vec<Note> = Vec::new();
        match e.kind {
            OKind::Message | OKind::GroupMessage | OKind::Edit | OKind::Reaction => {
                let Some(m) = msg else {
                    self.outbox.forget(|x| x.id == id);
                    return;
                };
                let now_or_sent = if now - m.sent > WEEK { now } else { m.sent };
                let mut n = match e.kind {
                    OKind::Message | OKind::GroupMessage => {
                        let mut n = base(
                            if group { Kind::GroupChat } else { Kind::Chat },
                            now_or_sent,
                        );
                        n.m = Some(b64(&m.text));
                        n.g = m.gif.is_some().then_some(true);
                        n
                    }
                    OKind::Edit => {
                        let mut n = base(
                            if group {
                                Kind::GroupChatEdit
                            } else {
                                Kind::ChatEdit
                            },
                            now,
                        );
                        n.m = Some(b64(&m.text));
                        n
                    }
                    _ => {
                        let mut n = base(if group { Kind::GroupReact } else { Kind::React }, now);
                        n.m = m.my_reaction.as_deref().map(b64);
                        n
                    }
                };
                n.i = Some(m.id.clone());
                if group {
                    n.e = Some(gid.clone());
                }
                notes.push(n);
            }
            OKind::GroupList => {
                let Some(g) = self.group(&e.item) else {
                    self.outbox.forget(|x| x.id == id);
                    return;
                };
                for p in holm_wire::group::write_parts(&groups::as_list(g)) {
                    let mut n = base(Kind::GroupInvite, now);
                    n.e = Some(g.id.clone());
                    n.m = Some(b64(&p));
                    notes.push(n);
                }
            }
            OKind::GroupLeft => {
                let mut n = base(Kind::GroupLeave, now);
                n.e = Some(e.item.clone());
                notes.push(n);
            }
            OKind::OwnCopy => notes.extend(self.echo(&e, &base, now)),
        }
        let (inbox, server) = if e.to == OWN {
            (snap.own_inbox.clone(), snap.own_server.clone())
        } else if e.kind == OKind::GroupLeft {
            self.left_cards.get(&id).cloned().unwrap_or_default()
        } else {
            let (i, s, ..) = self.inbox_of(&e.to).unwrap_or_default();
            (i, s)
        };
        let friend = self.friend(&e.to).is_some();
        let class = if e.to == OWN { None } else { e.kind.class() };
        for note in notes {
            c.emit(Effect::Post {
                op,
                to: e.to.clone(),
                inbox: inbox.clone(),
                server: server.clone(),
                note: Box::new(note),
                class,
                friend_on_relay: friend && server.is_none(),
            });
        }
        c.arm(TimerKey::Try(id), after_ms(c, 30_000));
        if e.to != OWN {
            self.last_post.insert(e.to.clone(), now);
            if friend {
                // O4: 12 s after the last post of a run.
                self.ask_at.insert(e.to.clone(), now + ASK_AFTER);
                let first = self
                    .ask_at
                    .values()
                    .min()
                    .copied()
                    .unwrap_or(now + ASK_AFTER);
                let d = at_secs(c, first);
                c.arm(TimerKey::Ask, d);
            }
        }
    }

    /// O7: the echo of an own action (`formats-notes.md` 5 item 9).
    fn echo(&self, e: &outbox::Entry, base: &dyn Fn(Kind, i64) -> Note, now: i64) -> Vec<Note> {
        let (what, id) = e.item.split_once(':').unwrap_or(("msg", e.item.as_str()));
        let group = is_group(&e.chat);
        let msg = self
            .book
            .conversation(&e.chat)
            .and_then(|l| l.iter().find(|m| m.id == id));
        let mut n = match (what, msg) {
            ("msg", Some(m)) => {
                let t = if now - m.sent > WEEK { now } else { m.sent };
                let mut n = base(if group { Kind::GroupChat } else { Kind::Chat }, t);
                n.m = Some(b64(&m.text));
                n.i = Some(m.id.clone());
                n.g = m.gif.is_some().then_some(true);
                n
            }
            ("edit", Some(m)) => {
                let mut n = base(
                    if group {
                        Kind::GroupChatEdit
                    } else {
                        Kind::ChatEdit
                    },
                    now,
                );
                n.m = Some(b64(&m.text));
                n.i = Some(m.id.clone());
                n
            }
            ("react", Some(m)) => {
                let mut n = base(if group { Kind::GroupReact } else { Kind::React }, now);
                n.m = m.my_reaction.as_deref().map(b64);
                n.i = Some(m.id.clone());
                n
            }
            ("group", _) => {
                let Some(g) = self.group(id) else {
                    return Vec::new();
                };
                return holm_wire::group::write_parts(&groups::as_list(g))
                    .into_iter()
                    .map(|p| {
                        let mut n = base(Kind::GroupInvite, now);
                        n.e = Some(g.id.clone());
                        n.m = Some(b64(&p));
                        n
                    })
                    .collect();
            }
            ("leave", _) => {
                let mut n = base(Kind::GroupLeave, now);
                n.e = Some(id.to_owned());
                return vec![n];
            }
            _ => return Vec::new(),
        };
        if group {
            n.e = Some(group_id(&e.chat).to_owned());
        } else {
            n.c = Some(e.chat.clone());
        }
        vec![n]
    }

    /// An answer to a post, or the 30 s `Try` timer (as `Failed`).
    fn answer(&mut self, c: &mut C, op: OpId, a: outbox::Answer) {
        let now = secs(c);
        let Some(entry) = self.posts.get(&op).copied() else {
            return;
        };
        if a == outbox::Answer::Posted
            && let Some(emoji) = self.reacted_ops.remove(&op)
        {
            c.emit(Effect::Popout {
                kind: PopKind::ChatReacted,
                text: format!("Reacted {emoji}"),
                secs: 2,
            });
        }
        let cut = self.outbox.cut_off;
        let done = self.outbox.answer(op.0, a, &mut self.pace, now);
        // A message that failed on its timer keeps the op for a late `Posted` (O2).
        let keep = matches!(&done, Done::MessageFailed(_)) && !cut;
        if !keep {
            self.posts.remove(&op);
        }
        c.disarm(TimerKey::Try(entry));
        match done {
            Done::Delivered(e) => {
                if matches!(e.kind, OKind::Message | OKind::GroupMessage) {
                    if e.kind == OKind::GroupMessage {
                        self.taken.insert(e.item.clone());
                    } else {
                        self.set_file_state(&e.chat, &e.item, FileState::Sent);
                    }
                    self.outbox.taken(&e.item, now);
                    self.fail_lines.remove(&e.item);
                    self.posts.remove(&op);
                }
                if e.kind == OKind::GroupList {
                    self.first.remove(&(e.to.clone(), e.item.clone()));
                }
                if e.kind == OKind::GroupLeft {
                    self.left_cards.remove(&e.id);
                }
                self.outbox.sweep();
                if matches!(e.kind, OKind::Message | OKind::GroupMessage) {
                    self.save(c);
                } else {
                    self.mark(c);
                }
            }
            Done::MessageFailed(e) => {
                if cut {
                    self.fail_lines.insert(
                        e.item.clone(),
                        "The relay isn't letting messages from this network through.".into(),
                    );
                }
                if a == outbox::Answer::Failed && !cut && e.to != OWN {
                    c.emit(Effect::SendFailed(e.to.clone()));
                }
                // Every later waiting piece of the same text (same receiver, same time) fails with it.
                if e.kind == OKind::Message {
                    let sent = self
                        .book
                        .conversation(&e.chat)
                        .and_then(|l| l.iter().find(|m| m.id == e.item))
                        .map(|m| m.sent);
                    if let Some(sent) = sent {
                        let ids: BTreeSet<String> = self
                            .book
                            .conversation(&e.chat)
                            .map(|l| {
                                l.iter()
                                    .filter(|m| m.mine && m.sent == sent)
                                    .map(|m| m.id.clone())
                                    .collect()
                            })
                            .unwrap_or_default();
                        for x in &mut self.outbox.entries {
                            if x.to == e.to
                                && x.kind == OKind::Message
                                && x.state == EState::Waiting
                                && ids.contains(&x.item)
                            {
                                x.state = EState::Failed;
                            }
                        }
                    }
                }
                self.save(c);
            }
            Done::GaveUp(_) | Done::Again(_) => self.mark(c),
            Done::Nothing => {}
        }
    }

    fn set_file_state(&mut self, chat: &str, id: &str, s: FileState) {
        if let Some(m) = self
            .book
            .conversation_mut(chat)
            .iter_mut()
            .find(|m| m.id == id)
        {
            m.state = s;
        }
    }

    fn asks(&mut self, c: &mut C) {
        let now = secs(c);
        let due: Vec<String> = self
            .ask_at
            .iter()
            .filter(|(_, t)| **t <= now)
            .map(|(k, _)| k.clone())
            .collect();
        for k in due {
            self.ask_at.remove(&k);
            let more = self
                .outbox
                .entries
                .iter()
                .any(|e| e.to == k && e.state == EState::Posting);
            let heard = self
                .heard_at
                .get(&k)
                .is_some_and(|h| self.last_post.get(&k).is_none_or(|p| h >= p));
            if !more && !heard && !self.capped.contains(&k) {
                c.emit(Effect::WantsToKnow {
                    key: k,
                    waiting: false,
                    after_run: true,
                });
            }
        }
        if let Some(t) = self.ask_at.values().min().copied() {
            let d = at_secs(c, t);
            c.arm(TimerKey::Ask, d);
        }
    }

    /// O5: a click on a failed message.
    fn retry(&mut self, c: &mut C, chat: &str, id: &str) {
        if self.box_off(chat).is_some() {
            return;
        }
        let now = secs(c);
        let Some(list) = self.book.conversation(chat) else {
            return;
        };
        let Some(i) = list.iter().position(|m| m.id == id) else {
            return;
        };
        let sent = list[i].sent;
        // It and the failed own messages directly after it with its time.
        let mut ids = vec![list[i].id.clone()];
        for m in &list[i + 1..] {
            if !(m.mine && m.sent == sent) {
                break;
            }
            if matches!(
                self.own_state(chat, m),
                Own::Failed | Own::Partly | Own::Blocked
            ) {
                ids.push(m.id.clone());
            }
        }
        let group = is_group(chat);
        for id in ids {
            self.fail_lines.remove(&id);
            self.outbox.retry(&id, now);
            let live = self.outbox.entries.iter().any(|e| {
                e.item == id
                    && matches!(e.kind, OKind::Message | OKind::GroupMessage)
                    && e.state != EState::Gone
            });
            if !live {
                let failed = self
                    .book
                    .conversation(chat)
                    .and_then(|l| l.iter().find(|m| m.id == id))
                    .is_some_and(|m| m.mine && self.own_state(chat, m) == Own::Failed);
                if failed {
                    // A failed message with no entry (after a restart, or from old Holm): owed to every receiver.
                    let kind = if group {
                        OKind::GroupMessage
                    } else {
                        OKind::Message
                    };
                    for to in self.receivers(chat) {
                        self.outbox.add(kind, &to, chat, &id, now);
                    }
                }
            }
            if self.copies() {
                let msg = id.clone();
                self.outbox
                    .forget(|e| e.kind == OKind::OwnCopy && e.item == msg);
                self.outbox.sweep();
                self.outbox.add(OKind::OwnCopy, OWN, chat, &id, now);
            }
        }
        self.save(c);
    }

    /// O6: an edit.
    fn edit(&mut self, c: &mut C, chat: &str, id: &str, text: &str) {
        if self.box_off(chat).is_some() {
            return;
        }
        // Empty after cleaning: nothing, the edit stays open.
        let Some(clean) = holm_wire::chat::clean(text) else {
            return;
        };
        if clean.len() > holm_wire::chat::MAX_BYTES
            || clean.matches('\n').count() > holm_wire::chat::MAX_BREAKS
        {
            self.edit_line = Some("Too long".into());
            return;
        }
        let ok = self
            .book
            .conversation(chat)
            .and_then(|l| l.iter().find(|m| m.id == id))
            .is_some_and(|m| self.can_edit(chat, m));
        if !ok {
            return;
        }
        self.editing = None;
        self.edit_line = None;
        let Some(m) = self
            .book
            .conversation_mut(chat)
            .iter_mut()
            .find(|m| m.id == id)
        else {
            return;
        };
        if m.text == clean {
            return;
        }
        m.text = clean;
        m.edited = true;
        self.owe_small(c, chat, id, OKind::Edit, "edit");
    }

    fn owe_small(&mut self, c: &mut C, chat: &str, id: &str, kind: OKind, copy: &str) {
        let now = secs(c);
        for to in self.receivers(chat) {
            self.outbox.add(kind, &to, chat, id, now);
        }
        if self.copies() {
            let item = format!("{copy}:{id}");
            self.outbox
                .forget(|e| e.kind == OKind::OwnCopy && e.item == item);
            self.outbox.sweep();
            let cid = self.outbox.add(OKind::OwnCopy, OWN, chat, &item, now);
            if let Some(e) = self.outbox.get_mut(cid) {
                e.since = Some(now);
            }
        }
        self.mark(c);
    }

    /// O6: a reaction; choosing mine again, or `None`, takes it away.
    fn react(&mut self, c: &mut C, chat: &str, id: &str, emoji: Option<String>) -> bool {
        if self.box_off(chat).is_some() {
            return false;
        }
        let me = self.me().to_owned();
        let group = is_group(chat);
        let Some(m) = self
            .book
            .conversation_mut(chat)
            .iter_mut()
            .find(|m| m.id == id)
        else {
            return false;
        };
        let new = match emoji {
            Some(e) => reactions::toggle(m.my_reaction.as_deref(), &e),
            None => None,
        };
        if new == m.my_reaction {
            return false;
        }
        m.my_reaction = new.clone();
        if group {
            let r = m.group_reactions.get_or_insert_with(Vec::new);
            r.retain(|(k, _)| *k != me);
            if let Some(e) = new {
                r.push((me, e));
            }
        }
        self.owe_small(c, chat, id, OKind::Reaction, "react");
        true
    }

    // ------------------------------------------------------------------ Groups (G1 to G5)

    /// G1.
    fn new_group(&mut self, c: &mut C, name: &str, members: &[String]) {
        if !self.loaded() || self.book.0.groups.len() >= holm_data::chats::MAX_GROUPS {
            return;
        }
        let Some(name) = holm_base::text::clean_line(name, 40) else {
            return;
        };
        let Some(snap) = self.snap.clone() else {
            return;
        };
        let mut list = vec![Member {
            key: snap.own_key.clone(),
            name: snap.own_name.clone(),
            topic: snap.own_inbox.clone(),
            server: snap.own_server.clone(),
        }];
        for k in members {
            if list.len() >= groups::MAX_NEW {
                break;
            }
            if let Some(f) = self.friend(k)
                && !list.iter().any(|m| m.key == *k)
            {
                list.push(Member {
                    key: f.key.clone(),
                    name: f.name.clone(),
                    topic: f.inbox.clone(),
                    server: f.server.clone(),
                });
            }
        }
        if list.len() < 2 {
            return;
        }
        let id = self.fresh_id(c);
        let g = Group {
            id: id.clone(),
            name: name.clone(),
            color: Some(group_colour(&name).to_owned()),
            version: 1,
            members: list,
            gone: Vec::new(),
            created: secs(c),
        };
        if !groups::fits(&groups::as_list(&g)) {
            return;
        }
        self.book.0.groups.push(g);
        self.book.conversation_mut(&group_key(&id));
        self.owe_list(c, &id, None);
        self.copy_of(c, &group_key(&id), &format!("group:{id}"));
        self.groups_changed(c);
        self.save_together(c);
        self.open_chat(group_key(&id));
    }

    fn copy_of(&mut self, c: &C, chat: &str, item: &str) {
        if self.copies() {
            let now = secs(c);
            let cid = self.outbox.add(OKind::OwnCopy, OWN, chat, item, now);
            if let Some(e) = self.outbox.get_mut(cid) {
                e.since = Some(now);
            }
        }
    }

    /// G2: every member is owed the newest list; `first` for new members.
    fn owe_list(&mut self, c: &C, id: &str, added: Option<&str>) {
        let now = secs(c);
        for to in self.receivers(&group_key(id)) {
            if added.is_none_or(|a| a == to) {
                self.first.insert((to.clone(), id.to_owned()));
            }
            self.outbox
                .add(OKind::GroupList, &to, &group_key(id), id, now);
        }
    }

    /// G4.
    fn add_member(&mut self, c: &mut C, id: &str, key: &str) {
        if self.box_off(&group_key(id)).is_some() {
            return;
        }
        let Some(f) = self.friend(key).cloned() else {
            return;
        };
        let Some(g) = self.book.0.groups.iter_mut().find(|g| g.id == id) else {
            return;
        };
        if !groups::may_add(g, key) {
            return;
        }
        let mut next = g.clone();
        next.members.push(Member {
            key: f.key.clone(),
            name: f.name.clone(),
            topic: f.inbox.clone(),
            server: f.server.clone(),
        });
        next.version += 1;
        if !groups::fits(&groups::as_list(&next)) {
            return;
        }
        *g = next;
        self.owe_list(c, id, Some(key));
        self.copy_of(c, &group_key(id), &format!("group:{id}"));
        self.groups_changed(c);
        self.save_together(c);
    }

    /// G5; `tell` false for a `group-leave` from an own computer.
    fn leave(&mut self, c: &mut C, id: &str, tell: bool) {
        if !self.loaded() {
            return;
        }
        let Some(g) = self.group(id).cloned() else {
            return;
        };
        let now = secs(c);
        let chat = group_key(id);
        self.outbox
            .forget(|e| e.chat == chat && e.kind != OKind::OwnCopy);
        self.outbox.sweep();
        if tell {
            let me = self.me().to_owned();
            for m in g.members.iter().filter(|m| m.key != me) {
                let eid = self.outbox.add(OKind::GroupLeft, &m.key, &chat, id, now);
                self.left_cards
                    .insert(eid, (m.topic.clone(), m.server.clone()));
            }
            self.copy_of(c, &chat, &format!("leave:{id}"));
        }
        groups::leave(&mut self.book.0.groups, &mut self.book.0.left, id);
        self.book.0.chats.retain(|(k, _)| *k != chat);
        self.book.0.unread.retain(|(k, _)| *k != chat);
        if self.open.as_deref() == Some(chat.as_str()) {
            self.open = None;
        }
        self.groups_changed(c);
        self.save_together(c);
    }

    // ------------------------------------------------------------------ Inbox (I1 to I9)

    fn note_in(&mut self, c: &mut C, n: NoteIn, replay: bool) {
        if !self.loaded() || self.snap.is_none() {
            // B3: the side list; a note past its limit is held but not kept, and comes again.
            c.emit(Effect::Hold(n.ticket));
            if self.side.len() < SIDE_MAX {
                self.side.push(n);
            }
            return;
        }
        if self.blocked(&n.sender) {
            return c.emit(Effect::Drop(n.ticket));
        }
        let own = n.sender == self.me();
        let friend = self.friend(&n.sender).is_some();
        let t = shown_time(n.body.time, n.arrival, own);
        if friend && sign_of_life(n.kind, n.relay_age, true) {
            c.emit(Effect::ChatHeard(n.sender.clone()));
        }
        let group = n.body.group.clone();
        // Open point 6: a member who is not a friend is heard by any note that opens and is not `waited`.
        if !friend && !own && !n.waited && group.as_ref().is_some_and(|g| self.member(g, &n.sender))
        {
            let now = secs(c);
            self.pace.heard(&n.sender, now);
            self.heard_at.insert(n.sender.clone(), now);
            self.outbox.wake(now, Some(&n.sender));
        }
        let stranger = if friend || own {
            Effect::Done(n.ticket)
        } else {
            Effect::Drop(n.ticket)
        };
        let changed = match n.kind {
            Kind::Chat => {
                let conv = if own {
                    match n.body.c.as_deref() {
                        Some(k) if self.friend(k).is_some() => k.to_owned(),
                        _ => return c.emit(Effect::Done(n.ticket)),
                    }
                } else if friend {
                    n.sender.clone()
                } else {
                    return c.emit(Effect::Drop(n.ticket));
                };
                if own {
                    let now = secs(c);
                    self.pace.copy_seen(&conv, Class::Msg, n.body.time, now);
                }
                self.place_in(c, &conv, &n, t, own, None, replay)
            }
            Kind::GroupChat => {
                let Some(gid) = group else {
                    return c.emit(stranger);
                };
                if self.book.0.left.contains(&gid) {
                    return c.emit(stranger);
                }
                if self.group(&gid).is_none() {
                    // I8: held until its list comes, at most 10 minutes and 64 notes.
                    c.emit(Effect::Hold(n.ticket));
                    if self.held_group.len() >= HELD_MAX {
                        let old = self.held_group.remove(0);
                        self.release(c, old.ticket, &old.sender);
                    }
                    self.held_group.push(n);
                    self.arm_old(c);
                    return;
                }
                if !own && !self.member(&gid, &n.sender) {
                    return c.emit(stranger);
                }
                if own {
                    let now = secs(c);
                    for k in self.receivers(&group_key(&gid)) {
                        self.pace.copy_seen(&k, Class::Group, n.body.time, now);
                    }
                }
                let name = (!own).then(|| self.sender_name(&gid, &n.sender, &n.body.name));
                self.place_in(c, &group_key(&gid), &n, t, own, name, replay)
            }
            Kind::React | Kind::GroupReact => match self.conv_of(&n, own, friend) {
                Ok(conv) => self.react_in(c, &conv, &n, own, replay),
                Err(e) => return c.emit(*e),
            },
            Kind::ChatEdit | Kind::GroupChatEdit => {
                let conv = match self.conv_of(&n, own, friend) {
                    Ok(k) => k,
                    Err(e) => return c.emit(*e),
                };
                let (Some(id), Some(text)) = (n.body.id.as_deref(), n.body.text.clone()) else {
                    return c.emit(Effect::Done(n.ticket));
                };
                let sender = n.sender.clone();
                match self
                    .book
                    .conversation_mut(&conv)
                    .iter_mut()
                    .find(|m| m.id == id)
                {
                    Some(m)
                        if may_edit(m.mine, m.sender_key.as_deref(), &sender, own)
                            && m.text != text =>
                    {
                        m.text = text;
                        m.edited = true;
                        true
                    }
                    _ => false,
                }
            }
            Kind::GroupInvite => return self.list_part(c, n, own, friend),
            Kind::GroupLeave => {
                let Some(gid) = group else {
                    return c.emit(stranger);
                };
                if own {
                    self.leave(c, &gid, false);
                    return c.emit(Effect::Done(n.ticket));
                }
                if !self.member(&gid, &n.sender) {
                    return c.emit(stranger);
                }
                let sender = n.sender.clone();
                let left = self
                    .book
                    .0
                    .groups
                    .iter_mut()
                    .find(|g| g.id == gid)
                    .is_some_and(|g| groups::member_left(g, &sender));
                if left {
                    let chat = group_key(&gid);
                    self.outbox.forget(|e| e.chat == chat && e.to == sender);
                    self.outbox.sweep();
                    self.groups_changed(c);
                }
                left
            }
            _ => return c.emit(stranger),
        };
        if changed {
            self.after_write.push(n.ticket);
            self.mark(c);
        } else {
            c.emit(stranger);
        }
    }

    fn member(&self, gid: &str, key: &str) -> bool {
        self.group(gid)
            .is_some_and(|g| g.members.iter().any(|m| m.key == key))
    }

    /// I3: my name for a friend, else the member entry's, else the note's `F`.
    fn sender_name(&self, gid: &str, key: &str, f: &str) -> String {
        if let Some(fr) = self.friend(key) {
            return fr.name.clone();
        }
        if let Some(m) = self
            .group(gid)
            .and_then(|g| g.members.iter().find(|m| m.key == key))
        {
            return m.name.clone();
        }
        f.to_owned()
    }

    /// The conversation a reaction or edit names; `Err` carries the ticket's answer.
    fn conv_of(&self, n: &NoteIn, own: bool, friend: bool) -> Result<String, Box<Effect>> {
        let refuse = Box::new(if friend || own {
            Effect::Done(n.ticket)
        } else {
            Effect::Drop(n.ticket)
        });
        if let Some(gid) = n.body.group.as_deref() {
            if self.group(gid).is_none() || (!own && !self.member(gid, &n.sender)) {
                return Err(refuse);
            }
            return Ok(group_key(gid));
        }
        if own {
            return match n.body.c.as_deref() {
                Some(k) if self.friend(k).is_some() => Ok(k.to_owned()),
                _ => Err(refuse),
            };
        }
        if friend {
            Ok(n.sender.clone())
        } else {
            Err(refuse)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_in(
        &mut self,
        c: &mut C,
        conv: &str,
        n: &NoteIn,
        t: i64,
        own: bool,
        name: Option<String>,
        replay: bool,
    ) -> bool {
        let (Some(id), Some(text)) = (n.body.id.clone(), n.body.text.clone()) else {
            return false;
        };
        // F1: a received GIF that fails the check shows as plain text and is never loaded.
        let gif = if n.body.gif {
            holm_wire::chat::gif_link(&text)
        } else {
            None
        };
        if let Some(l) = &gif {
            self.gifs.remember(c, l);
        }
        let group = is_group(conv);
        let m = Message {
            id: id.clone(),
            mine: own,
            text: text.clone(),
            sent: t,
            state: if own {
                FileState::Sent
            } else {
                FileState::Received
            },
            my_reaction: None,
            their_reaction: None,
            gif: gif.clone(),
            sender_key: group.then(|| n.sender.clone()),
            sender_name: name.clone(),
            group_reactions: None,
            edited: false,
        };
        let seen = self.seen(conv);
        let busy = self.busy_ids(conv);
        if self.book.place(conv, m, seen, &|i| busy.contains(i)) == Placed::Repeat {
            return false;
        }
        if !own && !replay {
            if n.waited {
                self.caught_up.push((conv.to_owned(), id));
            } else {
                self.card_for(c, conv, &n.sender, name.as_deref(), &text, gif);
            }
        }
        true
    }

    fn react_in(&mut self, c: &mut C, conv: &str, n: &NoteIn, own: bool, replay: bool) -> bool {
        let Some(id) = n.body.id.as_deref() else {
            return false;
        };
        let emoji = n.body.emoji.clone();
        let sender = n.sender.clone();
        let group = is_group(conv);
        let seen = self.seen(conv);
        let Some(m) = self
            .book
            .conversation_mut(conv)
            .iter_mut()
            .find(|m| m.id == id)
        else {
            return false;
        };
        let mine_msg = m.mine;
        let changed = if own {
            let ch = m.my_reaction != emoji;
            m.my_reaction.clone_from(&emoji);
            ch
        } else if group {
            let r = m.group_reactions.get_or_insert_with(Vec::new);
            let before = r.clone();
            r.retain(|(k, _)| *k != sender);
            if let Some(e) = &emoji
                && r.len() < MAX_GROUP_REACTIONS
            {
                r.push((sender.clone(), e.clone()));
            }
            *r != before
        } else {
            let ch = m.their_reaction != emoji;
            m.their_reaction.clone_from(&emoji);
            ch
        };
        // P5: "{name} reacted {emoji}" for 3 s; 1:1 only, to my message, not when taken back.
        if changed
            && !own
            && !group
            && mine_msg
            && !replay
            && self.popups
            && !seen
            && let Some(e) = emoji
        {
            let name = self.name_of(&sender);
            c.emit(Effect::Popout {
                kind: PopKind::ChatReaction,
                text: format!("{name} reacted {e}"),
                secs: 3,
            });
        }
        changed
    }

    /// I7.
    fn list_part(&mut self, c: &mut C, n: NoteIn, own: bool, friend: bool) {
        let refuse = if friend || own {
            Effect::Done(n.ticket)
        } else {
            Effect::Drop(n.ticket)
        };
        let (Some(gid), Some(bytes)) = (n.body.group.clone(), n.body.part.as_deref()) else {
            return c.emit(refuse);
        };
        // A member's server must be an `https` address; the dialler checks the rest when it connects.
        let Some(part) =
            holm_wire::group::read_part(bytes, &gid, &|s: &str| s.starts_with("https://"))
        else {
            return c.emit(refuse);
        };
        let key = (n.sender.clone(), gid.clone(), part.version);
        let now = n.arrival;
        if let Some(p) = self.parts.get_mut(&key) {
            p.pending.add(part, now);
            p.tickets.push(n.ticket);
        } else {
            // At most 4 unfinished lists per sender and 32 in all (the oldest goes).
            let oldest_own = self
                .parts
                .iter()
                .filter(|(k, _)| k.0 == n.sender)
                .map(|(k, p)| (p.arrival, k.clone()))
                .collect::<Vec<_>>();
            if oldest_own.len() >= PARTS_PER_SENDER
                && let Some((_, k)) = oldest_own.into_iter().min()
            {
                self.drop_parts(c, &k);
            }
            if self.parts.len() >= PARTS_ALL
                && let Some(k) = self
                    .parts
                    .iter()
                    .min_by_key(|(_, p)| p.arrival)
                    .map(|(k, _)| k.clone())
            {
                self.drop_parts(c, &k);
            }
            self.parts.insert(
                key.clone(),
                Parts {
                    pending: Pending::new(part, now),
                    tickets: vec![n.ticket],
                    friend: friend || own,
                    arrival: now,
                },
            );
        }
        let Some(list) = self.parts.get(&key).and_then(|p| p.pending.complete()) else {
            c.emit(Effect::Hold(n.ticket));
            self.arm_old(c);
            return;
        };
        let p = self.parts.remove(&key).expect("present");
        self.take(c, &list, &n.sender, own, friend, p.tickets);
    }

    fn take(
        &mut self,
        c: &mut C,
        list: &GroupList,
        sender: &str,
        own: bool,
        friend: bool,
        tickets: Vec<u64>,
    ) {
        let me = self.me().to_owned();
        let who = if own {
            Sender::Own
        } else if friend {
            Sender::Friend
        } else {
            Sender::Other
        };
        let snap = self.snap.clone().unwrap_or_default();
        let cards: Vec<FriendCard<'_>> = snap
            .friends
            .iter()
            .map(|f| FriendCard {
                key: &f.key,
                name: &f.name,
                inbox: &f.inbox,
                server: f.server.as_deref(),
            })
            .collect();
        let out = groups::take_list(
            &mut self.book.0.groups,
            &self.book.0.left,
            list,
            &me,
            sender,
            who,
            &cards,
            secs(c),
        );
        let changed = match out {
            Outcome::New(g) => {
                self.book.conversation_mut(&group_key(&g.id));
                if !own && self.popups {
                    c.emit(Effect::Popout {
                        kind: PopKind::ChatAdded,
                        text: format!(
                            "Added to group \u{201c}{}\u{201d}\n{} members · End-to-end encrypted",
                            g.name,
                            g.members.len()
                        ),
                        secs: 5,
                    });
                }
                true
            }
            Outcome::TooMany => {
                let name = self.name_of(sender);
                c.emit(Effect::Popout {
                    kind: PopKind::ChatAdded,
                    text: format!("{name} added you to a group, but you have 64 groups."),
                    secs: 5,
                });
                false
            }
            Outcome::Merged { .. } => {
                if self.member(&list.id, &me) {
                    self.orphan_line.remove(&list.id);
                }
                true
            }
            Outcome::Ignored | Outcome::Unchanged => false,
        };
        if changed {
            self.groups_changed(c);
            self.after_write.extend(tickets);
            self.mark(c);
            // I8: held messages of this group go through I3 again.
            let (go, keep): (Vec<NoteIn>, Vec<NoteIn>) = std::mem::take(&mut self.held_group)
                .into_iter()
                .partition(|h| h.body.group.as_deref() == Some(list.id.as_str()));
            self.held_group = keep;
            for h in go {
                self.note_in(c, h, false);
            }
        } else {
            for t in tickets {
                c.emit(if friend || own {
                    Effect::Done(t)
                } else {
                    Effect::Drop(t)
                });
            }
        }
    }

    fn drop_parts(&mut self, c: &mut C, k: &(String, String, i64)) {
        if let Some(p) = self.parts.remove(k) {
            for t in p.tickets {
                c.emit(if p.friend {
                    Effect::Done(t)
                } else {
                    Effect::Drop(t)
                });
            }
        }
    }

    fn release(&mut self, c: &mut C, ticket: u64, sender: &str) {
        let known = self.friend(sender).is_some() || sender == self.me();
        c.emit(if known {
            Effect::Done(ticket)
        } else {
            Effect::Drop(ticket)
        });
    }

    fn arm_old(&mut self, c: &mut C) {
        let first = self
            .parts
            .values()
            .map(|p| p.arrival)
            .chain(self.held_group.iter().map(|h| h.arrival))
            .min();
        if let Some(t) = first {
            let d = at_secs(c, t + HELD_SECS);
            c.arm(TimerKey::Old, d);
        }
    }

    fn expire_old(&mut self, c: &mut C) {
        let now = secs(c);
        let old: Vec<_> = self
            .parts
            .iter()
            .filter(|(_, p)| now - p.arrival >= HELD_SECS)
            .map(|(k, _)| k.clone())
            .collect();
        for k in old {
            self.drop_parts(c, &k);
        }
        let (gone, keep): (Vec<NoteIn>, Vec<NoteIn>) = std::mem::take(&mut self.held_group)
            .into_iter()
            .partition(|h| now - h.arrival >= HELD_SECS);
        self.held_group = keep;
        for h in gone {
            self.release(c, h.ticket, &h.sender);
        }
        self.arm_old(c);
    }

    // ------------------------------------------------------------------ Page (P1 to P6)

    /// B2: the conversation is open, `Front` is true and the window is not `Locked`.
    fn seen(&self, chat: &str) -> bool {
        self.open.as_deref() == Some(chat) && self.front && self.window == Window::Open
    }

    /// P1: the one with most unread, else the newest.
    fn first_open(&self) -> Option<String> {
        if let Some((k, _)) = self
            .book
            .0
            .unread
            .iter()
            .filter(|(_, n)| *n > 0)
            .max_by_key(|(_, n)| *n)
        {
            return Some(k.clone());
        }
        self.book
            .0
            .chats
            .iter()
            .filter_map(|(k, l)| l.last().map(|m| (m.sent, k)))
            .max()
            .map(|(_, k)| k.clone())
    }

    fn open_chat(&mut self, chat: String) {
        if self.open.as_deref() != Some(chat.as_str()) {
            self.editing = None;
            self.edit_line = None;
            self.show = view::FIRST;
        }
        self.open = Some(chat);
        if self.front && self.window == Window::Open {
            self.clear_open();
        }
    }

    fn clear_open(&mut self) {
        if let Some(k) = self.open.clone()
            && self.book.unread(&k) != 0
        {
            self.book.set_unread(&k, 0);
            self.dirty = true;
        }
    }

    fn mark_if_dirty(&mut self, c: &mut C) {
        if self.dirty && self.loaded() {
            self.mark(c);
        }
    }

    fn intent(&mut self, c: &mut C, i: Intent) {
        match i {
            Intent::Send { chat, text } => self.send(c, &chat, &text),
            Intent::Edit { chat, id, text } => self.edit(c, &chat, &id, &text),
            Intent::BeginEdit { chat, id } => {
                let ok = self
                    .book
                    .conversation(&chat)
                    .and_then(|l| l.iter().find(|m| m.id == id))
                    .is_some_and(|m| self.can_edit(&chat, m));
                if ok {
                    self.editing = Some((chat, id));
                    self.edit_line = None;
                }
            }
            Intent::CancelEdit => {
                self.editing = None;
                self.edit_line = None;
            }
            Intent::React { chat, id, emoji } => {
                self.react(c, &chat, &id, emoji);
            }
            Intent::Retry { chat, id } => self.retry(c, &chat, &id),
            Intent::CancelWaiting { id, .. } => {
                if self.outbox.cancel(&id) > 0 {
                    self.save(c);
                }
            }
            Intent::Open { chat } => {
                self.open_chat(chat);
                self.mark_if_dirty(c);
            }
            Intent::Front(on) => {
                self.front = on;
                if on && self.window == Window::Open {
                    self.clear_open();
                    self.mark_if_dirty(c);
                }
            }
            Intent::ShowEarlier { .. } => self.show += view::MORE,
            Intent::Draft { chat, text } => {
                let t = holm_wire::chat::clean(&text).unwrap_or_default();
                if self.editing.as_ref().is_some_and(|(k, _)| *k == chat) {
                    self.edit_line = (t.len() > holm_wire::chat::MAX_BYTES
                        || t.matches('\n').count() > holm_wire::chat::MAX_BREAKS)
                        .then(|| "Too long".into());
                    self.draft_parts = 0;
                } else {
                    self.draft_parts = if t.is_empty() {
                        0
                    } else {
                        holm_wire::chat::parts(&t)
                    };
                }
            }
            Intent::NewGroup { name, members } => self.new_group(c, &name, &members),
            Intent::AddMember { group, key } => self.add_member(c, &group, &key),
            Intent::Leave { group } => self.leave(c, &group, true),
            Intent::DeleteConversation { chat } => {
                if self.loaded() && !is_group(&chat) && self.friend(&chat).is_none() {
                    self.delete_chat(&chat);
                    if let Some((id, k)) = self.card.clone()
                        && k == chat
                    {
                        c.emit(Effect::CardDone(id));
                        self.card = None;
                    }
                    if self.open.as_deref() == Some(chat.as_str()) {
                        self.open = None;
                    }
                    self.save(c);
                }
            }
            Intent::CopyMessage { chat, id } => {
                let text = self
                    .book
                    .conversation(&chat)
                    .and_then(|l| l.iter().find(|m| m.id == id))
                    .map(|m| m.gif.clone().unwrap_or_else(|| m.text.clone()));
                if let Some(text) = text {
                    let op = c.next_op();
                    self.clip_ops.insert(op);
                    c.emit(Effect::Clipboard { op, text });
                }
            }
            Intent::LoadGif { link } => self.gifs.click(c, &link),
            Intent::SearchGifs { words } => self.gifs.typed(c, words),
            Intent::Search { text } => self.search = text,
            Intent::SetGifKey { key } => {
                let k = key.trim().to_owned();
                self.gifs.user_key = (!k.is_empty()).then_some(k);
                c.emit(Effect::SaveGifKey(self.gifs.user_key.clone()));
                self.gifs.key_saved(c);
            }
            Intent::SetQuickReaction { place, emoji } => {
                self.quick = reactions::set(&self.quick, place, &emoji);
                c.emit(Effect::SaveQuick(self.quick.clone()));
            }
            Intent::ResetQuickReactions => {
                self.quick = reactions::quick(&[]);
                c.emit(Effect::SaveQuick(self.quick.clone()));
            }
            // No "+" in groups (CHT-032).
            Intent::PickFiles { chat } if is_group(&chat) => {}
            Intent::PickFiles { .. } if !self.beam => {
                c.emit(Effect::Line("Turn on Beam to send files".into()))
            }
            Intent::PickFiles { .. } if self.beam_busy => {
                c.emit(Effect::Line("Wait until the current task finishes".into()))
            }
            Intent::PickFiles { chat } => {
                if self.friend(&chat).is_some() {
                    c.emit(Effect::PickFiles(chat));
                }
            }
            Intent::CopySafetyNumber { chat } => {
                if let Some(text) = view::safety(self, &chat) {
                    let op = c.next_op();
                    self.clip_ops.insert(op);
                    c.emit(Effect::Clipboard { op, text });
                }
            }
        }
    }

    /// O6: *Edit* on an own message that is no GIF and that at least one server took.
    fn can_edit(&self, chat: &str, m: &Message) -> bool {
        m.mine
            && m.gif.is_none()
            && matches!(self.own_state(chat, m), Own::Sent | Own::Partly)
            && self.box_off(chat).is_none()
    }

    /// P5: the card of a new message.
    fn card_for(
        &mut self,
        c: &mut C,
        conv: &str,
        sender: &str,
        name: Option<&str>,
        text: &str,
        gif: Option<String>,
    ) {
        if !self.popups || self.seen(conv) {
            return;
        }
        self.card_count += 1;
        let id = format!("chat-{}", self.card_count);
        let who = name.map_or_else(|| self.name_of(sender), str::to_owned);
        let short: String = holm_base::text::clusters(text).take(80).collect();
        let (title, body, buttons, gif) = if is_group(conv) {
            let g = self
                .group(group_id(conv))
                .map_or(String::new(), |g| g.name.clone());
            let body = if gif.is_some() {
                format!("{who}: Sent a GIF")
            } else {
                format!("{who}: {short}")
            };
            (
                g,
                body,
                vec!["Reply".to_owned(), "Dismiss".to_owned()],
                None,
            )
        } else {
            let body = if gif.is_some() {
                "Sent a GIF".to_owned()
            } else {
                short
            };
            let mut b = vec!["Reply".to_owned()];
            b.extend(self.quick.iter().take(2).cloned());
            (who, body, b, gif)
        };
        self.card = Some((id.clone(), conv.to_owned()));
        c.emit(Effect::Card {
            id,
            chat: conv.to_owned(),
            name: title,
            text: body,
            buttons,
            gif,
        });
    }

    fn card_answer(&mut self, c: &mut C, id: &str, b: CardButton) {
        let Some((cid, chat)) = self.card.clone() else {
            return;
        };
        if cid != id {
            return;
        }
        self.card = None;
        match b {
            CardButton::Picture | CardButton::Button(0) => {
                c.emit(Effect::OpenWindow(chat.clone()));
                self.wanted = Some(chat);
            }
            CardButton::Button(n) if !is_group(&chat) => {
                let Some(emoji) = self.quick.get(usize::from(n) - 1).cloned() else {
                    return;
                };
                let last = self
                    .book
                    .conversation(&chat)
                    .and_then(|l| l.iter().rev().find(|m| !m.mine))
                    .map(|m| m.id.clone());
                // A reaction button does not clear the unread count.
                if let Some(mid) = last
                    && self.react(c, &chat, &mid, Some(emoji.clone()))
                    && let Some(entry) = self
                        .outbox
                        .entries
                        .iter()
                        .rev()
                        .find(|e| e.kind == OKind::Reaction && e.item == mid)
                        .map(|e| e.id)
                {
                    self.pending_reacted.insert(entry, emoji);
                }
            }
            CardButton::Button(_) => {}
        }
    }

    fn card_refused(&mut self, c: &mut C, id: &str) {
        if self.card.as_ref().is_none_or(|(i, _)| i != id) {
            return;
        }
        let Some((_, chat)) = self.card.take() else {
            return;
        };
        let text = if is_group(&chat) {
            let g = self
                .group(group_id(&chat))
                .map_or(String::new(), |g| g.name.clone());
            let who = self
                .book
                .conversation(&chat)
                .and_then(|l| l.iter().rev().find(|m| !m.mine))
                .map(|m| {
                    m.sender_name
                        .clone()
                        .unwrap_or_else(|| self.name_of(m.sender_key.as_deref().unwrap_or("")))
                })
                .unwrap_or_default();
            format!("{g} · {who}")
        } else {
            format!("Message from {}", self.name_of(&chat))
        };
        c.emit(Effect::Popout {
            kind: PopKind::ChatLine,
            text,
            secs: 4,
        });
    }

    /// P5: on `CaughtUp` one card, for the newest message that waited and is still unread.
    fn caught_up(&mut self, c: &mut C) {
        let waited = std::mem::take(&mut self.caught_up);
        let newest = waited
            .iter()
            .filter_map(|(chat, id)| {
                let m = self.book.conversation(chat)?.iter().find(|m| m.id == *id)?;
                (self.book.unread(chat) > 0).then(|| (m.sent, chat.clone(), m.clone()))
            })
            .max_by_key(|(t, ..)| *t);
        if let Some((_, chat, m)) = newest {
            let sender = m.sender_key.clone().unwrap_or_else(|| chat.clone());
            self.card_for(
                c,
                &chat,
                &sender,
                m.sender_name.as_deref(),
                &m.text,
                m.gif.clone(),
            );
        }
    }

    /// After every call: posts that may leave, the unread sum, the view.
    fn after(&mut self, c: &mut C) {
        self.pump(c);
        // F2: the GIFs the open conversation shows are loaded.
        if self.page
            && self.window == Window::Open
            && let Some(chat) = self.open.clone()
        {
            let shown: Vec<(String, bool)> = self
                .book
                .conversation(&chat)
                .map(|l| {
                    l.iter()
                        .rev()
                        .take(self.show.max(view::FIRST))
                        .filter_map(|m| Some((m.gif.clone()?, m.mine)))
                        .collect()
                })
                .unwrap_or_default();
            for (link, mine) in shown {
                self.gifs.shown(c, &link, mine, self.gif_auto);
            }
        }
        let started: Vec<(u64, u64, String)> = self
            .pending_reacted
            .iter()
            .filter_map(|(entry, emoji)| {
                let op = self.outbox.get(*entry)?.op?;
                Some((*entry, op, emoji.clone()))
            })
            .collect();
        for (entry, op, emoji) in started {
            self.reacted_ops.insert(OpId(op), emoji);
            self.pending_reacted.remove(&entry);
        }
        if self.loaded() && self.snap.is_some() {
            let blocked = self
                .snap
                .as_ref()
                .map(|s| s.blocked.clone())
                .unwrap_or_default();
            let sum: i32 = self
                .book
                .0
                .unread
                .iter()
                .filter(|(k, _)| !blocked.contains(k))
                .map(|(_, n)| *n)
                .sum();
            if self.last_sum != Some(sum) {
                self.last_sum = Some(sum);
                c.emit(Effect::ChatUnread(sum));
            }
        }
        if self.page {
            let v = view::build(self);
            if self.last_view.as_ref() != Some(&v) {
                self.last_view = Some(v.clone());
                c.emit(Effect::View(Box::new(v)));
            }
        }
    }
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

//! Area `hub` (`docs/design/hub.md`): the window's life (S2), pages and history (S3), *Apply* and the sign-in entry
//! (S5.5, S5.6), the language and restart (S6.7), the settings lock (S7) and the achievements (S8; rules in
//! `holm_tools::achievements`). Drafts and questions live in the UI (`holm_view::hub`). As in areas `outside` and
//! `look`, the facts and settings of other documents come as this area's own events and outgoing facts go out as
//! `Raise`, until the route of `storage.md` and the fact table own them. Gaps: `docs/findings-pkg-3-7.md`.

mod lock;
mod start;
mod trophy;
mod view;

use crate::common::{Answer, Ctx, Input, Log, OpId, SystemEffect, SystemEvent};
pub use holm_platform::Backdrop;
use crate::scheduler::Due;
use holm_platform::Rect;
use holm_tools::achievements::{Fact as Counter, Trophies, Waiting};
pub use holm_view::PageKey;
pub use holm_view::hub::{OwnCard, ProfileDraft};
pub use holm_view::rows::SettingName;
use holm_view::rows::{Store, is_draft_page, order};
pub use start::{Change, Layout};
use std::collections::BTreeMap;
pub use trophy::{from_file, to_file};
pub use view::*;

/// The settings the hub reads at load (`settings.json`; `storage.md` owns the file).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// `bool` members by `settings.json` name; a missing one is its row's default.
    pub bools: BTreeMap<String, bool>,
    pub winter: i64,
    /// `HomeHiddenTools`.
    pub hidden_tools: Vec<String>,
    pub home_sections: Vec<String>,
    pub home_hidden: Vec<String>,
    pub home_swapped: Vec<String>,
    pub home_tools: Vec<String>,
    pub lock_enabled: bool,
    pub lock_hash: Option<String>,
    /// `lock_is_damaged` of `crypto.md` F19 for `lock_hash`, computed by the route (`holm-core` does not name
    /// `holm-crypto`, crates.md E1).
    pub lock_damaged: bool,
    pub hotkey: String,
    /// `ProfileName` (S6.5: Beam's line while it is empty).
    pub profile_name: String,
    /// `Language`, a tag; empty is `system`.
    pub language: String,
}

/// `LockWait` of `holm3.json`: `until` in wall milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockWait {
    pub until: i64,
    pub tries: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    User,
    Synced,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// With `System::Started`: the build's version and island, the local offset in minutes, and whether this run
    /// may read and write the sign-in entry (false for a self-test run).
    Started {
        version: String,
        island: Option<String>,
        offset_min: i32,
        sign_in: bool,
    },
    /// `Loaded(Settings)`; `None` is `LoadFailed`.
    SettingsLoaded(Option<Box<Settings>>),
    /// `Loaded(Holm3)` with `LockWait` and `GifAutoLoad`; `None` is `LoadFailed`.
    Holm3Loaded(Option<(LockWait, bool)>),
    /// `Loaded(Trophies)`; `None` is `LoadFailed`.
    TrophiesLoaded(Option<Trophies>),
    TrophiesWritten,
    PermitOpen,
    /// Fact `NotchScreen { work, scaling }`, scaling in thousandths.
    NotchScreen {
        work: Rect,
        scaling: u32,
    },
    /// `Capability(MediaKeys)` and `Capability(Location)`: false is `Missing`.
    Capabilities {
        media_keys: bool,
        location: bool,
    },
    AnimationsInForce(bool),
    OpenWindow(PageKey),
    Go(PageKey),
    Back,
    Close,
    ToggleMaximize,
    Focused,
    WindowCreated {
        op: OpId,
        ok: bool,
    },
    WindowLost,
    WindowState {
        minimized: bool,
        maximized: bool,
    },
    WindowBounds(Option<Rect>),
    HideHub(bool),
    Apply(Vec<(SettingName, bool)>, Option<ProfileDraft>),
    ConfirmHere(SettingName),
    NeedsClick(SettingName, bool),
    SettingsSynced(Vec<(String, bool)>),
    AutostartDone {
        op: OpId,
        result: Result<bool, String>,
    },
    AutostartState(bool),
    Restart,
    RestartFailed,
    SetLanguage(String),
    /// A change on the Start page (S6.6), saved at once.
    StartLayout(Change),
    AskReplace(String),
    AnswerReplace(bool),
    /// A key on General outside a text field: the letter, and whether Ctrl, Alt or Win was held; `None` for any
    /// other key, a lost focus or a question (`motion.md` M7.5).
    TypedKey(Option<char>, bool),
    OwnCard(OwnCard),
    /// `KeysHeld(Option<n>)` of `media.md` (S5.7).
    KeysHeld(Option<u8>),
    /// `RunningLook` of `look.md`, once at `Started`.
    RunningLook {
        wash: bool,
        backdrop: Backdrop,
        window_corners: Option<u8>,
    },
    /// `ShortcutDialogView.open` of `overlay-window.md` (S6.2).
    ShortcutDialog(bool),
    /// The data lines of `storage.md` and `first-start.md` for one page (S6.9); empty removes them.
    DataLines(PageKey, Vec<String>),
    /// The settings question of `storage.md` S3 step 15: (member, value in the file, value in use); empty ends it.
    SettingsQuestion(Vec<(String, String, String)>),
    /// Its *Apply*: (member, use the file).
    SettingsChoice(Vec<(String, bool)>),
    /// The Store offer of `first-start.md` P2 shows on General, or not.
    StoreOffer(bool),
    StoreAnswer(bool),
    /// `SettingWritten(ProfileName)`.
    ProfileName(String),
    Unlock(String),
    LockEnable(String, String),
    LockChange(String, String, String),
    LockDisable(String),
    LockChecked {
        op: OpId,
        result: Result<bool, ()>,
    },
    LockHashed {
        op: OpId,
        result: Result<String, ()>,
    },
    ChatUnread(u32),
    RequestsWaiting(u32),
    NotchReady,
    NotchOpened,
    NotchClosed,
    /// The end of the achievements card: `show` for `CardAnswered` with button 0.
    CardEnded {
        show: bool,
    },
    Counter(Counter),
    TrophiesSynced(Trophies),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Win {
    Closed,
    Locked,
    Open,
}

/// Facts this area raises (*Inputs and outputs*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Raised {
    CloseNotch,
    HubWindow(Win, bool),
    PageShown(PageKey),
    PageLeft(PageKey),
    WindowShowing(Rect),
    SettingsChanged(Vec<String>, Origin),
    ProfileApplied(ProfileDraft),
    RestartRequested,
    ReplaceAnswered(bool),
    StoreAnswer(bool),
    /// `Data::SettingsChoice` (S6.9).
    SettingsChoice(Vec<(String, bool)>),
    AchievementUnlocked(&'static str),
    AchievementCount(usize),
    /// `TrophiesChanged`, and with `kept` also `KeptChanged(Trophies)`.
    TrophiesChanged {
        kept: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Create(OpId),
    Place(Rect),
    Show(Rect),
    Activate,
    Destroy,
    Hide,
    SetMinimized(bool),
    SetMaximized(bool),
    SetMinSize(i32, i32),
    SetBackdrop(Backdrop),
    SetCorners(Option<u8>),
    LockMatches {
        op: OpId,
        stored: String,
        password: String,
    },
    LockHash {
        op: OpId,
        password: String,
    },
    Autostart {
        op: OpId,
        on: bool,
    },
    AutostartRead,
    TrimMemory,
    /// `Setting::Set(name, value)` with origin `User`, the value as JSON text.
    Set(&'static str, String),
    /// `Disk::Save(Settings)` with due 0 after the `Set`s of one call.
    SaveSettings,
    /// `Disk::Save(Holm3)` with `LockWait` and `GifAutoLoad`, due 0.
    SaveHolm3(LockWait, bool),
    /// `Disk::Save(Trophies)` with the file's text.
    SaveTrophies(String),
    /// `Card(Request { kind: Achievement, .. })` (S8.5).
    Card(Card),
    Raise(Raised),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Trim,
    SaveTrophies,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {
            Event::WindowCreated { op, .. }
            | Event::AutostartDone { op, .. }
            | Event::LockChecked { op, .. }
            | Event::LockHashed { op, .. } => Some(Answer { op, last: true }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {
            Effect::Create(op)
            | Effect::Autostart { op, .. }
            | Effect::LockMatches { op, .. }
            | Effect::LockHash { op, .. } => Some(op),
            _ => None,
        }
    }
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

const TRIM_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Waiting,
    Loaded,
    Failed,
}

#[derive(Debug, Default)]
struct SignIn {
    for_good: bool,
    permit: bool,
    state: Option<bool>,
    live: Option<(OpId, bool)>,
    waits: Option<bool>,
}

#[derive(Debug)]
pub struct State {
    win: Win,
    minimized: bool,
    maximized: bool,
    page: PageKey,
    history: Vec<PageKey>,
    pending_open: Option<PageKey>,
    settings_part: Part,
    holm3_part: Part,
    screen: Option<(Rect, u32)>,
    settings: Settings,
    gif_auto: bool,
    media_keys: bool,
    location: bool,
    animations: Option<bool>,
    needs_click: Vec<SettingName>,
    apply_error: Option<String>,
    sign_in: SignIn,
    restart_waits: bool,
    restart_line: bool,
    replace_name: Option<String>,
    picker_hides: bool,
    shown_at: Option<Rect>,
    create_op: Option<OpId>,
    trim_waits: bool,
    notch_ready: bool,
    notch_open: bool,
    chat_unread: u32,
    requests: u32,
    version: String,
    island: Option<String>,
    offset_min: i32,
    lock: lock::Lock,
    trophies: Option<Trophies>,
    trophies_failed: bool,
    waiting: Waiting,
    unsaved: Waiting,
    save_armed: bool,
    pending_cards: Vec<&'static str>,
    jelly_letters: String,
    jelly_shown: bool,
    own_card: Option<OwnCard>,
    keys_held: Option<u8>,
    look: Option<(bool, Backdrop, Option<u8>)>,
    shortcut_open: bool,
    data_lines: Vec<(PageKey, Vec<String>)>,
    settings_question: Vec<(String, String, String)>,
    store_offer: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            win: Win::Closed,
            minimized: false,
            maximized: false,
            page: PageKey::General,
            history: Vec::new(),
            pending_open: None,
            settings_part: Part::Waiting,
            holm3_part: Part::Waiting,
            screen: None,
            settings: Settings::default(),
            gif_auto: true,
            media_keys: true,
            location: true,
            animations: None,
            needs_click: Vec::new(),
            apply_error: None,
            sign_in: SignIn::default(),
            restart_waits: false,
            restart_line: false,
            replace_name: None,
            picker_hides: false,
            shown_at: None,
            create_op: None,
            trim_waits: false,
            notch_ready: false,
            notch_open: false,
            chat_unread: 0,
            requests: 0,
            version: String::new(),
            island: None,
            offset_min: 0,
            lock: lock::Lock::default(),
            trophies: None,
            trophies_failed: false,
            waiting: Waiting::default(),
            unsaved: Waiting::default(),
            save_armed: false,
            pending_cards: Vec::new(),
            jelly_letters: String::new(),
            jelly_shown: false,
            own_card: None,
            keys_held: None,
            look: None,
            shortcut_open: false,
            data_lines: Vec::new(),
            settings_question: Vec::new(),
            store_offer: false,
        }
    }
}

fn raise(c: &mut C, r: Raised) {
    c.emit(Effect::Raise(r));
}

fn log(c: &mut C, cause: &'static str) {
    c.system(SystemEffect::Log(Log::Error { area: "hub", cause }));
}

/// S2.2: the window's rectangle in device pixels and its minimum size in logical pixels.
pub fn place(work: Rect, scaling: u32) -> (Rect, (i32, i32)) {
    let s = f64::from(scaling.max(1)) / 1000.0;
    let (w, h) = (f64::from(work.width) / s, f64::from(work.height) / s);
    let (lw, lh) = (w.min(980.0), 740f64.min(h - 24.0).max(0.0));
    let (dw, dh) = ((lw * s).round() as i32, (lh * s).round() as i32);
    let rect = Rect {
        x: work.x + (work.width - dw).div_euclid(2),
        y: work.y + (work.height - dh).div_euclid(2),
        width: dw,
        height: dh,
    };
    let min = (w.min(720.0) as i32, 520f64.min(h - 24.0).max(0.0) as i32);
    (rect, min)
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(TimerKey::Trim) => {
                if self.win == Win::Closed {
                    if self.notch_open {
                        self.trim_waits = true;
                    } else {
                        c.emit(Effect::TrimMemory);
                    }
                }
            }
            Input::Timer(TimerKey::SaveTrophies) => self.save_trophies(c),
            Input::System(SystemEvent::ClockChanged) => self.lock_clock(c),
            Input::System(SystemEvent::WorkerDied { ops, .. }) => {
                for op in ops {
                    self.worker_died(c, *op);
                }
            }
            Input::System(SystemEvent::Ending { .. }) => {
                // S2.6: no fact, effect or timer for the window; the open design question is answered "no" (S4.6).
                self.win = Win::Closed;
                if self.replace_name.take().is_some() {
                    raise(c, Raised::ReplaceAnswered(false));
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Started {
                version,
                island,
                offset_min,
                sign_in,
            } => {
                self.version = version;
                self.island = island;
                self.offset_min = offset_min;
                self.sign_in.for_good = sign_in;
                self.used(c);
            }
            Event::SettingsLoaded(s) => {
                match s {
                    Some(s) => {
                        self.settings = *s;
                        self.settings_part = Part::Loaded;
                    }
                    None => self.settings_part = Part::Failed,
                }
                self.try_pending(c);
            }
            Event::Holm3Loaded(h) => {
                match h {
                    Some((wait, gif)) => {
                        self.gif_auto = gif;
                        let merge = self.holm3_part == Part::Failed;
                        self.holm3_part = Part::Loaded;
                        self.lock_loaded(c, wait, merge);
                    }
                    None if self.holm3_part == Part::Waiting => self.holm3_part = Part::Failed,
                    None => {}
                }
                self.try_pending(c);
            }
            Event::TrophiesLoaded(t) => self.trophies_loaded(c, t),
            Event::TrophiesWritten => self.unsaved = Waiting::default(),
            Event::PermitOpen => {
                self.sign_in.permit = true;
                if let Some(on) = self.sign_in.waits.take() {
                    self.send_autostart(c, on);
                }
            }
            Event::NotchScreen { work, scaling } => {
                self.screen = Some((work, scaling));
                self.try_pending(c);
            }
            Event::Capabilities {
                media_keys,
                location,
            } => {
                self.media_keys = media_keys;
                self.location = location;
            }
            Event::AnimationsInForce(on) => self.animations = Some(on),
            Event::OpenWindow(p) => {
                self.pending_open = Some(p);
                self.try_pending(c);
            }
            Event::Go(p) if self.win == Win::Open => self.go(c, p, true),
            Event::Go(_) => {}
            Event::Back => match self.win {
                Win::Open => match self.history.pop() {
                    Some(p) => self.go(c, p, false),
                    None => self.close(c, true),
                },
                Win::Locked | Win::Closed => {}
            },
            Event::Close => self.close(c, true),
            Event::ToggleMaximize if self.win != Win::Closed => {
                c.emit(Effect::SetMaximized(!self.maximized))
            }
            Event::ToggleMaximize => {}
            Event::Focused => {
                if self.win != Win::Closed && self.sign_in.for_good {
                    c.emit(Effect::AutostartRead);
                }
            }
            Event::WindowCreated { op, ok } => {
                if self.create_op == Some(op) {
                    self.create_op = None;
                    if !ok && self.win != Win::Closed {
                        log(c, "hub.window");
                        self.close(c, false);
                    }
                }
            }
            Event::WindowLost => self.close(c, false),
            Event::WindowState {
                minimized,
                maximized,
            } => {
                if self.win != Win::Closed
                    && (minimized, maximized) != (self.minimized, self.maximized)
                {
                    self.minimized = minimized;
                    self.maximized = maximized;
                    raise(c, Raised::HubWindow(self.win, minimized));
                }
            }
            Event::WindowBounds(Some(r)) => self.shown_at = Some(r),
            Event::WindowBounds(None) => {}
            Event::HideHub(hide) => {
                if self.win == Win::Closed {
                    return;
                }
                if hide {
                    self.picker_hides = true;
                    c.emit(Effect::Hide);
                } else if std::mem::take(&mut self.picker_hides) {
                    let r = self.shown_at.unwrap_or_default();
                    c.emit(Effect::Show(r));
                    raise(c, Raised::WindowShowing(r));
                    c.emit(Effect::Activate);
                }
            }
            Event::Apply(rows, profile) => self.apply(c, rows, profile),
            Event::StartLayout(ch) => self.start_layout(c, ch),
            Event::ConfirmHere(row) => {
                if let Some(m) = row.member() {
                    raise(c, Raised::SettingsChanged(vec![m.into()], Origin::User));
                }
            }
            Event::NeedsClick(row, on) => {
                self.needs_click.retain(|r| *r != row);
                if on {
                    self.needs_click.push(row);
                }
            }
            Event::SettingsSynced(values) => {
                let names = values.iter().map(|(n, _)| n.clone()).collect();
                for (n, v) in values {
                    self.settings.bools.insert(n, v);
                }
                raise(c, Raised::SettingsChanged(names, Origin::Synced));
            }
            Event::AutostartDone { op, result } => {
                let Some((live, asked)) = self.sign_in.live else {
                    return;
                };
                if live != op {
                    return;
                }
                self.sign_in.live = None;
                match result {
                    Ok(state) => {
                        self.sign_in.state = Some(state);
                        if state != asked {
                            self.apply_error = Some(
                                if asked {
                                    "Holm could not change the start at sign-in: it is switched off in the system's settings."
                                } else {
                                    "Holm could not change the start at sign-in: the entry is still there."
                                }
                                .into(),
                            );
                        }
                    }
                    Err(cause) => self.autostart_failed(c, Some(cause)),
                }
                self.restart_after(c);
            }
            Event::AutostartState(on) => self.sign_in.state = Some(on),
            Event::Restart => {
                if self.sign_in.live.is_some() {
                    self.restart_waits = true;
                } else {
                    raise(c, Raised::RestartRequested);
                }
            }
            Event::RestartFailed => self.restart_line = true,
            Event::SetLanguage(tag) => {
                c.emit(Effect::Set("Language", json_text(&tag)));
                c.emit(Effect::SaveSettings);
                raise(
                    c,
                    Raised::SettingsChanged(vec!["Language".into()], Origin::User),
                );
            }
            Event::AskReplace(name) => self.replace_name = Some(name),
            Event::AnswerReplace(yes) => {
                if self.replace_name.take().is_some() {
                    raise(c, Raised::ReplaceAnswered(yes));
                }
            }
            Event::Unlock(p) => {
                self.lock_intent(c, lock::Form::Unlock, p, String::new(), String::new())
            }
            Event::LockEnable(n, k) => self.lock_intent(c, lock::Form::Enable, String::new(), n, k),
            Event::LockChange(p, n, k) => self.lock_intent(c, lock::Form::Change, p, n, k),
            Event::LockDisable(p) => {
                self.lock_intent(c, lock::Form::Disable, p, String::new(), String::new())
            }
            Event::LockChecked { op, result } => self.lock_checked(c, op, result),
            Event::LockHashed { op, result } => self.lock_hashed(c, op, result),
            Event::ChatUnread(n) => self.chat_unread = n,
            Event::RequestsWaiting(n) => self.requests = n,
            Event::NotchReady => {
                self.notch_ready = true;
                self.send_card(c);
            }
            Event::NotchOpened => {
                self.notch_open = true;
                self.used(c);
            }
            Event::NotchClosed => {
                self.notch_open = false;
                if std::mem::take(&mut self.trim_waits) && self.win == Win::Closed {
                    c.emit(Effect::TrimMemory);
                }
            }
            Event::CardEnded { show } => {
                self.pending_cards.clear();
                if show {
                    self.pending_open = Some(PageKey::Achievements);
                    self.try_pending(c);
                }
            }
            Event::TypedKey(key, held) => self.typed(key, held),
            Event::OwnCard(o) => self.own_card = Some(o),
            Event::KeysHeld(n) => self.keys_held = n,
            Event::RunningLook {
                wash,
                backdrop,
                window_corners,
            } => self.look = Some((wash, backdrop, window_corners)),
            Event::ShortcutDialog(open) => self.shortcut_open = open,
            Event::DataLines(p, lines) => {
                self.data_lines.retain(|(q, _)| *q != p);
                if !lines.is_empty() {
                    self.data_lines.push((p, lines));
                }
            }
            Event::SettingsQuestion(rows) => self.settings_question = rows,
            Event::SettingsChoice(rows) => {
                if !std::mem::take(&mut self.settings_question).is_empty() {
                    raise(c, Raised::SettingsChoice(rows));
                }
            }
            Event::StoreOffer(on) => self.store_offer = on,
            Event::StoreAnswer(yes) => {
                if std::mem::take(&mut self.store_offer) {
                    raise(c, Raised::StoreAnswer(yes));
                }
            }
            Event::ProfileName(n) => self.settings.profile_name = n,
            Event::Counter(f) => self.counter(c, f),
            Event::TrophiesSynced(t) => self.trophies_synced(c, t),
        }
    }

    fn worker_died(&mut self, c: &mut C, op: OpId) {
        if self.sign_in.live.is_some_and(|(l, _)| l == op) {
            self.sign_in.live = None;
            self.autostart_failed(c, None);
            self.restart_after(c);
        } else if self.create_op == Some(op) {
            self.create_op = None;
            log(c, "hub.window");
            self.close(c, false);
        } else {
            self.lock_died(c, op);
        }
    }

    fn autostart_failed(&mut self, c: &mut C, cause: Option<String>) {
        log(c, "hub.autostart");
        c.emit(Effect::AutostartRead);
        self.apply_error = Some(match cause {
            Some(cause) => format!("Holm could not change the start at sign-in: {cause}."),
            None => "Holm could not change the start at sign-in.".into(),
        });
    }

    fn restart_after(&mut self, c: &mut C) {
        if std::mem::take(&mut self.restart_waits) {
            raise(c, Raised::RestartRequested);
        }
    }

    fn ready(&self) -> bool {
        self.settings_part != Part::Waiting
            && self.holm3_part != Part::Waiting
            && self.screen.is_some()
    }

    /// S7.1.
    fn lock_on(&self) -> bool {
        self.settings_part == Part::Loaded
            && self.settings.lock_enabled
            && self
                .settings
                .lock_hash
                .as_deref()
                .is_some_and(|h| !h.is_empty())
    }

    /// S2.1.
    fn try_pending(&mut self, c: &mut C) {
        if !self.ready() {
            return;
        }
        let Some(page) = self.pending_open.take() else {
            return;
        };
        raise(c, Raised::CloseNotch);
        match self.win {
            Win::Closed => {
                self.history.clear();
                let (work, scaling) = self.screen.expect("ready");
                let (rect, (mw, mh)) = place(work, scaling);
                let op = c.next_op();
                self.create_op = Some(op);
                c.emit(Effect::Create(op));
                if let Some((_, backdrop, corners)) = self.look {
                    c.emit(Effect::SetBackdrop(backdrop));
                    c.emit(Effect::SetCorners(corners));
                }
                c.emit(Effect::Place(rect));
                c.emit(Effect::SetMinSize(mw, mh));
                c.emit(Effect::Show(rect));
                raise(c, Raised::WindowShowing(rect));
                c.emit(Effect::Activate);
                self.shown_at = Some(rect);
                self.minimized = false;
                self.maximized = false;
                self.page = page;
                self.win = if self.lock_on() {
                    Win::Locked
                } else {
                    Win::Open
                };
                if self.win == Win::Open {
                    raise(c, Raised::PageShown(page));
                }
                raise(c, Raised::HubWindow(self.win, false));
                if self.sign_in.for_good {
                    c.emit(Effect::AutostartRead);
                }
            }
            Win::Locked => {
                self.page = page;
                self.show_again(c);
            }
            Win::Open => {
                self.show_again(c);
                self.go(c, page, true);
            }
        }
    }

    fn show_again(&mut self, c: &mut C) {
        if self.picker_hides {
            return;
        }
        if self.minimized {
            c.emit(Effect::SetMinimized(false));
        }
        c.emit(Effect::Activate);
    }

    /// S3.3, S3.4.
    fn go(&mut self, c: &mut C, p: PageKey, remember: bool) {
        if p == self.page {
            return;
        }
        if remember {
            self.history.push(self.page);
        }
        self.leave(c);
        self.jelly_letters.clear();
        self.page = p;
        raise(c, Raised::PageShown(p));
    }

    fn leave(&mut self, c: &mut C) {
        raise(c, Raised::PageLeft(self.page));
        if view::has_footer(self.page) {
            self.apply_error = None;
        }
        self.restart_line = false;
        self.lock.message = None;
    }

    /// S2.6; `destroy` is false for `WindowLost` and a failed `WindowCreated`.
    fn close(&mut self, c: &mut C, destroy: bool) {
        if self.win == Win::Closed {
            return;
        }
        self.history.clear();
        self.apply_error = None;
        if self.win == Win::Open {
            raise(c, Raised::PageLeft(self.page));
        }
        self.restart_line = false;
        self.win = Win::Closed;
        self.minimized = false;
        self.maximized = false;
        self.picker_hides = false;
        self.jelly_letters.clear();
        self.jelly_shown = false;
        self.lock.closed();
        raise(c, Raised::HubWindow(Win::Closed, false));
        if destroy {
            c.emit(Effect::Destroy);
        }
        c.arm(
            TimerKey::Trim,
            Due::mono(crate::common::Mono(c.now.mono.0 + TRIM_MS), 0),
        );
    }

    /// `motion.md` M7.5: the last five letters typed on General; "jelly" shows the row.
    fn typed(&mut self, key: Option<char>, held: bool) {
        match key {
            Some(k)
                if self.win == Win::Open
                    && self.page == PageKey::General
                    && !held
                    && k.is_ascii_alphabetic() =>
            {
                self.jelly_letters.push(k.to_ascii_lowercase());
                if self.jelly_letters.len() > 5 {
                    self.jelly_letters.remove(0);
                }
                if self.jelly_letters == "jelly" {
                    self.jelly_shown = true;
                }
            }
            _ => self.jelly_letters.clear(),
        }
    }

    fn row_hidden(&self, n: SettingName) -> bool {
        match n {
            SettingName::NotchOnlyPopups => !self.media_keys,
            SettingName::WeatherAutoLocation => cfg!(windows) && !self.location,
            _ => false,
        }
    }

    /// The real value of a row (*State*, S5.6, S5.5 for `Animations`).
    pub fn real(&self, n: SettingName) -> bool {
        if n == SettingName::Animations
            && let Some(on) = self.animations
        {
            return on;
        }
        match n.store() {
            Store::Member(m) => self
                .settings
                .bools
                .get(m)
                .copied()
                .unwrap_or_else(|| holm_view::rows::row(n).is_some_and(|r| r.default)),
            Store::WinterBit(b) => self.settings.winter & i64::from(b) != 0,
            Store::BeamTool => !self.settings.hidden_tools.iter().any(|t| t == "beam"),
            Store::Holm3 => self.gif_auto,
            Store::SignIn => self
                .sign_in
                .waits
                .or(self.sign_in.live.map(|l| l.1))
                .or(self.sign_in.state)
                .unwrap_or(false),
        }
    }

    /// S5.5.
    fn apply(
        &mut self,
        c: &mut C,
        mut rows: Vec<(SettingName, bool)>,
        profile: Option<ProfileDraft>,
    ) {
        let draft_row = rows
            .iter()
            .any(|(n, _)| holm_view::rows::row(*n).is_some_and(|r| is_draft_page(r.page)));
        if profile.is_some() || draft_row {
            self.apply_error = None;
        }
        rows.sort_by_key(|(n, _)| order(*n));
        let mut names: Vec<String> = Vec::new();
        let mut save = false;
        for (n, v) in rows {
            if self.row_hidden(n) {
                continue;
            }
            match n.store() {
                Store::Member("") => continue,
                Store::Member(m) => {
                    self.settings.bools.insert(m.into(), v);
                    c.emit(Effect::Set(m, v.to_string()));
                    save = true;
                }
                Store::WinterBit(b) => {
                    if v {
                        self.settings.winter |= i64::from(b);
                    } else {
                        self.settings.winter &= !i64::from(b);
                    }
                    c.emit(Effect::Set(
                        "WinterFeatures",
                        self.settings.winter.to_string(),
                    ));
                    save = true;
                }
                Store::BeamTool => {
                    self.settings.hidden_tools.retain(|t| t != "beam");
                    if !v {
                        self.settings.hidden_tools.push("beam".into());
                    }
                    let list: Vec<String> = self
                        .settings
                        .hidden_tools
                        .iter()
                        .map(|t| json_text(t))
                        .collect();
                    c.emit(Effect::Set(
                        "HomeHiddenTools",
                        format!("[{}]", list.join(",")),
                    ));
                    save = true;
                }
                Store::Holm3 => {
                    self.gif_auto = v;
                    c.emit(Effect::SaveHolm3(self.lock.wait, v));
                }
                Store::SignIn => {
                    self.autostart(v);
                    continue;
                }
            }
            if let Some(m) = n.member()
                && !names.iter().any(|x| x == m)
            {
                names.push(m.into());
            }
        }
        // The sign-in change is sent after the settings (S5.5 step 2: asynchronous).
        if self.sign_in.permit
            && let Some(on) = self.sign_in.waits.take()
        {
            self.send_autostart(c, on);
        }
        if save {
            c.emit(Effect::SaveSettings);
        }
        if !names.is_empty() {
            raise(c, Raised::SettingsChanged(names, Origin::User));
        }
        if let Some(p) = profile {
            raise(c, Raised::ProfileApplied(p));
        }
    }

    /// S5.6: staged here; sent at once with the permit, else on `PermitOpen`.
    fn autostart(&mut self, on: bool) {
        if self.sign_in.for_good {
            self.sign_in.waits = Some(on);
        }
    }

    fn send_autostart(&mut self, c: &mut C, on: bool) {
        let op = c.next_op();
        self.sign_in.live = Some((op, on));
        c.emit(Effect::Autostart { op, on });
    }
}

/// A JSON text literal.
fn json_text(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;

//! `notch-cards.md` part 2 `Cards`: the sources, the pop-out slot, the card slot and its queue, open and closed, and the
//! one closing rule. Pure: every call gets `now` (ms of `Mono`) and the local minute of the day; what must happen comes
//! back as `Out`. The area `overlay` wraps it (timers, facts, the shell).

use super::silence::{self, Context, Kind, Quiet};
use crate::common::{Refusal, Sender, Verdict};
use holm_view::PageKey;
use holm_view::cards::*;
use std::collections::VecDeque;

pub const HOVER_MS: u64 = 140;
pub const LEAVE_MS: u64 = 300;
pub const IGNORE_LEAVE_MS: u64 = 250;
pub const VOLUME_MS: u64 = 1_600;
pub const REFRESH_MS: u64 = 500;
pub const SHARE_DRAG_MS: u64 = 3_000;
pub const SHARE_LEFT_MS: u64 = 250;
pub const PICK_LEAVE_MS: u64 = 900;
pub const PICK_DIALOG_MS: u64 = 12_000;
pub const STAY_CLOSED_PX: f64 = 3.0;

/// The ways of closing, W1 to W12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Leave,
    ClickOutside,
    Shortcut,
    Escape,
    KeyboardGone,
    Share,
    Picking,
    Opened,
    Phone,
    NewCard,
    Picker,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Timer {
    Hover,
    Leave,
    Slot,
    Volume,
    Card,
    Download,
    ShareEnd,
    Refresh,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PopLook {
    Peek(PeekLook),
    Message(MessageLook),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PopoutReq {
    pub kind: PopoutKind,
    pub look: PopLook,
    pub length: Option<u64>,
    pub sender: Option<Sender>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardReq {
    pub kind: CardKind,
    pub id: u64,
    pub look: CardLook,
    pub buttons: Vec<CardButton>,
    pub auto_hide: Option<u64>,
    pub waits: bool,
    pub running: bool,
    pub line: Option<(PeekLook, u64)>,
}

impl CardReq {
    fn key(&self) -> (CardKind, u64) {
        (self.kind, self.id)
    }
    /// Step 4.4: none while waiting or running, else 5 s, brought into 4 to 60 s.
    fn hide_len(&self) -> Option<u64> {
        (!self.waits && !self.running).then(|| self.auto_hide.unwrap_or(5_000).clamp(4_000, 60_000))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Button(u8),
    Picture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Open,
    ClosedRoom,
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vis {
    Shown,
    HiddenFullscreen,
    HiddenByChoice,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShareDrag {
    Over { from_shelf: bool },
    Left,
    Dropped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub logo: String,
    pub title: String,
    pub started: u64,
    pub muted: bool,
}

/// One variant per field of `Sources` (*State*).
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Dictation(bool),
    Call(Option<Call>),
    Download(Option<u64>),
    MediaPlaying(bool),
    PlayerShown(bool),
    Timer(Option<bool>),
    FocumonLive(bool),
    ChoosingPlace(bool),
    Unread {
        count: u32,
        logos: u32,
        senders: Vec<String>,
    },
    UpdateAvailable(bool),
    MicInUse(bool),
    CameraInUse(bool),
    AiRings(u8),
    PickerOpen(bool),
    SliderDragged(bool),
}

/// The settings of the *State* table this part reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub closed_notch_messages: bool,
    pub mini_idle: bool,
    pub hide_over_browsers: bool,
    pub hide_notch: bool,
    pub privacy: bool,
    pub ai_usage: bool,
    pub ai_rings: bool,
    pub show_verity: bool,
    pub verity_in_closed_notch: bool,
    pub collapsed_scale: f32,
    pub expanded_scale: f32,
    pub expanded_width: f32,
    pub home_sections: Vec<SectionId>,
    pub home_hidden: Vec<SectionId>,
    pub home_swapped: Vec<SectionId>,
    pub home_tools: Vec<ToolId>,
    pub home_hidden_tools: Vec<ToolId>,
    pub quiet: Quiet,
    pub mute_pop_outs: bool,
    pub notes: bool,
    pub reminders: bool,
    pub calculator: bool,
    pub web_search: bool,
    pub totp: bool,
    pub clipboard_history: bool,
    pub app_volume: bool,
    pub color_picker: bool,
    pub air_drop: bool,
    pub beam_text: bool,
    pub bounce: bool,
    pub bounce_level: u8,
    /// Capabilities of step 11.2.
    pub can_mixer: bool,
    pub can_pick_colour: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            closed_notch_messages: true,
            mini_idle: false,
            hide_over_browsers: false,
            hide_notch: false,
            privacy: true,
            ai_usage: false,
            ai_rings: true,
            show_verity: false,
            verity_in_closed_notch: false,
            collapsed_scale: 1.0,
            expanded_scale: 1.0,
            expanded_width: 520.0,
            home_sections: SectionId::DEFAULT.to_vec(),
            home_hidden: vec![],
            home_swapped: vec![],
            home_tools: ToolId::DEFAULT.to_vec(),
            home_hidden_tools: vec![],
            quiet: Quiet::default(),
            mute_pop_outs: false,
            notes: true,
            reminders: true,
            calculator: true,
            web_search: true,
            totp: true,
            clipboard_history: true,
            app_volume: true,
            color_picker: true,
            air_drop: true,
            beam_text: false,
            bounce: true,
            bounce_level: 1,
            can_mixer: true,
            can_pick_colour: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum In {
    Started,
    Ending,
    Resumed,
    Settings(Settings),
    FrontWindow {
        fullscreen: bool,
        program: Option<String>,
        maximized: bool,
        on_notch_display: bool,
    },
    ShortcutTaken(bool),
    DragStarted,
    DraggingPosition(bool),
    SwallowClick(bool),
    ClickOutside,
    HotKey,
    Escape,
    KeyboardGone,
    Typing(bool),
    PointerEntered {
        on_ring: bool,
    },
    PointerLeft,
    PointerMoved {
        x: f64,
        y: f64,
    },
    Clicked {
        left: bool,
        target: Option<ClickTarget>,
    },
    RowRemovedUnderPointer,
    CardButton(u8),
    CardPicture,
    Measured {
        share: Option<f32>,
        open: Option<f32>,
    },
    ToolButton(ToolId),
    ClockClicked,
    PinClicked,
    CustomizeClicked,
    MenuOpened,
    MenuClosed,
    ToggleMute,
    MenuOpen(PageKey),
    Quit,
    ShareDrag(ShareDrag),
    TargetPicking(Option<bool>),
    Popout(PopoutReq),
    Card(CardReq),
    CardDone(CardKind, u64),
    CloseNotch {
        stay_closed: bool,
    },
    OpenNotch,
    Instrument(bool),
    AnimationsInForce(bool),
    VolumeChanged {
        level: f32,
        muted: bool,
    },
    Source(Source),
    PhoneLink(bool),
    Busy(bool),
    CallsBusy(bool),
    Timer(Timer),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Arm(Timer, u64),
    Every(Timer, u64),
    Disarm(Timer),
    View(Box<NotchView>),
    Shape(Size, bool, bool),
    NotchCanShow(bool),
    TaskCardBusy(bool),
    NotchReady,
    NotchOpened,
    AiPageShown(bool),
    PageShown(Page),
    ShareView(bool),
    Spot(Spot),
    MessageHeard,
    PopoutShown(PopoutKind, bool),
    PopoutRefused(PopoutKind, Refusal),
    CardShown(CardKind, u64, bool),
    CardRefused(CardKind, u64, Refusal),
    CardAnswered(CardKind, u64, Answer),
    CardTimedOut(CardKind, u64),
    CardDismissed(CardKind, u64),
    CardVisible(CardKind, u64, bool),
    StoreAnswer(bool),
    Closed(Way),
    ClosableOpen(bool),
    Visibility(Vis),
    ClosedMediaShown(bool),
    ShareViewEnded,
    OpenWindow(PageKey),
    StartPicker,
    SetMute(bool),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notch {
    Closed,
    Open { from_x: bool },
    Fullscreen,
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
enum Pop {
    Empty,
    Peek {
        look: PeekLook,
        until: u64,
        of_card: bool,
    },
    Message {
        look: MessageLook,
        until: u64,
        kind: PopoutKind,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hide {
    None,
    Running(u64),
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
struct Slotted {
    req: CardReq,
    verdict: Verdict,
    hide: Hide,
    shown: bool,
    visible: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
enum Queued {
    Card(CardReq, Verdict),
    Pop(PopoutReq, Verdict),
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Sources {
    dictation: bool,
    call: Option<Call>,
    download: Option<u64>,
    media_playing: bool,
    player_shown: bool,
    timer: Option<bool>,
    focumon_live: bool,
    choosing_place: bool,
    unread: u32,
    logos: u32,
    senders: Vec<String>,
    update_available: bool,
    mic_in_use: bool,
    camera_in_use: bool,
    rings: u8,
    fullscreen_here: bool,
    maximized_browser_here: bool,
    menu_open: bool,
    picker_open: bool,
    dragging_position: bool,
    slider_dragged: bool,
    typing: bool,
}

/// The facts derived each turn, kept to send only changes.
#[derive(Clone, Debug, PartialEq, Default)]
struct Sent {
    can_show: Option<bool>,
    busy: Option<bool>,
    closable: Option<bool>,
    vis: Option<Vis>,
    share: Option<bool>,
    spot: Option<Spot>,
    media: Option<bool>,
    ai_page: Option<bool>,
    size: Option<Size>,
    hover: bool,
    view: Option<NotchView>,
}

#[derive(Debug)]
pub struct Cards {
    s: Settings,
    src: Sources,
    notch: Notch,
    page: Page,
    pop: Pop,
    number: u32,
    volume: Option<(f32, bool, u64)>,
    card: Option<Slotted>,
    waiting: VecDeque<Queued>,
    held: Option<CardReq>,
    hovering: bool,
    leaving: bool,
    entered_on_ring: bool,
    pointer_over: bool,
    pointer: Option<(f64, f64)>,
    stay_closed: Option<(f64, f64)>,
    ignore_leave_until: u64,
    swallow: bool,
    shortcut_taken: bool,
    sharing: bool,
    picking: Option<bool>,
    phone_view: bool,
    beam_busy: bool,
    calls_busy: bool,
    measured: (Option<f32>, Option<f32>),
    instrument: bool,
    animations: bool,
    refresh: bool,
    no_animate: bool,
    started: bool,
    sent: Sent,
    now: u64,
    minute: u32,
    pub(crate) out: Vec<Out>,
}

impl Default for Cards {
    fn default() -> Self {
        Self {
            s: Settings::default(),
            src: Sources::default(),
            notch: Notch::Closed,
            page: Page::Home,
            pop: Pop::Empty,
            number: 0,
            volume: None,
            card: None,
            waiting: VecDeque::new(),
            held: None,
            hovering: false,
            leaving: false,
            entered_on_ring: false,
            pointer_over: false,
            pointer: None,
            stay_closed: None,
            ignore_leave_until: 0,
            swallow: false,
            shortcut_taken: false,
            sharing: false,
            picking: None,
            phone_view: false,
            beam_busy: false,
            calls_busy: false,
            measured: (None, None),
            instrument: false,
            animations: true,
            refresh: false,
            no_animate: true,
            started: false,
            sent: Sent::default(),
            now: 0,
            minute: 0,
            out: Vec::new(),
        }
    }
}

/// OVL-010: browsers by the whole program name, in any case.
pub fn is_browser(program: &str) -> bool {
    let p = program.trim().to_lowercase();
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    [
        "chrome",
        "msedge",
        "firefox",
        "brave",
        "opera",
        "opera_gx",
        "vivaldi",
        "librewolf",
        "waterfox",
        "floorp",
        "zen",
        "thorium",
        "chromium",
        "arc",
        "iexplore",
        "google chrome",
        "google-chrome",
        "chromium-browse",
        "firefox-bin",
        "microsoft edge",
        "microsoft-edge",
        "brave browser",
        "brave-browser",
        "zen browser",
        "safari",
    ]
    .contains(&p)
}

impl Cards {
    // ------------------------------------------------------------ helpers

    fn o(&mut self, o: Out) {
        self.out.push(o);
    }
    fn arm(&mut self, t: Timer, ms: u64) {
        let at = self.now + ms;
        self.o(Out::Arm(t, at));
    }
    fn hide_in_force(&self) -> bool {
        self.s.hide_notch && !self.shortcut_taken
    }
    fn is_open(&self) -> bool {
        matches!(self.notch, Notch::Open { .. })
    }
    fn share_shows(&self) -> bool {
        self.sharing || self.picking.is_some()
    }
    fn pinned(&self) -> bool {
        matches!(self.page, Page::BigClock { pinned: true, .. })
    }
    fn ctx(&self) -> Context {
        Context {
            quiet: self.s.quiet.clone(),
            muted: self.s.mute_pop_outs,
            fullscreen: self.src.fullscreen_here,
            hidden_by_choice: self.hide_in_force(),
        }
    }
    fn decide(&self, k: Kind, sender: Option<&Sender>) -> Verdict {
        silence::decide(k, sender, self.minute, &self.ctx())
    }
    /// Step 4.8.
    fn drawable(&self, c: &Slotted) -> bool {
        !self.src.fullscreen_here && !(c.verdict == Verdict::RunOutUnseen && self.hide_in_force())
    }
    /// The card is drawn on the closed notch (not covered by the open notch or the share view).
    fn card_drawn(&self) -> bool {
        self.card.as_ref().is_some_and(|c| self.drawable(c))
    }
    fn card_visible(&self) -> bool {
        self.card_drawn() && !self.is_open() && !self.share_shows()
    }
    fn needs_screen(&self) -> bool {
        self.card_drawn() || self.phone_view || self.share_shows()
    }
    fn on_screen(&self) -> bool {
        match self.notch {
            Notch::Fullscreen => false,
            Notch::Hidden => self.needs_screen(),
            _ => true,
        }
    }
    fn volume_live(&self) -> bool {
        self.volume.is_some_and(|v| v.2 > self.now)
    }
    fn open_allowed(&self, hover: bool) -> bool {
        !(self.card_drawn()
            || self.share_shows()
            || self.phone_view
            || self.src.picker_open
            || self.src.dragging_position
            || self.src.menu_open
            || self.notch == Notch::Fullscreen
            || (hover && (self.notch == Notch::Hidden || self.stay_closed.is_some())))
    }
    fn shortcut_allowed(&self) -> bool {
        !(self.src.fullscreen_here
            || self.phone_view
            || self.src.picker_open
            || self.src.dragging_position)
    }

    // ------------------------------------------------------------ entry

    pub fn handle(&mut self, now: u64, minute: u32, i: In) {
        self.now = now;
        self.minute = minute;
        match i {
            In::Started => self.start(),
            In::Ending => {
                if self.is_open() {
                    self.close(Way::Escape);
                }
            }
            In::Resumed => {}
            In::Settings(s) => self.settings(s),
            In::FrontWindow {
                fullscreen,
                program,
                maximized,
                on_notch_display,
            } => {
                self.src.maximized_browser_here =
                    maximized && on_notch_display && program.as_deref().is_some_and(is_browser);
                self.fullscreen(fullscreen);
            }
            In::ShortcutTaken(b) => {
                let before = self.hide_in_force();
                self.shortcut_taken = b;
                self.force_moved(before);
            }
            In::DragStarted => {
                if let Some(c) = &self.card
                    && !c.req.running
                    && self.drawable(c)
                {
                    self.dismiss();
                }
                self.waiting
                    .retain(|q| !matches!(q, Queued::Card(c, _) if !c.running && c.waits));
            }
            In::DraggingPosition(b) => self.src.dragging_position = b,
            In::SwallowClick(b) => self.swallow = b,
            In::ClickOutside => self.click_outside(),
            In::HotKey => {
                if self.is_open() {
                    self.close(Way::Shortcut);
                } else if self.shortcut_allowed() {
                    self.open(Page::Home);
                }
            }
            In::Escape => {
                if self.is_open() {
                    self.close(Way::Escape);
                }
            }
            In::KeyboardGone => {
                if self.is_open() && !self.pointer_over {
                    self.close(Way::KeyboardGone);
                }
            }
            In::Typing(b) => self.src.typing = b,
            In::PointerEntered { on_ring } => self.entered(on_ring),
            In::PointerLeft => self.left(),
            In::PointerMoved { x, y } => {
                self.pointer = Some((x, y));
                if let Some((sx, sy)) = self.stay_closed
                    && ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() > STAY_CLOSED_PX
                {
                    self.stay_closed = None;
                }
            }
            In::Clicked { left, target } => self.clicked(left, target),
            In::RowRemovedUnderPointer => self.ignore_leave_until = now + IGNORE_LEAVE_MS,
            In::CardButton(id) => self.button(id),
            In::CardPicture => {
                if let Some(c) = self.card.take() {
                    self.o(Out::CardAnswered(c.req.kind, c.req.id, Answer::Picture));
                    self.card_gone(&c);
                }
            }
            In::Measured { share, open } => {
                if share.is_some() {
                    self.measured.0 = share;
                }
                if open.is_some() {
                    self.measured.1 = open;
                }
            }
            In::ToolButton(t) => self.tool(t),
            In::ClockClicked => {
                self.page = match self.page {
                    Page::Home => Page::BigClock {
                        pinned: false,
                        customising: false,
                    },
                    Page::BigClock {
                        pinned: false,
                        customising: false,
                    } => Page::Home,
                    p => p,
                };
            }
            In::PinClicked => {
                if let Page::BigClock {
                    pinned,
                    customising,
                } = self.page
                {
                    self.page = Page::BigClock {
                        pinned: !pinned,
                        customising,
                    };
                    if pinned
                        && !self.pointer_over
                        && self.is_open()
                        && self.notch != (Notch::Open { from_x: true })
                    {
                        self.arm_leave();
                    }
                }
            }
            In::CustomizeClicked => {
                if let Page::BigClock {
                    pinned,
                    customising,
                } = self.page
                {
                    self.page = Page::BigClock {
                        pinned,
                        customising: !customising,
                    };
                }
            }
            In::MenuOpened => {
                self.src.menu_open = true;
                self.stop_hover();
            }
            In::MenuClosed => {
                self.src.menu_open = false;
                if !self.pointer_over
                    && !self.src.typing
                    && self.notch == (Notch::Open { from_x: false })
                    && !self.pinned()
                {
                    self.arm_leave();
                }
            }
            In::ToggleMute => {
                self.s.mute_pop_outs = !self.s.mute_pop_outs;
                let m = self.s.mute_pop_outs;
                self.o(Out::SetMute(m));
            }
            In::MenuOpen(p) => {
                self.close_notch(true);
                self.o(Out::OpenWindow(p));
            }
            In::Quit => self.o(Out::Quit),
            In::ShareDrag(d) => self.share_drag(d),
            In::TargetPicking(p) => self.target_picking(p),
            In::Popout(r) => self.popout(r),
            In::Card(r) => self.card_request(r),
            In::CardDone(k, id) => {
                if self.card.as_ref().is_some_and(|c| c.req.key() == (k, id)) {
                    let c = self.card.take().unwrap();
                    self.card_gone(&c);
                } else if self.held.as_ref().is_some_and(|c| c.key() == (k, id)) {
                    self.held = None;
                } else {
                    self.waiting
                        .retain(|q| !matches!(q, Queued::Card(c, _) if c.key() == (k, id)));
                }
            }
            In::CloseNotch { stay_closed } => self.close_notch(stay_closed),
            In::OpenNotch => {
                let menu = self.src.menu_open;
                self.src.menu_open = false;
                if !self.is_open() && self.open_allowed(false) {
                    self.open(Page::Home);
                }
                self.src.menu_open = menu;
            }
            In::Instrument(b) => self.instrument = b,
            In::AnimationsInForce(b) => self.animations = b,
            In::VolumeChanged { level, muted } => {
                if !matches!(self.notch, Notch::Fullscreen | Notch::Hidden) {
                    self.volume = Some((level, muted, now + VOLUME_MS));
                    self.arm(Timer::Volume, VOLUME_MS);
                }
            }
            In::Source(s) => self.source(s),
            In::PhoneLink(on) => {
                if on && self.is_open() {
                    self.close(Way::Phone);
                }
                self.phone_view = on;
            }
            In::Busy(b) => self.beam_busy = b,
            In::CallsBusy(b) => self.calls_busy = b,
            In::Timer(t) => self.timer(t),
        }
    }

    // ------------------------------------------------------------ program and settings (step 16)

    fn start(&mut self) {
        self.started = true;
        self.no_animate = true;
        self.notch = if self.hide_in_force() {
            Notch::Hidden
        } else {
            Notch::Closed
        };
        self.settle();
        self.o(Out::NotchReady);
    }

    fn settings(&mut self, s: Settings) {
        let before = self.hide_in_force();
        let toggled = s.hide_notch != self.s.hide_notch;
        if s.collapsed_scale != self.s.collapsed_scale
            || s.expanded_scale != self.s.expanded_scale
            || s.expanded_width != self.s.expanded_width
        {
            self.no_animate = true;
        }
        self.s = s;
        if toggled
            && self
                .card
                .as_ref()
                .is_some_and(|c| c.req.hide_len().is_some())
        {
            self.dismiss();
        }
        self.force_moved(before);
        // 11.5: the open tool's button went away.
        if let Page::Tool(t) = self.page
            && !self.tool_shown(t)
            && !(t == ToolId::Ai && self.s.ai_usage)
        {
            self.page = Page::Home;
            self.o(Out::PageShown(Page::Home));
        }
    }

    /// The notch state table's last paragraph: `HideNotch` coming into or going out of force.
    fn force_moved(&mut self, before: bool) {
        let now = self.hide_in_force();
        if now == before {
            return;
        }
        self.notch = match (self.notch, now) {
            (Notch::Closed, true) => {
                self.stop_hover();
                Notch::Hidden
            }
            (Notch::Open { .. }, true) => {
                self.disarm_leave();
                Notch::Open { from_x: true }
            }
            (Notch::Hidden, false) => Notch::Closed,
            (Notch::Open { .. }, false) => Notch::Open { from_x: false },
            (n, _) => n,
        };
    }

    // ------------------------------------------------------------ sources

    fn source(&mut self, s: Source) {
        match s {
            Source::Dictation(b) => self.src.dictation = b,
            Source::Call(c) => self.src.call = c,
            Source::Download(d) => {
                if let Some(started) = d
                    && self.src.download != d
                {
                    self.o(Out::Arm(Timer::Download, started + 4_000));
                }
                self.src.download = d;
            }
            Source::MediaPlaying(b) => self.src.media_playing = b,
            Source::PlayerShown(b) => self.src.player_shown = b,
            Source::Timer(t) => self.src.timer = t,
            Source::FocumonLive(b) => self.src.focumon_live = b,
            Source::ChoosingPlace(b) => self.src.choosing_place = b,
            Source::Unread {
                count,
                logos,
                senders,
            } => {
                self.src.unread = count;
                self.src.logos = logos;
                self.src.senders = senders;
            }
            Source::UpdateAvailable(b) => self.src.update_available = b,
            Source::MicInUse(b) => self.src.mic_in_use = b,
            Source::CameraInUse(b) => self.src.camera_in_use = b,
            Source::AiRings(n) => self.src.rings = n.min(2),
            Source::PickerOpen(b) => self.src.picker_open = b,
            Source::SliderDragged(b) => self.src.slider_dragged = b,
        }
    }

    // ------------------------------------------------------------ timers

    fn timer(&mut self, t: Timer) {
        match t {
            Timer::Hover => {
                self.hovering = false;
                if self.pointer_over && self.notch == Notch::Closed && self.open_allowed(true) {
                    let page = if self.entered_on_ring {
                        Page::Tool(ToolId::Ai)
                    } else {
                        Page::Home
                    };
                    self.open(page);
                }
            }
            Timer::Leave => {
                self.leaving = false;
                if !self.is_open() {
                    return;
                }
                if self.src.menu_open || self.src.typing || self.src.slider_dragged {
                    self.arm_leave();
                } else if !self.pinned() {
                    self.close(Way::Leave);
                }
            }
            Timer::Slot => {
                let until = match &self.pop {
                    Pop::Peek { until, .. } | Pop::Message { until, .. } => *until,
                    Pop::Empty => return,
                };
                if self.now >= until {
                    self.pop = Pop::Empty;
                }
            }
            Timer::Volume => {
                if !self.volume_live() {
                    self.volume = None;
                }
            }
            Timer::Card => self.card_timer(),
            Timer::Download => {}
            Timer::ShareEnd => {
                if self.share_shows() {
                    self.sharing = false;
                    self.picking = None;
                    self.o(Out::ShareViewEnded);
                }
            }
            Timer::Refresh => {
                // The call time and the live texts are rebuilt by the view at settle.
                self.sent.view = None;
            }
        }
    }

    // ------------------------------------------------------------ opening (step 5)

    fn stop_hover(&mut self) {
        if self.hovering {
            self.hovering = false;
        }
        self.o(Out::Disarm(Timer::Hover));
    }
    fn arm_leave(&mut self) {
        self.leaving = true;
        self.arm(Timer::Leave, LEAVE_MS);
    }
    fn disarm_leave(&mut self) {
        if self.leaving {
            self.leaving = false;
            self.o(Out::Disarm(Timer::Leave));
        }
    }

    fn open(&mut self, page: Page) {
        self.stop_hover();
        let from_x = self.notch == Notch::Hidden;
        self.notch = Notch::Open { from_x };
        if self.page != page {
            self.page = page;
        }
        self.o(Out::PageShown(page));
        self.o(Out::NotchOpened);
        if !self.refresh {
            self.refresh = true;
            self.o(Out::Every(Timer::Refresh, REFRESH_MS));
        }
    }

    fn entered(&mut self, on_ring: bool) {
        self.pointer_over = true;
        self.disarm_leave();
        if let Some(after) = self.picking {
            if after {
                self.picking = Some(false);
            }
            self.o(Out::Disarm(Timer::ShareEnd));
        }
        if self.notch == Notch::Closed && self.open_allowed(true) {
            self.entered_on_ring = on_ring;
            self.hovering = true;
            self.arm(Timer::Hover, HOVER_MS);
        }
    }

    fn left(&mut self) {
        if self.now < self.ignore_leave_until {
            return;
        }
        self.pointer_over = false;
        if self.hovering {
            self.stop_hover();
        }
        if let Some(after) = self.picking {
            self.arm(
                Timer::ShareEnd,
                if after { PICK_DIALOG_MS } else { PICK_LEAVE_MS },
            );
        }
        if self.notch == (Notch::Open { from_x: false }) && !self.pinned() {
            self.arm_leave();
        }
    }

    fn clicked(&mut self, left: bool, target: Option<ClickTarget>) {
        self.stay_closed = None;
        if !left || self.swallow {
            return;
        }
        if self.is_open() {
            return;
        }
        // TLB-029: an empty spot of the screenshot card puts it away.
        if target.is_none()
            && self.card_visible()
            && self
                .card
                .as_ref()
                .is_some_and(|c| c.req.kind == CardKind::Screenshot)
        {
            self.dismiss();
            return;
        }
        if self.notch == Notch::Closed && self.open_allowed(false) {
            let page = if target == Some(ClickTarget::Ring) {
                Page::Tool(ToolId::Ai)
            } else {
                Page::Home
            };
            self.open(page);
        }
    }

    // ------------------------------------------------------------ closing (steps 6, 7)

    fn click_outside(&mut self) {
        if self.is_open() && !self.pinned() {
            self.close(Way::ClickOutside);
        }
        if self.notch != Notch::Fullscreen {
            self.pop = Pop::Empty;
            self.volume = None;
            if self
                .card
                .as_ref()
                .is_some_and(|c| matches!(c.hide, Hide::Running(_)) && self.drawable(c))
            {
                self.dismiss();
            }
        }
    }

    fn close_notch(&mut self, stay_closed: bool) {
        if self.is_open() {
            self.close(Way::Opened);
        }
        if stay_closed && self.pointer_over {
            self.stay_closed = self.pointer;
        }
    }

    /// Step 7: the one closing rule.
    fn close(&mut self, way: Way) {
        if !self.is_open() {
            return;
        }
        self.o(Out::Closed(way));
        if self.page != Page::Home {
            self.page = Page::Home;
        }
        self.o(Out::PageShown(Page::Home));
        if let Some(h) = self.held.clone() {
            let mut c = self.ctx();
            c.fullscreen = false;
            let v = silence::decide(Kind::C(CardKind::Achievement), None, self.minute, &c);
            if !matches!(v, Verdict::Show | Verdict::ShowNoSound) {
                self.held = None;
                self.o(Out::CardRefused(h.kind, h.id, Refusal::Silenced(v)));
            }
        }
        self.notch = if way == Way::Fullscreen {
            Notch::Fullscreen
        } else if self.hide_in_force() {
            Notch::Hidden
        } else {
            Notch::Closed
        };
        self.disarm_leave();
        self.o(Out::Disarm(Timer::Hover));
        if matches!(way, Way::Picker | Way::Fullscreen) {
            self.no_animate = true;
        }
    }

    // ------------------------------------------------------------ fullscreen (step 8)

    fn fullscreen(&mut self, on: bool) {
        if on == self.src.fullscreen_here {
            return;
        }
        if on {
            if self.is_open() {
                self.close(Way::Fullscreen);
            }
            self.src.fullscreen_here = true;
            self.notch = Notch::Fullscreen;
            self.stop_hover();
            self.pop = Pop::Empty;
            self.volume = None;
            if let Some(c) = &mut self.card
                && c.verdict != Verdict::RunOutUnseen
                && c.hide != Hide::None
            {
                c.hide = Hide::Stopped;
            }
            if self.card.is_some() {
                self.o(Out::Disarm(Timer::Card));
                self.rearm_card();
            }
        } else {
            self.src.fullscreen_here = false;
            self.notch = if self.hide_in_force() {
                Notch::Hidden
            } else {
                Notch::Closed
            };
            self.page = Page::Home;
            let drawable = self.card_drawn();
            if let Some(c) = &mut self.card
                && drawable
                && c.hide == Hide::Stopped
                && let Some(len) = c.req.hide_len()
            {
                c.hide = Hide::Running(self.now + len);
                self.o(Out::Arm(Timer::Card, self.now + len));
            }
        }
    }

    // ------------------------------------------------------------ share and phone (step 9)

    fn share_drag(&mut self, d: ShareDrag) {
        match d {
            ShareDrag::Over { from_shelf } => {
                if self.beam_busy || self.calls_busy || self.phone_view || from_shelf {
                    return;
                }
                if self.is_open() {
                    self.close(Way::Share);
                }
                self.sharing = true;
                self.arm(Timer::ShareEnd, SHARE_DRAG_MS);
            }
            ShareDrag::Left => {
                if self.share_shows() {
                    self.arm(Timer::ShareEnd, SHARE_LEFT_MS);
                }
            }
            ShareDrag::Dropped => {
                if self.share_shows() {
                    self.sharing = false;
                    self.picking = None;
                    self.o(Out::Disarm(Timer::ShareEnd));
                }
            }
        }
    }

    fn target_picking(&mut self, p: Option<bool>) {
        match p {
            Some(after) => {
                if self.is_open() {
                    self.close(Way::Picking);
                }
                self.picking = Some(after);
                if !self.pointer_over {
                    self.arm(
                        Timer::ShareEnd,
                        if after { PICK_DIALOG_MS } else { PICK_LEAVE_MS },
                    );
                }
            }
            None => {
                if self.picking.is_some() {
                    self.picking = None;
                    if !self.sharing {
                        self.o(Out::Disarm(Timer::ShareEnd));
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ pop-outs (step 3)

    fn popout(&mut self, r: PopoutReq) {
        let kind = r.kind;
        let v = self.decide(Kind::P(kind), r.sender.as_ref());
        if kind == PopoutKind::Message {
            let mut c = self.ctx();
            c.fullscreen = false;
            c.hidden_by_choice = false;
            if silence::decide(Kind::P(kind), r.sender.as_ref(), self.minute, &c) == Verdict::Show {
                self.o(Out::MessageHeard);
            }
        }
        match v {
            Verdict::Wait => {
                self.queue_pop(r, v);
                return;
            }
            Verdict::Show | Verdict::ShowNoSound => {}
            _ => {
                self.o(Out::PopoutRefused(kind, Refusal::Silenced(v)));
                return;
            }
        }
        if kind == PopoutKind::UpdateOffer
            && (self.pointer_over
                || self.card.is_some()
                || self.pop != Pop::Empty
                || self.share_shows()
                || self.beam_busy)
        {
            self.o(Out::PopoutRefused(kind, Refusal::Busy));
            return;
        }
        self.show_pop(r, v);
    }

    fn show_pop(&mut self, r: PopoutReq, v: Verdict) {
        if matches!(
            self.notch,
            Notch::Fullscreen | Notch::Hidden | Notch::Open { .. }
        ) {
            self.o(Out::PopoutRefused(r.kind, Refusal::Silenced(v)));
            return;
        }
        let len = match (&r.look, r.kind) {
            (_, PopoutKind::UpdateOffer | PopoutKind::UpdateNote) => 8_000,
            (PopLook::Message(_), _) => 5_000,
            (PopLook::Peek(_), _) => r.length.map_or(3_000, |l| l.clamp(4_000, 8_000)),
        };
        let until = self.now + len;
        self.pop = match r.look {
            PopLook::Peek(look) => Pop::Peek {
                look,
                until,
                of_card: false,
            },
            PopLook::Message(look) => Pop::Message {
                look,
                until,
                kind: r.kind,
            },
        };
        self.number += 1;
        self.o(Out::Arm(Timer::Slot, until));
        self.o(Out::PopoutShown(r.kind, v != Verdict::ShowNoSound));
    }

    fn queue_pop(&mut self, r: PopoutReq, v: Verdict) {
        if let Some(q) = self
            .waiting
            .iter_mut()
            .find(|q| matches!(q, Queued::Pop(p, _) if p.kind == r.kind))
        {
            *q = Queued::Pop(r, v);
        } else {
            self.waiting.push_back(Queued::Pop(r, v));
        }
    }

    /// 4.2: a card's line over a busy card slot.
    fn line(&mut self, look: PeekLook, ms: u64) -> bool {
        if matches!(
            self.notch,
            Notch::Fullscreen | Notch::Hidden | Notch::Open { .. }
        ) {
            return false;
        }
        let until = self.now + ms;
        self.pop = Pop::Peek {
            look,
            until,
            of_card: true,
        };
        self.number += 1;
        self.o(Out::Arm(Timer::Slot, until));
        true
    }

    // ------------------------------------------------------------ cards (step 4)

    fn card_request(&mut self, r: CardReq) {
        let key = r.key();
        // 4.1: update in place.
        if let Some(c) = &mut self.card
            && c.req.key() == key
        {
            let len = r.hide_len();
            c.hide = match (len, c.hide) {
                (Some(_), Hide::Stopped) => Hide::Stopped,
                (Some(l), _) => Hide::Running(self.now + l),
                (None, _) if c.verdict == Verdict::RunOutUnseen || self.src.fullscreen_here => {
                    Hide::Stopped
                }
                (None, _) => Hide::None,
            };
            c.req = r;
            self.rearm_card();
            return;
        }
        if let Some(q) = self
            .waiting
            .iter_mut()
            .find(|q| matches!(q, Queued::Card(c, _) if c.key() == key))
        {
            if let Queued::Card(c, _) = q {
                *c = r;
            }
            return;
        }
        if r.kind == CardKind::Achievement {
            if self.held.is_some() || self.is_open() {
                self.held = Some(r);
                return;
            }
            if self
                .card
                .as_ref()
                .is_some_and(|c| c.req.kind == CardKind::Achievement)
            {
                let v = self.card.as_ref().unwrap().verdict;
                self.card = None;
                self.place(r, v);
                return;
            }
        }
        let v = self.decide(Kind::C(r.kind), None);
        match v {
            Verdict::Show | Verdict::ShowNoSound | Verdict::RunOutUnseen => {}
            Verdict::Wait => {
                self.waiting.push_back(Queued::Card(r, v));
                return;
            }
            _ => {
                self.o(Out::CardRefused(r.kind, r.id, Refusal::Silenced(v)));
                return;
            }
        }
        if r.kind == CardKind::Message
            && (self.notch != Notch::Closed
                || self.share_shows()
                || self.phone_view
                || self
                    .card
                    .as_ref()
                    .is_some_and(|c| c.req.kind != CardKind::Message))
        {
            self.o(Out::CardRefused(r.kind, r.id, Refusal::Busy));
            return;
        }
        self.take_slot(r, v);
    }

    fn take_slot(&mut self, r: CardReq, v: Verdict) {
        let Some(cur) = self.card.clone() else {
            if matches!(r.kind, CardKind::Usb | CardKind::DownloadDone) && self.share_shows() {
                return self.busy(r, v);
            }
            return self.place(r, v);
        };
        let strong = matches!(
            r.kind,
            CardKind::Call | CardKind::StreamOffer | CardKind::CallWait
        );
        if strong {
            self.card = None;
            if cur.req.kind.queues() || cur.req.waits || cur.req.running {
                self.visible_false(&cur);
                self.waiting.push_front(Queued::Card(cur.req, cur.verdict));
            } else {
                self.o(Out::CardTimedOut(cur.req.kind, cur.req.id));
            }
            self.o(Out::Disarm(Timer::Card));
            return self.place(r, v);
        }
        if matches!(r.kind, CardKind::Usb | CardKind::DownloadDone)
            || cur.req.waits
            || cur.req.running
            || (cur.req.kind.queues() && r.kind.queues())
        {
            return self.busy(r, v);
        }
        self.card = None;
        self.visible_false(&cur);
        self.o(Out::CardTimedOut(cur.req.kind, cur.req.id));
        self.o(Out::Disarm(Timer::Card));
        self.place(r, v)
    }

    /// The table of 4.2.
    fn busy(&mut self, r: CardReq, v: Verdict) {
        use CardKind::*;
        let shown = match r.line.clone() {
            Some((look, ms)) => self.line(look, ms),
            None => false,
        };
        match r.kind {
            TimerDone if shown => self.o(Out::CardRefused(r.kind, r.id, Refusal::Busy)),
            k if k.queues() => self.waiting.push_back(Queued::Card(r, v)),
            Achievement => self.o(Out::CardTimedOut(r.kind, r.id)),
            _ => self.o(Out::CardRefused(r.kind, r.id, Refusal::Busy)),
        }
    }

    fn place(&mut self, r: CardReq, v: Verdict) {
        let len = r.hide_len();
        let mut c = Slotted {
            req: r,
            verdict: v,
            hide: Hide::None,
            shown: false,
            visible: None,
        };
        let drawable = self.drawable(&c);
        c.hide = match len {
            Some(l) if drawable || v == Verdict::RunOutUnseen => Hide::Running(self.now + l),
            Some(_) => Hide::Stopped,
            None if drawable => Hide::None,
            None => Hide::Stopped,
        };
        if matches!(
            c.req.kind,
            CardKind::FileOffer | CardKind::PhoneQuestion | CardKind::StreamOffer | CardKind::Call
        ) && self.share_shows()
        {
            self.sharing = false;
            self.picking = None;
            self.o(Out::Disarm(Timer::ShareEnd));
            self.o(Out::ShareViewEnded);
        }
        self.card = Some(c);
        self.rearm_card();
        if drawable {
            self.pop = Pop::Empty;
            self.volume = None;
            if self.is_open() {
                self.close(Way::NewCard);
            }
        }
    }

    fn rearm_card(&mut self) {
        match self.card.as_ref().map(|c| c.hide) {
            Some(Hide::Running(at)) => self.o(Out::Arm(Timer::Card, at)),
            _ => self.o(Out::Disarm(Timer::Card)),
        }
    }

    fn card_timer(&mut self) {
        let Some(c) = &self.card else { return };
        let Hide::Running(at) = c.hide else { return };
        if self.now < at {
            return;
        }
        if self.pointer_over && self.card_visible() {
            let len = c.req.hide_len().unwrap_or(5_000);
            let at = self.now + len;
            self.card.as_mut().unwrap().hide = Hide::Running(at);
            self.o(Out::Arm(Timer::Card, at));
            return;
        }
        let c = self.card.take().unwrap();
        self.o(Out::CardTimedOut(c.req.kind, c.req.id));
        self.card_gone(&c);
    }

    fn button(&mut self, id: u8) {
        let Some(c) = &self.card else { return };
        let Some(b) = c.req.buttons.iter().find(|b| b.id == id).cloned() else {
            return;
        };
        if b.off {
            return;
        }
        let (kind, cid) = c.req.key();
        if kind == CardKind::StoreOffer {
            let first = c.req.buttons.first().map(|b| b.id);
            self.o(Out::StoreAnswer(first == Some(id)));
        } else {
            self.o(Out::CardAnswered(kind, cid, Answer::Button(id)));
        }
        if !b.stays {
            let c = self.card.take().unwrap();
            self.card_gone(&c);
        }
    }

    fn dismiss(&mut self) {
        if let Some(c) = self.card.take() {
            self.o(Out::CardDismissed(c.req.kind, c.req.id));
            self.card_gone(&c);
        }
    }

    fn card_gone(&mut self, c: &Slotted) {
        self.visible_false(c);
        self.o(Out::Disarm(Timer::Card));
        if matches!(self.pop, Pop::Peek { of_card: true, .. }) {
            // The line belongs to a request that could not show; it runs its own time.
        }
    }

    fn visible_false(&mut self, c: &Slotted) {
        if c.req.kind == CardKind::PhoneQuestion && c.visible == Some(true) {
            self.o(Out::CardVisible(c.req.kind, c.req.id, false));
        }
    }

    /// 4.7: drain the queue at the end of a turn.
    fn drain(&mut self) {
        loop {
            if self.card.is_some()
                || self.pop != Pop::Empty
                || self.share_shows()
                || !matches!(self.notch, Notch::Closed | Notch::Hidden)
            {
                return;
            }
            if let Some(h) = self.held.take() {
                let v = Verdict::Show;
                self.place(h, v);
                continue;
            }
            let idx = if self.hide_in_force() {
                let ctx = self.ctx();
                self.waiting.iter().position(|q| {
                    let k = match q {
                        Queued::Card(c, _) => Kind::C(c.kind),
                        Queued::Pop(p, _) => Kind::P(p.kind),
                    };
                    silence::decide(k, None, self.minute, &ctx) == Verdict::Show
                })
            } else if self.waiting.is_empty() {
                None
            } else {
                Some(0)
            };
            let Some(i) = idx else { return };
            match self.waiting.remove(i).unwrap() {
                Queued::Card(r, v) => self.place(r, v),
                Queued::Pop(r, v) => self.show_pop(r, v),
            }
        }
    }

    // ------------------------------------------------------------ tools (steps 10 to 12)

    fn tool_shown(&self, t: ToolId) -> bool {
        use ToolId::*;
        let s = &self.s;
        let on = match t {
            Notes => s.notes,
            Reminders => s.reminders,
            Calculator => s.calculator,
            Search => s.web_search,
            Totp => s.totp,
            Clipboard => s.clipboard_history,
            Mixer => s.app_volume && s.can_mixer,
            Ai => s.ai_usage,
            Color => s.color_picker && s.can_pick_colour,
            Beam => s.air_drop,
            Chats | Settings => true,
        };
        on && !s.home_hidden_tools.contains(&t)
    }

    fn tool(&mut self, t: ToolId) {
        if !self.is_open() {
            return;
        }
        match t {
            ToolId::Chats | ToolId::Settings => {
                self.close_notch(true);
                self.o(Out::OpenWindow(if t == ToolId::Chats {
                    PageKey::Chat
                } else {
                    PageKey::General
                }));
            }
            ToolId::Color => {
                self.close(Way::Picker);
                self.o(Out::StartPicker);
            }
            _ => {
                self.page = if self.page == Page::Tool(t) {
                    Page::Home
                } else {
                    Page::Tool(t)
                };
                let p = self.page;
                self.o(Out::PageShown(p));
            }
        }
    }

    // ------------------------------------------------------------ settle: Pick, facts, view

    fn pick_input(&self, hover: bool) -> PickInput {
        let s = &self.s;
        PickInput {
            open: self.is_open(),
            hidden_fullscreen: self.notch == Notch::Fullscreen,
            sharing: self.sharing,
            picking: self.picking.is_some(),
            slot: match self.pop {
                Pop::Empty => SlotShows::Empty,
                Pop::Peek { of_card, .. } => SlotShows::Peek { of_card },
                Pop::Message { .. } => SlotShows::Message,
            },
            card: self
                .card
                .as_ref()
                .filter(|c| self.drawable(c))
                .map(|c| c.req.buttons.len() >= 3),
            phone_view: self.phone_view,
            volume_live: self.volume_live(),
            dictation: self.src.dictation,
            call: self.src.call.is_some(),
            download_started: self.src.download,
            media_playing: self.src.media_playing,
            timer: self.src.timer.is_some(),
            focumon_live: self.src.focumon_live,
            unread: self.src.unread,
            badge_logos: self.src.logos,
            update_available: self.src.update_available,
            closed_notch_messages: s.closed_notch_messages,
            mini_idle: s.mini_idle,
            hide_over_browsers: s.hide_over_browsers,
            maximized_browser_here: self.src.maximized_browser_here,
            privacy: s.privacy,
            mic_in_use: self.src.mic_in_use,
            camera_in_use: self.src.camera_in_use,
            rings: if s.ai_usage && s.ai_rings {
                self.src.rings
            } else {
                0
            },
            verity: s.show_verity && s.verity_in_closed_notch,
            instrument: self.instrument,
            collapsed_scale: s.collapsed_scale,
            expanded_scale: s.expanded_scale,
            expanded_width: s.expanded_width,
            share_height: self.measured.0,
            open_height: self.measured.1,
            hover_growth: hover,
            now: self.now,
        }
    }

    /// Called once at the end of each turn (steps 1.5 and 4.7).
    pub fn settle(&mut self) {
        if !self.started {
            return;
        }
        self.drain();
        // The card's first drawing and the phone question's visibility.
        let visible = self.card_visible();
        if let Some(c) = &mut self.card {
            let (k, id, v) = (c.req.kind, c.req.id, c.verdict);
            let mut out = Vec::new();
            if visible && !c.shown {
                c.shown = true;
                out.push(Out::CardShown(k, id, v != Verdict::ShowNoSound));
            }
            if k == CardKind::PhoneQuestion
                && c.visible != Some(visible)
                && (visible || c.visible.is_some())
            {
                c.visible = Some(visible);
                out.push(Out::CardVisible(k, id, visible));
            }
            self.out.extend(out);
        }
        // Refresh (10.6).
        let want = self.is_open() || (self.src.call.is_some() && self.on_screen());
        if want != self.refresh {
            self.refresh = want;
            self.o(if want {
                Out::Every(Timer::Refresh, REFRESH_MS)
            } else {
                Out::Disarm(Timer::Refresh)
            });
        }
        let hover = self.pointer_over
            && self.animations
            && self.notch == Notch::Closed
            && self.open_allowed(true);
        let picked = pick(&self.pick_input(hover));
        let flat = pick(&self.pick_input(false)).size;
        let last = self.sent.size;
        if last != Some(picked.size) {
            let hover_only = self.sent.hover != hover && last.is_some() && {
                let prev_flat = if self.sent.hover { None } else { last };
                prev_flat.is_none_or(|p| p == flat)
            };
            let animate = !self.no_animate;
            self.o(Out::Shape(picked.size, animate, hover_only));
            self.sent.size = Some(picked.size);
        }
        self.sent.hover = hover;
        self.no_animate = false;
        let vis = match self.notch {
            Notch::Fullscreen => Vis::HiddenFullscreen,
            Notch::Hidden if !self.needs_screen() => Vis::HiddenByChoice,
            _ => Vis::Shown,
        };
        let spot = if self.is_open() {
            Spot::Open
        } else if self.on_screen()
            && !picked.slim
            && self.s.show_verity
            && self.s.verity_in_closed_notch
            && (picked.state == State::Idle
                || (picked.state == State::Media && self.src.timer.is_none()))
        {
            Spot::ClosedRoom
        } else {
            Spot::Elsewhere
        };
        let closable = self.is_open()
            || self.pop != Pop::Empty
            || self.volume_live()
            || self
                .card
                .as_ref()
                .is_some_and(|c| self.drawable(c) && matches!(c.hide, Hide::Running(_)))
            || (self.notch == Notch::Hidden && self.needs_screen());
        let facts = [
            (
                self.sent.can_show,
                !self.src.fullscreen_here && !self.hide_in_force() && self.card.is_none(),
            ),
            (self.sent.busy, self.card.is_some()),
            (self.sent.closable, closable),
            (self.sent.share, self.share_shows()),
            (
                self.sent.media,
                picked.state == State::Media && !picked.slim && self.on_screen(),
            ),
            (
                self.sent.ai_page,
                self.is_open() && self.page == Page::Tool(ToolId::Ai),
            ),
        ];
        let makers: [fn(bool) -> Out; 6] = [
            Out::NotchCanShow,
            Out::TaskCardBusy,
            Out::ClosableOpen,
            Out::ShareView,
            Out::ClosedMediaShown,
            Out::AiPageShown,
        ];
        let mut now = [None; 6];
        for (i, ((old, new), make)) in facts.into_iter().zip(makers).enumerate() {
            if old != Some(new) {
                self.o(make(new));
            }
            now[i] = Some(new);
        }
        [
            self.sent.can_show,
            self.sent.busy,
            self.sent.closable,
            self.sent.share,
            self.sent.media,
            self.sent.ai_page,
        ] = now;
        if self.sent.vis != Some(vis) {
            self.sent.vis = Some(vis);
            self.o(Out::Visibility(vis));
        }
        if self.sent.spot != Some(spot) {
            self.sent.spot = Some(spot);
            self.o(Out::Spot(spot));
        }
        let view = self.view(&picked);
        if self.sent.view.as_ref() != Some(&view) {
            self.sent.view = Some(view.clone());
            self.o(Out::View(Box::new(view)));
        }
    }

    fn view(&self, p: &Picked) -> NotchView {
        let s = &self.s;
        let tool_open = matches!(self.page, Page::Tool(_));
        let main_clock = !self.src.choosing_place && !self.src.player_shown;
        let sections = s
            .home_sections
            .iter()
            .copied()
            .filter(|id| match id {
                SectionId::Tools | SectionId::Status => tool_open || !s.home_hidden.contains(id),
                SectionId::Today => main_clock && !s.home_hidden.contains(id),
                _ => true,
            })
            .map(|id| (id, s.home_swapped.contains(&id)))
            .collect();
        let tools = s
            .home_tools
            .iter()
            .copied()
            .filter(|&t| self.tool_shown(t))
            .map(|t| (t, self.page == Page::Tool(t)))
            .collect();
        let status_hidden = matches!(self.page, Page::BigClock { .. })
            || (s.home_hidden.contains(&SectionId::Status) && !tool_open);
        let volume_inline = self
            .volume
            .filter(|_| self.is_open() && status_hidden && self.volume_live())
            .map(|(l, m, _)| (l, m));
        let quiet_note = if s.mute_pop_outs {
            Some(QuietNote::Muted)
        } else if silence::quiet_now(&s.quiet, self.minute) {
            Some(QuietNote::Until {
                time: s.quiet.until.trim().to_string(),
                vips: !s.quiet.vips.is_empty(),
            })
        } else {
            None
        };
        NotchView {
            state: p.state,
            notch: match self.notch {
                Notch::Closed => NotchState::Closed,
                Notch::Open { .. } => NotchState::Open,
                Notch::Fullscreen => NotchState::HiddenFullscreen,
                Notch::Hidden => NotchState::HiddenByChoice,
            },
            size: p.size,
            slot: match &self.pop {
                Pop::Empty => None,
                Pop::Peek { look, .. } => Some(SlotView::Peek(look.clone())),
                Pop::Message { look, kind, .. } => Some(SlotView::Message {
                    look: look.clone(),
                    kind: *kind,
                }),
            },
            number: self.number,
            call: self.src.call.as_ref().map(|c| CallView {
                logo: c.logo.clone(),
                title: c.title.clone(),
                seconds: self.now.saturating_sub(c.started) / 1_000,
                muted: c.muted,
            }),
            card: self.card.as_ref().map(|c| CardView {
                kind: c.req.kind,
                id: c.req.id,
                look: c.req.look.clone(),
                buttons: c.req.buttons.clone(),
            }),
            page: self.page,
            quiet_note,
            sections,
            tools,
            dots: (
                s.privacy && self.src.mic_in_use,
                s.privacy && self.src.camera_in_use,
            ),
            rings: if s.ai_usage && s.ai_rings {
                self.src.rings
            } else {
                0
            },
            volume_inline,
            menu: MenuView {
                timer: self.src.timer,
                beam: s.air_drop,
                beam_text: s.beam_text,
                mute_pop_outs: s.mute_pop_outs,
                quiet: QuietMenu {
                    on: s.quiet.on,
                    from: s.quiet.from.clone(),
                    until: s.quiet.until.clone(),
                    vips: s.quiet.vips.clone(),
                    recent: silence::recent(&self.src.senders, &s.quiet.vips),
                },
                collapsed_scale: s.collapsed_scale,
                expanded_scale: s.expanded_scale,
                expanded_width: s.expanded_width,
                bounce: s.bounce,
                bounce_level: s.bounce_level,
                screens: Vec::new(),
            },
        }
    }

    /// Test and wiring access: the page the open notch shows.
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn is_open_now(&self) -> bool {
        self.is_open()
    }
}

//! Area `overlay`: part 2 `Shell` of `overlay-window.md` (window life, frame box, drag, keyboard, click watch, shortcut,
//! capture). `notch-cards.md` and `motion.md`, which share this area, are not built yet (package 3.5): their facts come
//! in here as events of this area and the facts for them go out as `Fact::Overlay` (findings-pkg-3-1.md).

use crate::common::{Answer, Ctx, Input, Log, Mono, OpId, SystemEffect, SystemEvent, WorkerId};
use crate::facts::Fact;
pub use crate::facts::{OverlayFact, ShortcutPeek as Peek};
use crate::scheduler::Due;
use holm_base::screen::{HotKeyCombo, Rect, Screen, ScreenId};
use holm_platform::{Button, Cap, Capability, WindowId, WindowKind};
use holm_view::hotkey::{self, Recorded};
use holm_view::motion::Shape;
use holm_view::placement::{self, PlaceSettings, Placement};

mod cards;
mod silence;

pub use cards::{
    Answer as CardAnswer, Call, CardReq, In as CardsIn, Out as CardsOut, PopLook, PopoutReq,
    Settings as CardSettings, ShareDrag, Source, Spot, Timer as CardsTimer, Way, is_browser,
};

#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod tests;

/// The settings of the *State* table this document reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub monitor: Option<String>,
    pub position: Option<f64>,
    pub draggable: bool,
    pub hot_key: bool,
    pub combo: String,
    pub hide_notch: bool,
    pub jelly: bool,
    pub collapsed_scale: f64,
    pub expanded_scale: f64,
    pub expanded_width: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            monitor: None,
            position: None,
            draggable: true,
            hot_key: true,
            combo: "Ctrl+H".into(),
            hide_notch: false,
            jelly: true,
            collapsed_scale: 1.0,
            expanded_scale: 1.0,
            expanded_width: 0.0,
        }
    }
}

impl Settings {
    fn place(&self) -> PlaceSettings {
        PlaceSettings {
            monitor: self.monitor.clone(),
            collapsed_scale: self.collapsed_scale,
            expanded_scale: self.expanded_scale,
            expanded_width: self.expanded_width,
        }
    }
    fn wanted(&self) -> bool {
        self.hot_key || self.hide_notch
    }
}

/// `NotchVisibility` of `notch-cards.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vis {
    Shown,
    HiddenFullscreen,
    HiddenByChoice,
}

/// The user intents of *Inputs and outputs*.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Pressed {
        x: f64,
        y: f64,
        desktop_x: f64,
    },
    Escape,
    DragMoved {
        desktop_x: f64,
    },
    Released,
    PointerLost,
    FieldFocused {
        by_user: bool,
    },
    Typed,
    FieldLeft,
    ChooseScreen(ScreenId),
    MenuOpened,
    MenuClosed,
    ResetPosition,
    StartRecording,
    KeyRecorded {
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        key: Option<String>,
    },
    CancelRecording,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The program gives the development offset `HOLM_DEV_TOP` (0 in a release build) before `Started`.
    TopOffset(i32),
    /// The settings of the *State* table, at start and after every `SettingsChanged` (here or by sync).
    Settings(Settings),
    WindowCreated(OpId, WindowId, Result<(), &'static str>),
    WindowLost(WindowId),
    WindowBounds(WindowId, Option<Rect>),
    WindowShowing(WindowId, Rect),
    ScreensChanged(Vec<Screen>),
    FrontWindow {
        fullscreen: bool,
        covers_notch: bool,
        program: Option<String>,
        maximized: bool,
        on_notch_display: bool,
    },
    HitAreaSet(OpId, bool),
    PresentFailed(WindowId),
    PointerPressed {
        button: Button,
        x: i32,
        y: i32,
        in_holm: bool,
    },
    KeyboardGranted(OpId, bool),
    KeyboardGone,
    EscapePressed,
    Capability(Cap, Capability),
    HotKeyPressed,
    HotKeyResult(OpId, bool),
    HotKeyLost,
    CaptureResult(OpId, WindowId, bool),
    Intent(Intent),
    /// `notch-cards.md` inputs.
    Cards(Box<CardsIn>),
    // Facts of `notch-cards.md`, `motion.md`, `hub.md` and `streams-and-calls.md` (see the module note).
    Visibility(Vis),
    ClosableOpen(bool),
    NotchClosed,
    HubClosedOrLocked,
    AnimationsInForce(bool),
    ShapeMoving {
        from: Shape,
        to: Shape,
    },
    ShapeAtRest(Shape),
    /// The shape `Motion` drew in this `Overlay(Frame)` call (step 3).
    Drawn(Shape),
    ShareStarted,
    ShareEnded,
}
impl Eq for Event {}

/// `NotchView.frame` (step 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotchFrame {
    pub box_w: i32,
    pub box_h: i32,
    pub notch_x: f64,
    pub buffer: Rect,
    pub scaling: f64,
    pub fit_scale: f64,
    pub window: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DialogView {
    pub open: bool,
    pub now_text: String,
    pub pressed_text: String,
    pub hint_shown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Position(Option<f64>),
    Monitor(String),
    HotKeyCombo(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    WantFront,
    Create(OpId, WindowId, WindowKind),
    Activate(WindowId),
    Destroy(WindowId),
    Show(WindowId),
    Hide(WindowId),
    ReassertKinds(WindowId),
    Place(WindowId, Rect),
    SetHitRect(OpId, WindowId, Rect),
    TakeKeyboard(OpId, WindowId),
    GiveKeyboard(WindowId),
    Raise(WindowId),
    CheckFront,
    WatchClicks(bool),
    GrabEscape(bool),
    RegisterHotKey(OpId, HotKeyCombo),
    UnregisterHotKey,
    ExcludeFromCapture(OpId, WindowId, bool),
    /// Target `Program`.
    CloseMenu,
    /// Target `Program`.
    NotchStartFailed {
        reason: &'static str,
    },
    /// Target `Disk`; followed by the fact `SettingsChanged`.
    Set(SettingValue),
    // View updates.
    Frame(NotchFrame),
    Fade {
        to: u8,
        ms: u32,
    },
    Dialog(DialogView),
    /// `notch-cards.md` view update and facts for other areas.
    Cards(CardsOut),
}
impl Eq for Effect {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Frame,
    FrontWindow,
    CreateRetry,
    FadeOut,
    Cards(CardsTimer),
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {
            Event::WindowCreated(op, ..)
            | Event::HitAreaSet(op, _)
            | Event::KeyboardGranted(op, _)
            | Event::HotKeyResult(op, _)
            | Event::CaptureResult(op, ..) => Some(Answer { op, last: true }),
            _ => None,
        }
    }
    /// A window made for an answer nobody waits for any more is destroyed (rule 4).
    pub fn discard(&self) -> Option<Effect> {
        match self {
            Event::WindowCreated(_, w, Ok(())) => Some(Effect::Destroy(*w)),
            _ => None,
        }
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {
            Effect::Create(op, ..)
            | Effect::SetHitRect(op, ..)
            | Effect::TakeKeyboard(op, _)
            | Effect::RegisterHotKey(op, _)
            | Effect::ExcludeFromCapture(op, ..) => Some(op),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Life {
    #[default]
    Absent,
    Creating,
    Shown,
    HiddenFullscreen,
    HiddenByChoice,
    Recreating,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Drag {
    #[default]
    Idle,
    Pressed {
        start_x: f64,
        start_cx: f64,
        stored: Option<f64>,
    },
    Dragging {
        start_x: f64,
        start_cx: f64,
        stored: Option<f64>,
        last_x: f64,
        fraction: f64,
        last_cx: f64,
        lean_sent: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kb {
    #[default]
    Free,
    Offered {
        op: OpId,
        granted: bool,
    },
    Asked(OpId),
    Held,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Shortcut {
    #[default]
    Off,
    Asking {
        op: OpId,
        combo: HotKeyCombo,
        previous: Option<HotKeyCombo>,
    },
    Registered(HotKeyCombo),
    Taken(HotKeyCombo),
    Recording {
        previous: HotKeyCombo,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapSt {
    Open,
    Asked(OpId),
    Excluded,
    Refused,
}

const FRONT_MS: u64 = 1500;
const RETRY_MS: u64 = 1000;
const FADE_OUT_MS: u32 = 220;
const FADE_IN_MS: u32 = 160;
const RECREATE_WINDOW_MS: u64 = 60_000;

fn closed_shape() -> Shape {
    // shortcut: a closed notch until `motion.md` sends its first `ShapeAtRest`; package 3.5 wires `Motion` in.
    Shape {
        w: 185.0,
        h: 32.0,
        radius: 10.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    if a.is_empty() {
        b
    } else if b.is_empty() {
        a
    } else {
        a.union(b)
    }
}

fn shift(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect {
        x: r.x + dx,
        y: r.y + dy,
        ..r
    }
}

fn own(bx: Rect) -> Rect {
    Rect { x: 0, y: 0, ..bx }
}

fn scaling(s: &Screen) -> f64 {
    if s.scaling.is_finite() && s.scaling > 0.0 {
        s.scaling
    } else {
        1.0
    }
}

fn screen_rect(s: &Screen) -> Rect {
    Rect {
        x: s.x,
        y: s.y,
        width: s.width,
        height: s.height,
    }
}

#[derive(Debug)]
pub struct State {
    pub cards: cards::Cards,
    pub st: Settings,
    top_offset: i32,
    pub life: Life,
    pub vis: Vis,
    create_op: Option<OpId>,
    created_ok: bool,
    retry_used: bool,
    ever_created: bool,
    recreated_at: Option<Mono>,
    pub window_no: u32,
    faded: bool,
    win_hidden: bool,
    screens: Vec<Screen>,
    /// The last placement of the shape at rest (or of `from` in a move), with its screen (step 4).
    last: Option<(Screen, Placement)>,
    pub frame_box: Option<Rect>,
    pub moving: bool,
    pub cx: f64,
    pub hit: Option<Rect>,
    hit_sent: Option<Rect>,
    rest: Shape,
    move_shapes: Option<(Shape, Shape)>,
    pub buffer: Rect,
    frame_sent: Option<NotchFrame>,
    menu_open: bool,
    menu_pending: bool,
    share: bool,
    refused_this_share: bool,
    raise_cap: bool,
    capture_missing: bool,
    covers: bool,
    front: Option<(bool, Option<String>, bool)>,
    pub swallow: bool,
    pub drag: Drag,
    pub kb: Kb,
    pub watch: bool,
    closable: bool,
    pub shortcut: Shortcut,
    told_taken: bool,
    told_hidden: bool,
    dialog: Option<OpId>,
    dialog_view: DialogView,
    pub capture: Vec<(WindowId, CapSt)>,
    bounds: Vec<(WindowId, Rect)>,
    hub_screen: Option<ScreenId>,
    black: Option<Vec<Rect>>,
    animations: bool,
    logged: Vec<&'static str>,
    started: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cards: cards::Cards::default(),
            st: Settings::default(),
            top_offset: 0,
            life: Life::Absent,
            vis: Vis::Shown,
            create_op: None,
            created_ok: false,
            retry_used: false,
            ever_created: false,
            recreated_at: None,
            window_no: 0,
            faded: false,
            win_hidden: true,
            screens: Vec::new(),
            last: None,
            frame_box: None,
            moving: false,
            cx: 0.0,
            hit: None,
            hit_sent: None,
            rest: closed_shape(),
            move_shapes: None,
            buffer: Rect::default(),
            frame_sent: None,
            menu_open: false,
            menu_pending: false,
            share: false,
            refused_this_share: false,
            raise_cap: false,
            capture_missing: false,
            covers: false,
            front: None,
            swallow: false,
            drag: Drag::Idle,
            kb: Kb::Free,
            watch: false,
            closable: false,
            shortcut: Shortcut::Off,
            told_taken: false,
            told_hidden: false,
            dialog: None,
            dialog_view: DialogView::default(),
            capture: Vec::new(),
            bounds: Vec::new(),
            hub_screen: None,
            black: None,
            animations: true,
            logged: Vec::new(),
            started: false,
        }
    }
}

type C<'a, 'b> = &'a mut Ctx<'b, Effect, TimerKey>;

impl State {
    pub fn handle(&mut self, ctx: C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(ctx, e),
            Input::System(s) => self.system(ctx, s),
            Input::Timer(k) => self.timer(ctx, k),
            Input::Fact(f) => {
                if let Some(i) = Self::cards_fact(f) {
                    self.cards_in(ctx, i);
                }
            }
        }
    }

    /// The facts of other areas and of the shell that `notch-cards.md` hears.
    fn cards_fact(f: &Fact) -> Option<CardsIn> {
        use crate::facts::MediaFact as M;
        Some(match f {
            Fact::Overlay(o) => match o {
                OverlayFact::ClickOutside => CardsIn::ClickOutside,
                OverlayFact::HotKey => CardsIn::HotKey,
                OverlayFact::Escape => CardsIn::Escape,
                OverlayFact::ShortcutTaken(b) => CardsIn::ShortcutTaken(*b),
                OverlayFact::DragStarted => CardsIn::DragStarted,
                OverlayFact::DraggingPosition(b) => CardsIn::DraggingPosition(*b),
                OverlayFact::SwallowClick(b) => CardsIn::SwallowClick(*b),
                OverlayFact::Typing(b) => CardsIn::Typing(*b),
                // shortcut: the fact carries no `maximized` yet (findings-pkg-3-5.md), so OVL-010 never turns on here.
                OverlayFact::FrontWindow {
                    fullscreen,
                    program,
                    on_notch_display,
                } => CardsIn::FrontWindow {
                    fullscreen: *fullscreen,
                    program: program.clone(),
                    maximized: false,
                    on_notch_display: *on_notch_display,
                },
                OverlayFact::Peek(p) => CardsIn::Popout(PopoutReq {
                    kind: holm_view::cards::PopoutKind::Shortcut,
                    look: PopLook::Peek(holm_view::cards::PeekLook {
                        value: Some(p.value.clone()),
                        ..holm_view::cards::PeekLook::text(&p.text)
                    }),
                    length: Some(p.secs as u64 * 1_000),
                    sender: None,
                }),
                _ => return None,
            },
            Fact::Media(m) => match m {
                M::MediaPlaying(b) => CardsIn::Source(Source::MediaPlaying(*b)),
                M::PlayerShown(b) => CardsIn::Source(Source::PlayerShown(*b)),
                M::SliderDragged(b) => CardsIn::Source(Source::SliderDragged(*b)),
                M::VolumeChanged { level, muted } => CardsIn::VolumeChanged {
                    level: *level,
                    muted: *muted,
                },
                M::CloseNotch => CardsIn::CloseNotch { stay_closed: false },
                _ => return None,
            },
            _ => return None,
        })
    }

    /// The local minute of the day for quiet hours. shortcut: UTC until the core gets the local offset (findings-pkg-3-5.md).
    fn minute(ctx: &C) -> u32 {
        (ctx.now.wall.0.div_euclid(60_000).rem_euclid(1_440)) as u32
    }

    fn cards_in(&mut self, ctx: C, i: CardsIn) {
        let m = Self::minute(&ctx);
        self.cards.handle(ctx.now.mono.0, m, i);
    }

    /// Called once after the event and its facts (A.5): `notch-cards.md` runs `Pick` and drains its queue here.
    pub fn settle(&mut self, ctx: C) {
        self.cards.settle();
        for o in std::mem::take(&mut self.cards.out) {
            match o {
                CardsOut::Arm(t, at) => ctx.arm(TimerKey::Cards(t), Due::mono(Mono(at), 0)),
                CardsOut::Every(t, p) => {
                    let now = ctx.now.mono.0;
                    ctx.arm(TimerKey::Cards(t), Due::every(Mono(now + p), p, 0))
                }
                CardsOut::Disarm(t) => ctx.disarm(TimerKey::Cards(t)),
                CardsOut::Visibility(v) => {
                    let v = match v {
                        cards::Vis::Shown => Vis::Shown,
                        cards::Vis::HiddenFullscreen => Vis::HiddenFullscreen,
                        cards::Vis::HiddenByChoice => Vis::HiddenByChoice,
                    };
                    self.event(ctx, Event::Visibility(v));
                    ctx.emit(Effect::Cards(o));
                }
                CardsOut::ClosableOpen(b) => {
                    self.event(ctx, Event::ClosableOpen(b));
                    ctx.emit(Effect::Cards(o));
                }
                CardsOut::Closed(_) => {
                    self.event(ctx, Event::NotchClosed);
                    ctx.emit(Effect::Cards(o));
                }
                CardsOut::ShareView(b) => {
                    self.event(
                        ctx,
                        if b {
                            Event::ShareStarted
                        } else {
                            Event::ShareEnded
                        },
                    );
                    ctx.emit(Effect::Cards(o));
                }
                o => ctx.emit(Effect::Cards(o)),
            }
        }
    }

    fn log(&mut self, ctx: C, cause: &'static str) {
        if !self.logged.contains(&cause) {
            self.logged.push(cause);
            ctx.system(SystemEffect::Log(Log::Error {
                area: "overlay",
                cause,
            }));
        }
    }

    fn fact(ctx: C, f: OverlayFact) {
        ctx.raise(Fact::Overlay(f));
    }

    fn ready(&self) -> bool {
        matches!(
            self.life,
            Life::Shown | Life::HiddenFullscreen | Life::HiddenByChoice
        )
    }

    fn fade_ms(&self, ms: u32) -> u32 {
        if self.animations { ms } else { 0 }
    }

    // --- System ---

    fn system(&mut self, ctx: C, s: &SystemEvent) {
        match s {
            SystemEvent::Started if !self.started => self.cards_in(ctx, CardsIn::Started),
            SystemEvent::Resumed { .. } => self.cards_in(ctx, CardsIn::Resumed),
            SystemEvent::Ending { .. } => self.cards_in(ctx, CardsIn::Ending),
            _ => {}
        }
        match s {
            SystemEvent::Started if !self.started => {
                self.started = true;
                ctx.emit(Effect::WantFront);
                self.create(ctx, Life::Creating);
                self.shortcut_start(ctx);
            }
            SystemEvent::Resumed { .. } => match self.life {
                Life::Shown => ctx.emit(Effect::ReassertKinds(WindowId::Notch)),
                Life::Failed => self.create(ctx, Life::Recreating),
                _ => {}
            },
            SystemEvent::WorkerBack(WorkerId::Keyboard | WorkerId::SystemEvents) => {
                self.worker_back(ctx)
            }
            SystemEvent::Ending { .. } => self.end(ctx),
            _ => {}
        }
    }

    fn timer(&mut self, ctx: C, k: TimerKey) {
        match k {
            TimerKey::Frame => {}
            TimerKey::FrontWindow => {
                if self.covers {
                    self.maybe_raise(ctx);
                }
                ctx.emit(Effect::CheckFront);
                if let Some((fullscreen, program, on_notch_display)) = self.front.clone() {
                    Self::fact(
                        ctx,
                        OverlayFact::FrontWindow {
                            fullscreen,
                            program,
                            on_notch_display,
                        },
                    );
                }
            }
            TimerKey::CreateRetry => {
                if matches!(self.life, Life::Creating | Life::Recreating) && !self.created_ok {
                    self.send_create(ctx);
                }
            }
            TimerKey::Cards(t) => self.cards_in(ctx, CardsIn::Timer(t)),
            TimerKey::FadeOut => {
                ctx.emit(Effect::Hide(WindowId::Notch));
                self.win_hidden = true;
                self.black_rects(ctx, false);
            }
        }
    }

    fn event(&mut self, ctx: C, e: Event) {
        match e {
            Event::TopOffset(t) => self.top_offset = t,
            Event::Settings(s) => self.settings(ctx, s),
            Event::WindowCreated(op, w, r) => self.created(ctx, op, w, r),
            Event::WindowLost(WindowId::Notch) => self.lost(ctx),
            Event::WindowLost(WindowId::ShortcutDialog)
            | Event::PresentFailed(WindowId::ShortcutDialog) => {
                if self.dialog.is_some() {
                    self.log(ctx, "overlay.dialog");
                    self.cancel_recording(ctx);
                }
            }
            Event::WindowLost(w) => self.forget_window(ctx, w),
            Event::PresentFailed(WindowId::Notch) => self.present_failed(ctx),
            Event::PresentFailed(_) => self.log(ctx, "overlay.present"),
            Event::WindowBounds(w, r) => self.bounds_of(ctx, w, r, false),
            Event::WindowShowing(w, r) => self.bounds_of(ctx, w, Some(r), true),
            Event::ScreensChanged(s) => self.screens_changed(ctx, s),
            Event::FrontWindow {
                fullscreen,
                covers_notch,
                program,
                on_notch_display,
                ..
            } => {
                let f = (fullscreen, program, on_notch_display);
                if self.front.as_ref() != Some(&f) {
                    Self::fact(
                        ctx,
                        OverlayFact::FrontWindow {
                            fullscreen: f.0,
                            program: f.1.clone(),
                            on_notch_display: f.2,
                        },
                    );
                    self.front = Some(f);
                }
                let was = self.covers;
                self.covers = covers_notch;
                if covers_notch && !was {
                    self.maybe_raise(ctx);
                }
            }
            Event::HitAreaSet(_, ok) => {
                if !ok {
                    self.hit_sent = None;
                    self.log(ctx, "overlay.hit-area");
                }
            }
            Event::PointerPressed { in_holm, .. } => {
                if self.watch && !in_holm {
                    if self.menu_open {
                        ctx.emit(Effect::CloseMenu);
                    } else {
                        Self::fact(ctx, OverlayFact::ClickOutside);
                    }
                }
            }
            Event::KeyboardGranted(op, ok) => self.granted(ctx, op, ok),
            Event::KeyboardGone => {
                self.kb_gone(ctx);
                self.cards_in(ctx, CardsIn::KeyboardGone);
            }
            Event::EscapePressed => self.escape(ctx),
            Event::Capability(Cap::Raise, Capability::Available) => {
                if !self.raise_cap {
                    self.raise_cap = true;
                    let now = ctx.now.mono;
                    ctx.arm(
                        TimerKey::FrontWindow,
                        Due::every(Mono(now.0 + FRONT_MS), FRONT_MS, 0),
                    );
                }
            }
            Event::Capability(Cap::CaptureExclusion, c) => {
                self.capture_missing = matches!(c, Capability::Missing(_))
            }
            Event::Capability(..) => {}
            Event::HotKeyPressed => {
                if matches!(self.shortcut, Shortcut::Registered(_)) {
                    Self::fact(ctx, OverlayFact::HotKey);
                }
            }
            Event::HotKeyResult(op, registered) => self.hot_key_result(ctx, Some(op), registered),
            Event::HotKeyLost => self.hot_key_result(ctx, None, false),
            Event::CaptureResult(op, w, excluded) => self.capture_result(ctx, op, w, excluded),
            Event::Intent(i) => self.intent(ctx, i),
            Event::Cards(i) => {
                if let CardsIn::AnimationsInForce(b) = *i {
                    self.animations = b;
                }
                self.cards_in(ctx, *i)
            }
            Event::Visibility(v) => self.visibility(ctx, v),
            Event::ClosableOpen(b) => {
                self.closable = b;
                self.update_watch(ctx);
            }
            Event::NotchClosed => self.kb_end(ctx, true),
            Event::HubClosedOrLocked => self.cancel_recording(ctx),
            Event::AnimationsInForce(b) => self.animations = b,
            Event::ShapeMoving { from, to } => self.shape_moving(ctx, from, to),
            Event::ShapeAtRest(s) => self.shape_at_rest(ctx, s),
            Event::Drawn(s) => self.drawn(ctx, s),
            Event::ShareStarted => self.share_started(ctx),
            Event::ShareEnded => self.share_ended(ctx),
        }
    }

    // --- Window life (steps 1, 2, 3, 6) ---

    fn create(&mut self, ctx: C, life: Life) {
        self.life = life;
        self.created_ok = false;
        self.retry_used = false;
        self.hit_sent = None;
        self.frame_box = None;
        self.win_hidden = true;
        self.set_cap(WindowId::Notch, CapSt::Open);
        ctx.disarm(TimerKey::CreateRetry);
        self.send_create(ctx);
    }

    fn send_create(&mut self, ctx: C) {
        let op = ctx.next_op();
        self.create_op = Some(op);
        ctx.emit(Effect::Create(op, WindowId::Notch, WindowKind::Overlay));
    }

    fn recreate(&mut self, ctx: C) {
        ctx.emit(Effect::Destroy(WindowId::Notch));
        let life = if self.life == Life::Creating {
            Life::Creating
        } else {
            Life::Recreating
        };
        self.create(ctx, life);
    }

    fn created(&mut self, ctx: C, op: OpId, w: WindowId, r: Result<(), &'static str>) {
        if w == WindowId::ShortcutDialog {
            return self.dialog_created(ctx, op, r);
        }
        if w != WindowId::Notch
            || self.create_op != Some(op)
            || !matches!(self.life, Life::Creating | Life::Recreating)
        {
            return;
        }
        self.create_op = None;
        match r {
            Ok(()) => {
                self.created_ok = true;
                self.ever_created = true;
                self.bring_up(ctx);
            }
            Err(reason) => {
                if !self.retry_used {
                    self.retry_used = true;
                    let now = ctx.now.mono;
                    ctx.arm(TimerKey::CreateRetry, Due::mono(Mono(now.0 + RETRY_MS), 0));
                } else {
                    self.life = Life::Failed;
                    self.log(ctx, "overlay.window");
                    if !self.ever_created {
                        ctx.emit(Effect::NotchStartFailed { reason });
                    }
                }
            }
        }
    }

    /// Step 1 (and step 6 after a recreation): once the window is there and a screen list is known.
    fn bring_up(&mut self, ctx: C) {
        if !self.created_ok
            || self.screens.is_empty()
            || !matches!(self.life, Life::Creating | Life::Recreating)
        {
            return;
        }
        self.window_no += 1;
        self.life = match self.vis {
            Vis::Shown => Life::Shown,
            Vis::HiddenFullscreen => Life::HiddenFullscreen,
            Vis::HiddenByChoice => Life::HiddenByChoice,
        };
        self.frame_sent = None;
        self.place_all(ctx, true);
        if self.share {
            self.ask(ctx, WindowId::Notch);
        }
        match self.vis {
            Vis::Shown => {
                ctx.emit(Effect::Show(WindowId::Notch));
                self.win_hidden = false;
                if self.faded {
                    ctx.emit(Effect::Fade {
                        to: 1,
                        ms: self.fade_ms(FADE_IN_MS),
                    });
                    self.faded = false;
                }
            }
            Vis::HiddenByChoice => {
                ctx.emit(Effect::Fade { to: 0, ms: 0 });
                self.faded = true;
            }
            Vis::HiddenFullscreen => {}
        }
        self.black_rects(ctx, false);
    }

    fn lost(&mut self, ctx: C) {
        if !matches!(self.life, Life::Absent | Life::Failed) {
            self.end_drag(ctx, false);
            self.recreate(ctx);
        }
    }

    fn present_failed(&mut self, ctx: C) {
        if matches!(self.life, Life::Absent | Life::Failed) {
            return;
        }
        self.log(ctx, "overlay.present");
        let now = ctx.now.mono;
        if self
            .recreated_at
            .is_some_and(|t| now.0.saturating_sub(t.0) < RECREATE_WINDOW_MS)
        {
            ctx.emit(Effect::Destroy(WindowId::Notch));
            self.life = Life::Failed;
            self.win_hidden = true;
            return;
        }
        self.recreated_at = Some(now);
        self.end_drag(ctx, false);
        self.recreate(ctx);
    }

    fn visibility(&mut self, ctx: C, v: Vis) {
        let old = self.vis;
        self.vis = v;
        if !self.ready() || old == v {
            return;
        }
        match v {
            Vis::HiddenFullscreen => {
                ctx.disarm(TimerKey::FadeOut);
                self.end_drag(ctx, true);
                ctx.emit(Effect::Hide(WindowId::Notch));
                self.win_hidden = true;
                self.life = Life::HiddenFullscreen;
            }
            Vis::HiddenByChoice => {
                self.end_drag(ctx, true);
                if self.life == Life::Shown {
                    let ms = self.fade_ms(FADE_OUT_MS);
                    ctx.emit(Effect::Fade { to: 0, ms });
                    let now = ctx.now.mono;
                    ctx.arm(TimerKey::FadeOut, Due::mono(Mono(now.0 + ms as u64), 0));
                } else {
                    ctx.emit(Effect::Fade { to: 0, ms: 0 });
                }
                self.faded = true;
                self.life = Life::HiddenByChoice;
            }
            Vis::Shown => {
                ctx.disarm(TimerKey::FadeOut);
                if self.win_hidden {
                    if self.share {
                        self.ask(ctx, WindowId::Notch);
                    }
                    ctx.emit(Effect::Show(WindowId::Notch));
                    self.win_hidden = false;
                }
                if self.faded {
                    ctx.emit(Effect::Fade {
                        to: 1,
                        ms: self.fade_ms(FADE_IN_MS),
                    });
                    self.faded = false;
                }
                self.life = Life::Shown;
            }
        }
        self.black_rects(ctx, false);
    }

    fn maybe_raise(&mut self, ctx: C) {
        if self.raise_cap && !self.menu_open && self.life == Life::Shown {
            ctx.emit(Effect::Raise(WindowId::Notch));
        }
    }

    // --- Placement, frame box and hit area (steps 3, 4, 5) ---

    fn chosen(&self) -> Option<&Screen> {
        self.last.as_ref().map(|(s, _)| s)
    }

    fn fraction(&self) -> Option<f64> {
        match self.drag {
            Drag::Dragging { fraction, .. } => Some(fraction),
            _ => self.st.position,
        }
    }

    fn run(&self, shape: &Shape) -> Option<(Screen, Placement)> {
        let p = placement::place(
            &self.screens,
            &self.st.place(),
            self.fraction(),
            self.top_offset,
            shape,
        )?;
        Some((self.screens[p.screen].clone(), p))
    }

    /// The hit rectangle of `p`, relative to the box `bx` (both on the desktop).
    fn hit_in(p: &Placement, bx: Rect) -> Rect {
        shift(p.hit, p.window.x - bx.x, p.window.y - bx.y).intersect(own(bx))
    }

    /// Step 4 (and the start of step 1): part 1 for the shape at rest, or `from` and `to` during a move.
    fn place_all(&mut self, ctx: C, force: bool) {
        let shapes: Vec<Shape> = match self.move_shapes {
            Some((f, t)) => vec![f, t],
            None => vec![self.rest],
        };
        let runs: Vec<(Screen, Placement)> = shapes.iter().filter_map(|s| self.run(s)).collect();
        let Some((scr, first)) = runs.first().cloned() else {
            return;
        };
        let old = self.last.clone();
        let same = old.as_ref().is_some_and(|(os, op)| {
            screen_rect(os) == screen_rect(&scr)
                && os.id == scr.id
                && os.scaling == scr.scaling
                && *op == first
        });
        let jump = old.as_ref().is_none_or(|(os, _)| {
            os.id != scr.id
                || os.scaling != scr.scaling
                || placement::usable_width(os) != placement::usable_width(&scr)
        });
        self.last = Some((scr.clone(), first));
        if same && !force {
            if old.as_ref().is_some_and(|(os, _)| os.work != scr.work) {
                self.notch_screen(ctx, false);
            }
            return;
        }
        let bx = runs
            .iter()
            .skip(1)
            .fold(first.window, |b, (_, p)| union(b, p.window));
        let hit = runs
            .iter()
            .fold(Rect::default(), |h, (_, p)| union(h, Self::hit_in(p, bx)));
        self.cx = first.cx;
        self.frame_box = Some(bx);
        self.hit = Some(hit);
        self.buffer = shapes
            .iter()
            .zip(&runs)
            .fold(Rect::default(), |b, (s, (_, p))| {
                union(b, self.buffer_of(s, &scr, p.scale, bx))
            });
        if self.ready() {
            ctx.emit(Effect::Place(WindowId::Notch, bx));
            self.send_hit(ctx);
            self.send_frame(ctx);
        }
        self.notch_screen(ctx, jump);
        Self::fact(
            ctx,
            OverlayFact::NotchAnchor {
                cx: self.cx,
                top: bx.y,
                scaling: scaling(&scr),
            },
        );
        self.black_rects(ctx, false);
    }

    fn notch_screen(&mut self, ctx: C, jump: bool) {
        if let Some(s) = self.chosen().cloned() {
            Self::fact(
                ctx,
                OverlayFact::NotchScreen {
                    id: s.id.clone(),
                    rect: screen_rect(&s),
                    work: s.work,
                    scaling: scaling(&s),
                    period_us: s
                        .refresh_mhz
                        .filter(|m| *m > 0)
                        .map(|m| 1_000_000_000 / m as u64),
                    jump,
                },
            );
        }
    }

    fn send_hit(&mut self, ctx: C) {
        let Some(h) = self.hit else { return };
        if h.is_empty() || self.hit_sent == Some(h) || !self.ready() {
            return;
        }
        let op = ctx.next_op();
        ctx.emit(Effect::SetHitRect(op, WindowId::Notch, h));
        self.hit_sent = Some(h);
    }

    /// The buffer rectangle of a shape (step 3, *Buffer*), relative to the box and cut to it.
    fn buffer_of(&self, shape: &Shape, s: &Screen, scale: f64, bx: Rect) -> Rect {
        let k = scaling(s);
        let (frame, _) = placement::fit(shape, placement::usable_width(s));
        let notch_x = self.cx - bx.x as f64;
        let half = frame * scale * k / 2.0;
        let l = (notch_x - half).floor() as i32 - 1;
        let r = (notch_x + half).ceil() as i32 + 1;
        let b = (shape.h * scale * k).ceil() as i32 + 1;
        Rect {
            x: l,
            y: 0,
            width: r - l,
            height: b,
        }
        .intersect(own(bx))
    }

    fn send_frame(&mut self, ctx: C) {
        let (Some(bx), Some((s, p))) = (self.frame_box, self.last.clone()) else {
            return;
        };
        if !self.created_ok || !self.ready() {
            return;
        }
        let f = NotchFrame {
            box_w: bx.width,
            box_h: bx.height,
            notch_x: self.cx - bx.x as f64,
            buffer: self.buffer,
            scaling: scaling(&s),
            fit_scale: p.scale,
            window: self.window_no,
        };
        if self.frame_sent != Some(f) {
            ctx.emit(Effect::Frame(f));
            self.frame_sent = Some(f);
        }
    }

    fn screens_changed(&mut self, ctx: C, screens: Vec<Screen>) {
        if screens.is_empty() {
            return;
        }
        let menu_change = self
            .screens
            .iter()
            .map(|s| &s.id)
            .ne(screens.iter().map(|s| &s.id));
        self.screens = screens;
        match self.life {
            Life::Failed => {
                self.create(ctx, Life::Recreating);
                return;
            }
            Life::Creating | Life::Recreating if self.created_ok => self.bring_up(ctx),
            _ => self.place_all(ctx, false),
        }
        self.rebase();
        if menu_change {
            self.screen_menu(ctx);
        }
        self.hub_screen(ctx);
    }

    /// Step 4: a drag is rebased; the fraction is kept, `start_cx` becomes the new `cx`.
    fn rebase(&mut self) {
        let cx = self.cx;
        match &mut self.drag {
            Drag::Pressed { start_cx, .. } => *start_cx = cx,
            Drag::Dragging {
                start_x,
                start_cx,
                last_x,
                last_cx,
                ..
            } => {
                *start_cx = cx;
                *start_x = *last_x;
                *last_cx = cx;
            }
            Drag::Idle => {}
        }
    }

    fn screen_menu(&mut self, ctx: C) {
        if self.menu_open {
            self.menu_pending = true;
            return;
        }
        self.menu_pending = false;
        if let Some((_, p)) = &self.last {
            Self::fact(
                ctx,
                OverlayFact::ScreenMenu(placement::screen_menu(&self.screens, p.screen)),
            );
        }
    }

    fn settings(&mut self, ctx: C, s: Settings) {
        let old = std::mem::replace(&mut self.st, s);
        let place_changed = old.monitor != self.st.monitor
            || old.position != self.st.position
            || old.collapsed_scale != self.st.collapsed_scale
            || old.expanded_scale != self.st.expanded_scale
            || old.expanded_width != self.st.expanded_width;
        if place_changed {
            self.place_all(ctx, false);
            if old.monitor != self.st.monitor {
                self.screen_menu(ctx);
            }
        }
        if self.started {
            self.shortcut_settings(ctx, &old);
        }
    }

    fn shape_moving(&mut self, ctx: C, from: Shape, to: Shape) {
        let (Some(a), Some(b)) = (self.run(&from), self.run(&to)) else {
            return;
        };
        let mut bx = union(a.1.window, b.1.window);
        let old = if self.moving { self.frame_box } else { None };
        if let Some(o) = old {
            bx = union(bx, o);
        }
        let mut hit = union(Self::hit_in(&a.1, bx), Self::hit_in(&b.1, bx));
        if let (Some(h), Some(o)) = (self.hit, old) {
            hit = union(hit, shift(h, o.x - bx.x, o.y - bx.y).intersect(own(bx)));
        }
        let old_buf = self
            .frame_box
            .map(|o| shift(self.buffer, o.x - bx.x, o.y - bx.y).intersect(own(bx)));
        self.move_shapes = Some((from, to));
        self.moving = true;
        let changed = self.frame_box != Some(bx);
        self.frame_box = Some(bx);
        self.hit = Some(hit);
        let s = a.0.clone();
        let mut buf = union(
            self.buffer_of(&from, &s, a.1.scale, bx),
            self.buffer_of(&to, &s, b.1.scale, bx),
        );
        if let Some(o) = old_buf {
            buf = union(buf, o);
        }
        self.buffer = buf;
        if self.ready() {
            if changed {
                ctx.emit(Effect::Place(WindowId::Notch, bx));
            }
            self.send_hit(ctx);
            self.send_frame(ctx);
        }
    }

    fn shape_at_rest(&mut self, ctx: C, shape: Shape) {
        let jump = match self.move_shapes {
            Some((_, to)) => shape != to,
            None => shape != self.rest,
        };
        self.rest = shape;
        self.move_shapes = None;
        self.moving = false;
        if jump {
            self.place_all(ctx, true);
            return;
        }
        let (Some((s, p)), Some(bx)) = (self.run(&shape), self.frame_box) else {
            return;
        };
        let k = scaling(&s);
        self.hit = Some(placement::hit_rect(
            shape.w,
            shape.h,
            p.scale,
            self.cx - bx.x as f64,
            k,
            bx,
        ));
        self.buffer = self.buffer_of(&shape, &s, p.scale, bx);
        self.send_hit(ctx);
        self.send_frame(ctx);
        self.black_rects(ctx, false);
    }

    /// Step 3: a frame drawn by `Motion`; the box and the hit rectangle grow to hold it, never shrink here.
    fn drawn(&mut self, ctx: C, shape: Shape) {
        let (Some(s), Some(old_box)) = (self.chosen().cloned(), self.frame_box) else {
            return;
        };
        let k = scaling(&s);
        let a = placement::usable_width(&s);
        let (frame, scale) = placement::fit(&shape, a);
        let (bw, bh) = (old_box.width as f64 / k, old_box.height as f64 / k);
        let mut bx = old_box;
        if frame * scale > bw || shape.h * scale > bh {
            let w = bw.max(a.min((frame * scale).ceil() + 16.0));
            let h = bh.max((shape.h * scale * 1.15).ceil() + 2.0);
            let wd = (w * k).round() as i32;
            bx = Rect {
                x: placement::box_x(&s, self.cx, wd),
                width: wd,
                height: (h * k).round() as i32,
                ..bx
            };
        }
        let notch_x = self.cx - bx.x as f64;
        let half = frame * scale * k / 2.0;
        let l = (notch_x - half).floor() as i32;
        let need = Rect {
            x: l,
            y: 0,
            width: (notch_x + half).ceil() as i32 - l,
            height: (shape.h * scale * k).ceil() as i32,
        }
        .intersect(own(bx));
        let dx = old_box.x - bx.x;
        let hit = match self.hit.map(|h| shift(h, dx, 0).intersect(own(bx))) {
            Some(h) if h.union(need) == h => h,
            Some(h) => union(h, need),
            None => need,
        };
        self.buffer = union(
            shift(self.buffer, dx, 0),
            self.buffer_of(&shape, &s, scale, bx),
        )
        .intersect(own(bx));
        self.hit = Some(hit);
        if bx != old_box {
            self.frame_box = Some(bx);
            if self.ready() {
                ctx.emit(Effect::Place(WindowId::Notch, bx));
            }
        }
        self.send_hit(ctx);
        self.send_frame(ctx);
    }

    // --- Intents ---

    fn intent(&mut self, ctx: C, i: Intent) {
        match i {
            Intent::Pressed { y, desktop_x, .. } => {
                if self.swallow {
                    self.swallow = false;
                    Self::fact(ctx, OverlayFact::SwallowClick(false));
                }
                let can = self.st.draggable && self.life == Life::Shown && !self.menu_open;
                if can && (0.0..=8.0).contains(&y) && self.drag == Drag::Idle {
                    self.drag = Drag::Pressed {
                        start_x: desktop_x,
                        start_cx: self.cx,
                        stored: self.st.position,
                    };
                    Self::fact(ctx, OverlayFact::DraggingPosition(true));
                }
            }
            Intent::DragMoved { desktop_x } => self.drag_moved(ctx, desktop_x),
            Intent::Released => self.end_drag(ctx, true),
            Intent::PointerLost => {
                let dragging = matches!(self.drag, Drag::Dragging { .. });
                self.end_drag(ctx, dragging);
            }
            Intent::Escape => self.escape(ctx),
            Intent::FieldFocused { by_user: false } => {
                if self.kb == Kb::Free {
                    let op = ctx.next_op();
                    ctx.emit(Effect::TakeKeyboard(op, WindowId::Notch));
                    self.kb = Kb::Offered { op, granted: false };
                }
            }
            Intent::FieldFocused { by_user: true } | Intent::Typed => match self.kb {
                Kb::Free | Kb::Offered { granted: false, .. } => {
                    let op = ctx.next_op();
                    ctx.emit(Effect::TakeKeyboard(op, WindowId::Notch));
                    self.kb = Kb::Asked(op);
                    Self::fact(ctx, OverlayFact::Typing(true));
                }
                Kb::Offered { granted: true, .. } => {
                    self.kb = Kb::Held;
                    Self::fact(ctx, OverlayFact::Typing(true));
                }
                Kb::Asked(_) | Kb::Held => {}
            },
            Intent::FieldLeft => self.kb_end(ctx, true),
            Intent::ChooseScreen(id) => {
                if let Some(i) = self.screens.iter().position(|s| s.id == id) {
                    let key = placement::store_key(&self.screens, i);
                    ctx.emit(Effect::Set(SettingValue::Monitor(key.clone())));
                    ctx.raise(Fact::SettingsChanged);
                    let mut st = self.st.clone();
                    st.monitor = Some(key);
                    self.settings(ctx, st);
                }
            }
            Intent::MenuOpened => {
                self.menu_open = true;
                self.update_watch(ctx);
            }
            Intent::MenuClosed => {
                self.menu_open = false;
                self.update_watch(ctx);
                if self.menu_pending {
                    self.screen_menu(ctx);
                }
                if self.covers {
                    self.maybe_raise(ctx);
                }
            }
            Intent::ResetPosition => {
                self.end_drag(ctx, false);
                ctx.emit(Effect::Set(SettingValue::Position(None)));
                ctx.raise(Fact::SettingsChanged);
                let mut st = self.st.clone();
                st.position = None;
                self.settings(ctx, st);
            }
            Intent::StartRecording => self.start_recording(ctx),
            Intent::KeyRecorded {
                ctrl,
                alt,
                shift,
                win,
                key,
            } => self.key_recorded(ctx, ctrl, alt, shift, win, key),
            Intent::CancelRecording => self.cancel_recording(ctx),
        }
    }

    // --- Drag (step 7) ---

    fn drag_moved(&mut self, ctx: C, desktop_x: f64) {
        let Some(s) = self.chosen().cloned() else {
            return;
        };
        let k = scaling(&s);
        if let Drag::Pressed {
            start_x,
            start_cx,
            stored,
        } = self.drag
        {
            if (desktop_x - start_x).abs() < 4.0 * k {
                return;
            }
            self.drag = Drag::Dragging {
                start_x,
                start_cx,
                stored,
                last_x: desktop_x,
                fraction: placement::fraction(&s, start_cx),
                last_cx: start_cx,
                lean_sent: false,
            };
            Self::fact(ctx, OverlayFact::DragStarted);
            ctx.emit(Effect::GrabEscape(true));
            self.swallow = true;
            Self::fact(ctx, OverlayFact::SwallowClick(true));
        }
        let Drag::Dragging {
            start_x,
            start_cx,
            stored,
            last_cx,
            lean_sent,
            ..
        } = self.drag
        else {
            return;
        };
        let cx = placement::clamp_cx(&s, &self.st.place(), start_cx + (desktop_x - start_x));
        let fraction = placement::fraction(&s, cx);
        let mut lean = lean_sent;
        if self.st.jelly && self.animations && cx != last_cx {
            Self::fact(
                ctx,
                OverlayFact::Lean {
                    target_px: ((last_cx - cx) / k * 3.0).clamp(-18.0, 18.0),
                },
            );
            lean = true;
        }
        self.drag = Drag::Dragging {
            start_x,
            start_cx,
            stored,
            last_x: desktop_x,
            fraction,
            last_cx: cx,
            lean_sent: lean,
        };
        self.move_to(ctx, cx);
    }

    /// Keeps the size of the box in force, takes `x` and `notch_x` from part 1 step 5, sends `Place`.
    fn move_to(&mut self, ctx: C, cx: f64) {
        let (Some(s), Some(bx)) = (self.chosen().cloned(), self.frame_box) else {
            return;
        };
        let x = placement::box_x(&s, cx, bx.width);
        let nb = Rect { x, ..bx };
        let dn = ((cx - x as f64) - (self.cx - bx.x as f64)).round() as i32;
        if let Some(h) = self.hit {
            self.hit = Some(shift(h, dn, 0).intersect(own(nb)));
        }
        self.buffer = shift(self.buffer, dn, 0).intersect(own(nb));
        self.cx = cx;
        if let Some((_, p)) = &mut self.last {
            p.cx = cx;
            p.window = Rect { x, ..p.window };
            p.notch_x = cx - x as f64;
        }
        if nb != bx {
            self.frame_box = Some(nb);
            if self.ready() {
                ctx.emit(Effect::Place(WindowId::Notch, nb));
            }
        }
        self.send_hit(ctx);
        self.send_frame(ctx);
        Self::fact(
            ctx,
            OverlayFact::NotchAnchor {
                cx,
                top: nb.y,
                scaling: scaling(&s),
            },
        );
        self.black_rects(ctx, false);
    }

    /// Ends `Pressed` or `Dragging`; `save` stores the fraction of a running drag.
    fn end_drag(&mut self, ctx: C, save: bool) {
        match std::mem::take(&mut self.drag) {
            Drag::Idle => return,
            Drag::Pressed { .. } => {}
            Drag::Dragging {
                fraction,
                lean_sent,
                ..
            } => {
                ctx.emit(Effect::GrabEscape(false));
                if lean_sent {
                    Self::fact(ctx, OverlayFact::Lean { target_px: 0.0 });
                }
                if save {
                    ctx.emit(Effect::Set(SettingValue::Position(Some(fraction))));
                    ctx.raise(Fact::SettingsChanged);
                    self.st.position = Some(fraction);
                }
            }
        }
        Self::fact(ctx, OverlayFact::DraggingPosition(false));
    }

    fn escape(&mut self, ctx: C) {
        match self.drag {
            Drag::Idle => {
                // Keyboard table: Escape closes the notch and ends typing.
                Self::fact(ctx, OverlayFact::Escape);
                self.kb_end(ctx, true);
            }
            Drag::Pressed { .. } => self.end_drag(ctx, false),
            Drag::Dragging { .. } => {
                // `stored` is still `NotchPosition`: nothing was saved during the drag.
                self.end_drag(ctx, false);
                if let Some((_, p)) = self.run(&self.rest) {
                    self.move_to(ctx, p.cx);
                }
            }
        }
    }

    // --- Keyboard (step 8) ---

    fn granted(&mut self, ctx: C, op: OpId, ok: bool) {
        match self.kb {
            Kb::Offered { op: o, .. } if o == op => {
                if ok {
                    self.kb = Kb::Offered { op, granted: true };
                } else {
                    self.kb = Kb::Free;
                    self.log(ctx, "overlay.keyboard");
                }
            }
            Kb::Asked(o) if o == op => {
                if ok {
                    self.kb = Kb::Held;
                } else {
                    self.kb = Kb::Free;
                    self.log(ctx, "overlay.keyboard");
                    Self::fact(ctx, OverlayFact::Typing(false));
                }
            }
            _ => {}
        }
    }

    fn kb_gone(&mut self, ctx: C) {
        let typing = matches!(self.kb, Kb::Asked(_) | Kb::Held);
        self.kb = Kb::Free;
        if typing {
            Self::fact(ctx, OverlayFact::Typing(false));
        }
    }

    /// Every end of typing except `KeyboardGone`: `GiveKeyboard`, `Free`.
    fn kb_end(&mut self, ctx: C, give: bool) {
        if self.kb == Kb::Free {
            return;
        }
        let typing = matches!(self.kb, Kb::Asked(_) | Kb::Held);
        self.kb = Kb::Free;
        if give {
            ctx.emit(Effect::GiveKeyboard(WindowId::Notch));
        }
        if typing {
            Self::fact(ctx, OverlayFact::Typing(false));
        }
    }

    // --- Click watch (step 9) ---

    fn update_watch(&mut self, ctx: C) {
        let want = self.closable || self.menu_open;
        if want != self.watch {
            self.watch = want;
            ctx.emit(Effect::WatchClicks(want));
        }
    }

    // --- Shortcut (steps 10, 11) ---

    fn stored_combo(&self) -> HotKeyCombo {
        hotkey::read(&self.st.combo)
    }

    fn register(&mut self, ctx: C, combo: HotKeyCombo, previous: Option<HotKeyCombo>) {
        let op = ctx.next_op();
        ctx.emit(Effect::RegisterHotKey(op, combo.clone()));
        self.shortcut = Shortcut::Asking {
            op,
            combo,
            previous,
        };
    }

    fn shortcut_start(&mut self, ctx: C) {
        if self.st.wanted() && self.shortcut == Shortcut::Off {
            let c = self.stored_combo();
            self.register(ctx, c, None);
        }
    }

    fn store_combo(&mut self, ctx: C, c: &HotKeyCombo) {
        let t = hotkey::write(c);
        ctx.emit(Effect::Set(SettingValue::HotKeyCombo(t.clone())));
        ctx.raise(Fact::SettingsChanged);
        self.st.combo = t;
    }

    fn peek(ctx: C, text: String, value: String, secs: u32) {
        Self::fact(ctx, OverlayFact::Peek(Peek { text, value, secs }));
    }

    fn peek_chosen(ctx: C, c: &HotKeyCombo) {
        Self::peek(
            ctx,
            format!("Shortcut: {}", hotkey::write(c)),
            "Opens and closes the notch from anywhere".into(),
            4,
        );
    }

    fn tell_taken(&mut self, ctx: C, c: &HotKeyCombo) {
        Self::fact(ctx, OverlayFact::ShortcutTaken(true));
        let name = hotkey::write(c);
        if self.st.hide_notch {
            if !self.told_hidden {
                self.told_hidden = true;
                Self::peek(
                    ctx,
                    format!("{name} is taken by another app"),
                    "The notch stays visible · choose another shortcut in Settings".into(),
                    8,
                );
            }
        } else if !self.told_taken {
            self.told_taken = true;
            Self::peek(
                ctx,
                format!("{name} is taken by another app"),
                format!("The shortcut stays {name}"),
                6,
            );
        }
    }

    fn shortcut_settings(&mut self, ctx: C, old: &Settings) {
        let was = old.wanted();
        let now = self.st.wanted();
        let combo = self.stored_combo();
        let flags_changed = old.hot_key != self.st.hot_key || old.hide_notch != self.st.hide_notch;
        match self.shortcut.clone() {
            Shortcut::Off => {
                if now && !was {
                    self.register(ctx, combo, None);
                }
            }
            Shortcut::Asking {
                combo: c, previous, ..
            } => {
                if !now {
                    ctx.emit(Effect::UnregisterHotKey);
                    if previous.is_some() {
                        self.store_combo(ctx, &c);
                    }
                    self.shortcut = Shortcut::Off;
                } else if c != combo && previous.is_none() {
                    ctx.emit(Effect::UnregisterHotKey);
                    self.register(ctx, combo, None);
                }
            }
            Shortcut::Registered(c) => {
                if !now {
                    ctx.emit(Effect::UnregisterHotKey);
                    self.shortcut = Shortcut::Off;
                } else if c != combo {
                    ctx.emit(Effect::UnregisterHotKey);
                    self.register(ctx, combo, None);
                }
            }
            Shortcut::Taken(c) => {
                if !now {
                    self.shortcut = Shortcut::Off;
                } else if c != combo {
                    ctx.emit(Effect::UnregisterHotKey);
                    self.register(ctx, combo, None);
                } else if flags_changed {
                    self.register(ctx, combo, None);
                }
            }
            Shortcut::Recording { previous } => {
                if previous != combo {
                    self.shortcut = Shortcut::Recording { previous: combo };
                }
            }
        }
    }

    fn hot_key_result(&mut self, ctx: C, op: Option<OpId>, registered: bool) {
        match self.shortcut.clone() {
            Shortcut::Asking {
                op: o,
                combo,
                previous,
            } if op.is_none_or(|op| op == o) => {
                if registered {
                    self.shortcut = Shortcut::Registered(combo.clone());
                    Self::fact(ctx, OverlayFact::ShortcutTaken(false));
                    if previous.is_some() {
                        self.store_combo(ctx, &combo);
                        if self.vis != Vis::HiddenByChoice {
                            Self::peek_chosen(ctx, &combo);
                        }
                    }
                } else if let Some(p) = previous {
                    self.register(ctx, p.clone(), None);
                    Self::peek(
                        ctx,
                        format!("{} is taken by another app", hotkey::write(&combo)),
                        format!("The shortcut stays {}", hotkey::write(&p)),
                        6,
                    );
                } else {
                    self.shortcut = Shortcut::Taken(combo.clone());
                    self.tell_taken(ctx, &combo);
                }
            }
            Shortcut::Registered(c) if op.is_none() => {
                self.shortcut = Shortcut::Taken(c.clone());
                self.tell_taken(ctx, &c);
            }
            _ => {}
        }
    }

    fn start_recording(&mut self, ctx: C) {
        let previous = match self.shortcut.clone() {
            Shortcut::Recording { .. } => return,
            Shortcut::Off | Shortcut::Taken(_) => self.stored_combo(),
            Shortcut::Asking {
                combo, previous, ..
            } => {
                ctx.emit(Effect::UnregisterHotKey);
                previous.unwrap_or(combo)
            }
            Shortcut::Registered(c) => {
                ctx.emit(Effect::UnregisterHotKey);
                c
            }
        };
        let now = hotkey::write(&previous);
        self.shortcut = Shortcut::Recording { previous };
        let op = ctx.next_op();
        ctx.emit(Effect::Create(
            op,
            WindowId::ShortcutDialog,
            WindowKind::Normal,
        ));
        self.dialog = Some(op);
        self.dialog_view = DialogView {
            open: true,
            now_text: now.clone(),
            pressed_text: now,
            hint_shown: false,
        };
        ctx.emit(Effect::Dialog(self.dialog_view.clone()));
    }

    /// 380 by 220 logical px times the scaling of the screen holding the hub's centre, centred on the hub's bounds,
    /// or on the notch screen's work area.
    fn dialog_rect(&self) -> Rect {
        let hub = self
            .bounds
            .iter()
            .find(|(w, _)| *w == WindowId::Hub)
            .map(|(_, r)| *r);
        let centre = |r: Rect| (r.x + r.width / 2, r.y + r.height / 2);
        let (area, k) = match hub {
            Some(r) => {
                let (cx, cy) = centre(r);
                let k = self
                    .screens
                    .iter()
                    .find(|s| screen_rect(s).contains(cx, cy))
                    .map_or(1.0, scaling);
                (r, k)
            }
            None => self
                .chosen()
                .map_or((Rect::default(), 1.0), |s| (s.work, scaling(s))),
        };
        let (w, h) = ((380.0 * k).round() as i32, (220.0 * k).round() as i32);
        let (cx, cy) = centre(area);
        Rect {
            x: cx - w / 2,
            y: cy - h / 2,
            width: w,
            height: h,
        }
    }

    fn dialog_created(&mut self, ctx: C, op: OpId, r: Result<(), &'static str>) {
        if self.dialog != Some(op) {
            return;
        }
        match r {
            Ok(()) => {
                let rect = self.dialog_rect();
                ctx.emit(Effect::Place(WindowId::ShortcutDialog, rect));
                self.bounds_of(ctx, WindowId::ShortcutDialog, Some(rect), true);
                ctx.emit(Effect::Show(WindowId::ShortcutDialog));
                ctx.emit(Effect::Activate(WindowId::ShortcutDialog));
            }
            Err(_) => {
                self.dialog = None;
                self.log(ctx, "overlay.dialog");
                self.cancel_recording(ctx);
            }
        }
    }

    fn close_dialog(&mut self, ctx: C) {
        if self.dialog.take().is_some() {
            ctx.emit(Effect::Destroy(WindowId::ShortcutDialog));
            self.forget_window(ctx, WindowId::ShortcutDialog);
        }
        if self.dialog_view.open {
            self.dialog_view = DialogView::default();
            ctx.emit(Effect::Dialog(self.dialog_view.clone()));
        }
    }

    fn cancel_recording(&mut self, ctx: C) {
        let Shortcut::Recording { previous } = self.shortcut.clone() else {
            return;
        };
        self.close_dialog(ctx);
        if self.st.wanted() {
            self.register(ctx, previous, None);
        } else {
            self.shortcut = Shortcut::Off;
        }
    }

    fn key_recorded(
        &mut self,
        ctx: C,
        ctrl: bool,
        alt: bool,
        shift: bool,
        win: bool,
        key: Option<String>,
    ) {
        let Shortcut::Recording { previous } = self.shortcut.clone() else {
            return;
        };
        let (text, hint) = match hotkey::record(ctrl, alt, shift, win, key.as_deref()) {
            Recorded::Partial(t) => (t, false),
            Recorded::Refused(t) => (t, true),
            Recorded::Accepted(c) => {
                self.close_dialog(ctx);
                if c == previous {
                    if self.st.wanted() {
                        self.register(ctx, c, None);
                    } else {
                        self.shortcut = Shortcut::Off;
                    }
                } else if self.st.wanted() {
                    self.register(ctx, c, Some(previous));
                } else {
                    self.store_combo(ctx, &c);
                    Self::peek_chosen(ctx, &c);
                    self.shortcut = Shortcut::Off;
                }
                return;
            }
        };
        self.dialog_view.pressed_text = text;
        self.dialog_view.hint_shown = hint;
        ctx.emit(Effect::Dialog(self.dialog_view.clone()));
    }

    fn worker_back(&mut self, ctx: C) {
        ctx.emit(Effect::WantFront);
        match self.shortcut.clone() {
            Shortcut::Registered(c) => self.register(ctx, c, None),
            Shortcut::Asking {
                combo, previous, ..
            } => self.register(ctx, combo, previous),
            _ => {}
        }
        if self.watch {
            ctx.emit(Effect::WatchClicks(true));
        }
        if matches!(self.drag, Drag::Dragging { .. }) {
            ctx.emit(Effect::GrabEscape(true));
        }
    }

    // --- Capture (step 12) ---

    fn cap(&self, w: WindowId) -> CapSt {
        self.capture
            .iter()
            .find(|(x, _)| *x == w)
            .map_or(CapSt::Open, |(_, c)| *c)
    }

    fn set_cap(&mut self, w: WindowId, c: CapSt) {
        match self.capture.iter_mut().find(|(x, _)| *x == w) {
            Some(e) => e.1 = c,
            None => self.capture.push((w, c)),
        }
    }

    fn ask(&mut self, ctx: C, w: WindowId) {
        if self.capture_missing {
            self.set_cap(w, CapSt::Refused);
            self.refused_this_share = true;
            return;
        }
        let op = ctx.next_op();
        ctx.emit(Effect::ExcludeFromCapture(op, w, true));
        self.set_cap(w, CapSt::Asked(op));
    }

    fn windows(&self) -> Vec<WindowId> {
        let mut v = Vec::new();
        if self.ready() {
            v.push(WindowId::Notch);
        }
        v.extend(self.bounds.iter().map(|(w, _)| *w));
        v
    }

    fn share_started(&mut self, ctx: C) {
        self.share = true;
        self.refused_this_share = false;
        for w in self.windows() {
            self.ask(ctx, w);
        }
        self.black_rects(ctx, true);
    }

    fn share_ended(&mut self, ctx: C) {
        if !self.share {
            return;
        }
        self.share = false;
        for (w, c) in std::mem::take(&mut self.capture) {
            if c != CapSt::Open && !(self.capture_missing && c == CapSt::Refused) {
                let op = ctx.next_op();
                ctx.emit(Effect::ExcludeFromCapture(op, w, false));
            }
        }
        self.refused_this_share = false;
        self.black = None;
        Self::fact(ctx, OverlayFact::BlackRects(Vec::new()));
    }

    fn capture_result(&mut self, ctx: C, op: OpId, w: WindowId, excluded: bool) {
        if self.cap(w) != CapSt::Asked(op) {
            return;
        }
        if excluded {
            self.set_cap(w, CapSt::Excluded);
        } else {
            self.set_cap(w, CapSt::Refused);
            self.refused_this_share = true;
            self.log(ctx, "overlay.capture");
        }
        self.black_rects(ctx, false);
    }

    fn black_rects(&mut self, ctx: C, always: bool) {
        if !self.share {
            return;
        }
        let mut v = Vec::new();
        for w in self.windows() {
            if !(self.refused_this_share || matches!(self.cap(w), CapSt::Asked(_) | CapSt::Refused))
            {
                continue;
            }
            if w == WindowId::Notch {
                if self.win_hidden {
                    continue;
                }
                let (Some(bx), Some(s)) = (self.frame_box, self.chosen()) else {
                    continue;
                };
                let rim = (8.0 * scaling(s)).ceil() as i32;
                let b = shift(self.buffer, bx.x, bx.y);
                v.push(Rect {
                    x: b.x - rim,
                    y: b.y - rim,
                    width: b.width + 2 * rim,
                    height: b.height + 2 * rim,
                });
            } else if let Some((_, r)) = self.bounds.iter().find(|(x, _)| *x == w) {
                v.push(*r);
            }
        }
        if always || self.black.as_ref() != Some(&v) {
            self.black = Some(v.clone());
            Self::fact(ctx, OverlayFact::BlackRects(v));
        }
    }

    fn bounds_of(&mut self, ctx: C, w: WindowId, r: Option<Rect>, showing: bool) {
        if w == WindowId::Notch {
            return;
        }
        match r {
            Some(r) => match self.bounds.iter_mut().find(|(x, _)| *x == w) {
                Some(e) => e.1 = r,
                None => self.bounds.push((w, r)),
            },
            None => self.bounds.retain(|(x, _)| *x != w),
        }
        if showing && self.share {
            self.ask(ctx, w);
        }
        self.black_rects(ctx, false);
        if w == WindowId::Hub {
            self.hub_screen(ctx);
        }
    }

    fn forget_window(&mut self, ctx: C, w: WindowId) {
        self.bounds.retain(|(x, _)| *x != w);
        self.capture.retain(|(x, _)| *x != w);
        self.black_rects(ctx, false);
    }

    fn hub_screen(&mut self, ctx: C) {
        let hub = self
            .bounds
            .iter()
            .find(|(w, _)| *w == WindowId::Hub)
            .map(|(_, r)| *r);
        let id = hub
            .and_then(|r| {
                let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
                self.screens
                    .iter()
                    .find(|s| screen_rect(s).contains(cx, cy))
                    .map(|s| s.id.clone())
            })
            .or_else(|| self.chosen().map(|s| s.id.clone()));
        if let Some(id) = id
            && self.hub_screen.as_ref() != Some(&id)
        {
            self.hub_screen = Some(id.clone());
            Self::fact(ctx, OverlayFact::HubScreen(id));
        }
    }

    // --- End (step 13) ---

    fn end(&mut self, ctx: C) {
        if matches!(
            self.shortcut,
            Shortcut::Asking { .. } | Shortcut::Registered(_)
        ) {
            ctx.emit(Effect::UnregisterHotKey);
        }
        self.shortcut = Shortcut::Off;
        if self.watch {
            self.watch = false;
            ctx.emit(Effect::WatchClicks(false));
        }
        if matches!(self.drag, Drag::Dragging { .. }) {
            ctx.emit(Effect::GrabEscape(false));
        }
        self.drag = Drag::Idle;
        if self.kb != Kb::Free {
            ctx.emit(Effect::GiveKeyboard(WindowId::Notch));
            self.kb = Kb::Free;
        }
        for k in [
            TimerKey::FrontWindow,
            TimerKey::CreateRetry,
            TimerKey::FadeOut,
            TimerKey::Frame,
        ] {
            ctx.disarm(k);
        }
        self.life = Life::Absent;
    }
}

//! Area `outside` (`docs/design/tools-outside.md`): the *Weather* and *Focumon* state tables, and the steps of
//! `tables` (place field, position, scan, dictation, screenshot card, code store) driven with their operations.
//! Cards and tool lines go out as `Fact::Card`.

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent, WorkerId};
use crate::facts::{CardFact, Fact};
use crate::scheduler::Due;
use holm_base::msg::Mono;
pub use holm_wire::focumon::Phase;
use tables::{
    Act, Card, CardEv, DictEv, Dictation, Place, PlaceEv, PosEv, Position, Scan, ScanEv, Store,
    StoreEv,
};

const MIN: u64 = 60_000;
const TICK: u64 = 30 * MIN;
const RETRY: u64 = 5 * MIN;
const STALE: u64 = 180 * MIN;
const FOCUMON_STALE: u64 = 150_000;
const PAUSE: u64 = 250;
pub const FOCUMON_APP: &str = "https://focumon.com/app";

/// The settings members this area reads (`storage.md` owns them; they come as an event until it is built).
/// Coordinates are in ten-thousandths of a degree: the address carries at most 4 decimals (W4).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Settings {
    pub weather: bool,
    pub place: Option<(i32, i32)>,
    pub focumon: bool,
}

/// A status that passed `formats-neighbours.md` 3.3; `anchor_ms` is relative to its arrival (the listener's view).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub phase: Phase,
    pub down: bool,
    pub anchor_ms: i64,
    pub name: String,
    pub picture: Option<String>,
}

impl Shown {
    /// `None` is *gone*.
    pub fn from_wire(s: holm_wire::focumon::Status) -> Option<Self> {
        match s {
            holm_wire::focumon::Status::Gone => None,
            holm_wire::focumon::Status::Shown {
                phase,
                down,
                anchor_ms,
                name,
                picture,
            } => Some(Shown {
                phase,
                down,
                anchor_ms,
                name,
                picture,
            }),
        }
    }
}

/// The part of a forecast answer this area keeps (6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Current {
    pub degrees: i32,
    pub code: u16,
    pub is_day: bool,
    /// The rain of the next hour (6.2): minutes to the first slot and thousandths of a millimetre.
    pub rain: Option<(i64, i64)>,
}

/// The weather text of W1 and W5; the painter adds the city (`holm_tools::weather::city` of the saved label).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeatherText {
    /// A fresh forecast: degrees ("7°"), summary word, icon code and day mark, rain note.
    Forecast {
        degrees: String,
        summary: &'static str,
        code: u16,
        is_day: bool,
        rain: Option<String>,
    },
    /// No fresh forecast: the one text of the open notch (the closed notch shows the clock).
    Line(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Settings(Settings),
    /// Place chosen (W2) or found (W3): saved already by the settings function.
    PlaceChosen((i32, i32)),
    /// `None`: the answer had no `current`.
    ForecastDone(OpId, Option<Current>),
    ForecastFailed(OpId),
    ListenerUp,
    ListenerBusy,
    /// `None` is *gone*.
    FocumonStatus(Option<Shown>),
    PictureFetched(OpId, Vec<u8>),
    /// The decoded picture as a counted handle (`view-models.md`).
    PictureDone(OpId, u64),
    PictureFailed(OpId),
    FocumonChip,
    Opened(OpId),
    OpenFailed(OpId),
    /// The other state tables (`tables`); their answers carry the operation.
    Place(PlaceEv),
    PlaceAnswer(OpId, bool),
    Position(PosEv),
    /// `None`: the position was not valid.
    PositionFound(OpId, Option<(i32, i32)>),
    PositionFailed(OpId),
    Scan(ScanEv),
    /// `Grabbed`, `WindowCreated` or `QrRead`.
    ScanAnswer(OpId, ScanEv),
    Dictation(DictEv),
    Card(CardEv),
    CardText(OpId),
    Store(StoreEv),
}

/// Which table an `Effect::Table` action comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Place,
    Position,
    Scan,
    Dictation,
    Card,
    Store,
}

/// The Focumon view (F3); the UI words the tooltip from name, phase and direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocumonView {
    pub letter: Option<char>,
    pub picture: Option<u64>,
    pub name: String,
    pub phase: Phase,
    pub down: bool,
    pub clock: Option<String>,
    pub orange: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `Net(Get)` through the dialler.
    Get {
        op: OpId,
        url: String,
    },
    DecodePicture(OpId, Vec<u8>),
    Open(OpId, String),
    /// `Session(Listen)` / `Session(StopListening)`.
    Listen,
    StopListening,
    FocumonLive(bool),
    Focumon(Option<FocumonView>),
    /// `WeatherNow` (`look.md`), at each change.
    WeatherNow(Option<(u16, bool)>),
    /// W1: what the weather shows, at each change; `None` with `Weather` off.
    Weather(Option<WeatherText>),
    PlaceSearch {
        op: OpId,
        first_only: bool,
    },
    AskPosition(OpId),
    Grab(OpId),
    CreateWindow(OpId),
    ReadQr(OpId),
    ReadText(OpId),
    /// An action of a table that starts no operation (messages, views, cards, disk, Handy).
    Table(Table, Act),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    WeatherTick,
    WeatherRetry,
    WeatherStale,
    FocumonSecond,
    FocumonStale,
    /// `Outside(Suggest)` 250 ms and `Outside(ScanDelay)` 250 ms.
    Suggest,
    ScanDelay,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        use Event::*;
        match *self {
            ForecastDone(op, _)
            | ForecastFailed(op)
            | PictureFetched(op, _)
            | PictureDone(op, _)
            | PictureFailed(op)
            | Opened(op)
            | OpenFailed(op)
            | PlaceAnswer(op, _)
            | PositionFound(op, _)
            | PositionFailed(op)
            | ScanAnswer(op, _)
            | CardText(op) => Some(Answer { op, last: true }),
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
            Effect::Get { op, .. }
            | Effect::DecodePicture(op, _)
            | Effect::Open(op, _)
            | Effect::PlaceSearch { op, .. }
            | Effect::AskPosition(op)
            | Effect::Grab(op)
            | Effect::CreateWindow(op)
            | Effect::ReadQr(op)
            | Effect::ReadText(op) => Some(op),
            _ => None,
        }
    }
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

fn after(c: &C, ms: u64) -> Due {
    Due::mono(Mono(c.now.mono.0 + ms), 0)
}

/// The *Weather* table's states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WeatherPhase {
    #[default]
    Idle,
    Loading(OpId),
    Fresh,
    Failed,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Forecast {
    at: Mono,
    place: (i32, i32),
    now: Current,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Status {
    s: Shown,
    /// Anchor on the `Mono` scale (may lie below 0).
    anchor: i64,
    picture: Option<u64>,
}

#[derive(Debug)]
struct Tables {
    place: Place,
    position: Position,
    scan: Scan,
    dictation: Dictation,
    card: Card,
    store: Store,
    place_op: Option<OpId>,
    pos_op: Option<OpId>,
    scan_op: Option<OpId>,
    card_op: Option<OpId>,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            place: Place::Closed,
            position: Position::NotAsked,
            scan: Scan::Idle,
            dictation: Dictation::Off,
            card: Card::None,
            store: Store::NotRead,
            place_op: None,
            pos_op: None,
            scan_op: None,
            card_op: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct State {
    t: Tables,
    s: Settings,
    started: bool,
    pub weather: WeatherPhase,
    forecast: Option<Forecast>,
    weather_now: Option<(u16, bool)>,
    weather_text: Option<WeatherText>,
    busy: bool,
    status: Option<Status>,
    picture_op: Option<OpId>,
    open_op: Option<OpId>,
    live: bool,
    view: Option<FocumonView>,
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(k) => self.timer(c, k),
            Input::System(s) => self.system(c, s),
            Input::Fact(_) => {}
        }
        self.publish(c);
    }

    fn system(&mut self, c: &mut C, s: &SystemEvent) {
        match s {
            SystemEvent::Started => {
                self.started = true;
                self.weather_start(c);
            }
            SystemEvent::Resumed { .. } => self.weather_resumed(c),
            SystemEvent::WorkerBack(WorkerId::Listener) if self.s.focumon && !self.busy => {
                c.emit(Effect::Listen)
            }
            SystemEvent::Ending { .. } => self.scan(c, ScanEv::Ending),
            SystemEvent::WorkerDied { ops, .. } => {
                if self.t.scan_op.is_some_and(|o| ops.contains(&o)) {
                    self.t.scan_op = None;
                    self.scan(c, ScanEv::WorkerDied);
                }
                for op in ops {
                    if self.weather == WeatherPhase::Loading(*op) {
                        self.weather_failed(c);
                    }
                    if self.picture_op == Some(*op) {
                        self.picture_op = None;
                    }
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Settings(new) => self.settings(c, new),
            Event::PlaceChosen(p) => {
                self.s.place = Some(p);
                if self.s.weather && self.started {
                    self.weather_load(c);
                }
            }
            Event::ForecastDone(op, now) if self.weather == WeatherPhase::Loading(op) => {
                let Some(place) = self.s.place else { return };
                match now {
                    Some(now) => {
                        self.forecast = Some(Forecast {
                            at: c.now.mono,
                            place,
                            now,
                        });
                        c.arm(TimerKey::WeatherStale, after(c, STALE));
                        self.weather_fresh(c);
                    }
                    // W4: without `current`, a forecast of this place in memory makes it a success for the tick.
                    None if self.forecast.is_some_and(|f| f.place == place) => {
                        self.weather_fresh(c)
                    }
                    None => self.weather_failed(c),
                }
            }
            Event::ForecastFailed(op) if self.weather == WeatherPhase::Loading(op) => {
                self.weather_failed(c)
            }
            Event::ForecastDone(..) | Event::ForecastFailed(_) => {}
            Event::ListenerUp => {}
            Event::ListenerBusy => self.busy = true,
            Event::FocumonStatus(s) => self.focumon_status(c, s),
            Event::PictureFetched(op, bytes) if self.picture_op == Some(op) => {
                let d = c.next_op();
                self.picture_op = Some(d);
                c.emit(Effect::DecodePicture(d, bytes));
            }
            Event::PictureDone(op, h) if self.picture_op == Some(op) => {
                self.picture_op = None;
                if let Some(st) = &mut self.status {
                    st.picture = Some(h);
                }
            }
            Event::PictureFailed(op) if self.picture_op == Some(op) => self.picture_op = None,
            Event::PictureFetched(..) | Event::PictureDone(..) | Event::PictureFailed(_) => {}
            Event::FocumonChip => {
                c.raise(Fact::Card(CardFact::CloseNotch { stay_closed: false }));
                let op = c.next_op();
                self.open_op = Some(op);
                c.emit(Effect::Open(op, FOCUMON_APP.into()));
            }
            Event::OpenFailed(op) if self.open_op == Some(op) => {
                self.open_op = None;
                c.raise(Fact::Card(CardFact::ToolLine("Can't open Focumon")));
            }
            Event::Opened(_) | Event::OpenFailed(_) => self.open_op = None,
            Event::Place(e) => self.place(c, e),
            Event::PlaceAnswer(op, found) if self.t.place_op == Some(op) => {
                self.t.place_op = None;
                self.place(
                    c,
                    if found {
                        PlaceEv::Found
                    } else {
                        PlaceEv::Failed
                    },
                )
            }
            Event::Position(e) => self.position(c, e, None),
            Event::PositionFound(op, p) if self.t.pos_op == Some(op) => {
                self.t.pos_op = None;
                self.position(c, PosEv::Found { valid: p.is_some() }, p)
            }
            Event::PositionFailed(op) if self.t.pos_op == Some(op) => {
                self.t.pos_op = None;
                self.position(c, PosEv::Failed, None)
            }
            Event::Scan(e) => self.scan(c, e),
            Event::ScanAnswer(op, e) if self.t.scan_op == Some(op) => {
                self.t.scan_op = None;
                self.scan(c, e)
            }
            Event::Dictation(e) => {
                let (s, acts) = tables::dictation(self.t.dictation, e);
                self.t.dictation = s;
                self.acts(c, Table::Dictation, acts);
            }
            Event::Card(e) => self.card(c, e),
            Event::CardText(op) if self.t.card_op == Some(op) => {
                self.t.card_op = None;
                self.card(c, CardEv::TextDone)
            }
            Event::Store(e) => {
                let (s, acts) = tables::store(self.t.store, e);
                self.t.store = s;
                self.acts(c, Table::Store, acts);
            }
            // Answers of an operation that is no longer the table's: dropped.
            Event::PlaceAnswer(..)
            | Event::PositionFound(..)
            | Event::PositionFailed(_)
            | Event::ScanAnswer(..)
            | Event::CardText(_) => {}
        }
    }

    // ---- The other tables: each step's actions become effects, operations and timers ----

    fn place(&mut self, c: &mut C, e: PlaceEv) {
        let (s, acts) = tables::place(self.t.place, e);
        self.t.place = s;
        self.acts(c, Table::Place, acts);
    }

    fn position(&mut self, c: &mut C, e: PosEv, found: Option<(i32, i32)>) {
        let (s, acts) = tables::position(self.t.position, e);
        self.t.position = s;
        for a in acts {
            match a {
                Act::Ask => {
                    let op = c.next_op();
                    self.t.pos_op = Some(op);
                    c.emit(Effect::AskPosition(op));
                }
                Act::Cancel => cancel(c, &mut self.t.pos_op),
                Act::Weather => {
                    if let Some(p) = found {
                        self.s.place = Some(p);
                        if self.s.weather && self.started {
                            self.weather_load(c);
                        }
                    }
                }
                a => c.emit(Effect::Table(Table::Position, a)),
            }
        }
    }

    fn scan(&mut self, c: &mut C, e: ScanEv) {
        let (s, acts) = tables::scan(self.t.scan, e);
        if self.t.scan == Scan::Idle && s == Scan::Waiting {
            c.arm(TimerKey::ScanDelay, after(c, PAUSE));
        }
        if s == Scan::Idle {
            c.disarm(TimerKey::ScanDelay);
        }
        self.t.scan = s;
        self.acts(c, Table::Scan, acts);
    }

    fn card(&mut self, c: &mut C, e: CardEv) {
        let (s, acts) = tables::card(self.t.card, e);
        self.t.card = s;
        self.acts(c, Table::Card, acts);
    }

    fn acts(&mut self, c: &mut C, t: Table, acts: Vec<Act>) {
        for a in acts {
            let start = |c: &mut C, slot: &mut Option<OpId>| {
                let op = c.next_op();
                *slot = Some(op);
                op
            };
            match (t, a) {
                (Table::Place, Act::Arm) => c.arm(TimerKey::Suggest, after(c, PAUSE)),
                (Table::Place, Act::Disarm) => c.disarm(TimerKey::Suggest),
                (Table::Place, Act::Cancel) => cancel(c, &mut self.t.place_op),
                (Table::Place, Act::Search { first_only }) => {
                    let op = start(c, &mut self.t.place_op);
                    c.emit(Effect::PlaceSearch { op, first_only });
                }
                (Table::Scan, Act::Cancel) => cancel(c, &mut self.t.scan_op),
                (Table::Scan, Act::Grab) => {
                    let op = start(c, &mut self.t.scan_op);
                    c.emit(Effect::Grab(op));
                }
                (Table::Scan, Act::CreateWindow) => {
                    let op = start(c, &mut self.t.scan_op);
                    c.emit(Effect::CreateWindow(op));
                }
                (Table::Scan, Act::ReadQr) => {
                    let op = start(c, &mut self.t.scan_op);
                    c.emit(Effect::ReadQr(op));
                }
                (Table::Scan, Act::End) => {
                    cancel(c, &mut self.t.scan_op);
                    c.emit(Effect::Table(t, a));
                }
                (Table::Card, Act::Cancel) => cancel(c, &mut self.t.card_op),
                (Table::Card, Act::ReadText) => {
                    let op = start(c, &mut self.t.card_op);
                    c.emit(Effect::ReadText(op));
                }
                _ => c.emit(Effect::Table(t, a)),
            }
        }
    }

    fn timer(&mut self, c: &mut C, k: TimerKey) {
        match k {
            TimerKey::WeatherTick | TimerKey::WeatherRetry => {
                if self.s.weather
                    && matches!(
                        self.weather,
                        WeatherPhase::Idle | WeatherPhase::Fresh | WeatherPhase::Failed
                    )
                {
                    self.weather_load(c);
                }
            }
            TimerKey::WeatherStale => {
                self.forecast = None;
                if self.weather == WeatherPhase::Fresh {
                    self.weather = WeatherPhase::Idle;
                }
            }
            TimerKey::FocumonSecond => self.arm_second(c),
            TimerKey::FocumonStale => self.focumon_clear(c),
            TimerKey::Suggest => self.place(c, PlaceEv::Suggest),
            TimerKey::ScanDelay => self.scan(c, ScanEv::Delay),
        }
    }

    fn settings(&mut self, c: &mut C, new: Settings) {
        let old = std::mem::replace(&mut self.s, new);
        if old.focumon != self.s.focumon {
            if self.s.focumon {
                // Off and on tries the port again (F1).
                self.busy = false;
                c.emit(Effect::Listen);
            } else {
                c.emit(Effect::StopListening);
                self.focumon_clear(c);
            }
        }
        if !self.started {
            return;
        }
        if !self.s.weather {
            if old.weather {
                self.weather_off(c);
            }
        } else if !old.weather {
            self.weather_on(c);
        } else if old.place != self.s.place {
            self.weather_load(c);
        }
    }

    // ---- Weather (W4 and the *Weather* table) ----

    fn weather_start(&mut self, c: &mut C) {
        if !self.s.weather {
            self.weather = WeatherPhase::Off;
        } else {
            self.weather_load(c);
        }
    }

    /// Starts one request; with no place saved nothing is sent.
    fn weather_load(&mut self, c: &mut C) {
        if let WeatherPhase::Loading(op) = self.weather {
            c.cancel(op);
        }
        c.disarm(TimerKey::WeatherTick);
        c.disarm(TimerKey::WeatherRetry);
        let Some((lat, lon)) = self.s.place else {
            self.weather = WeatherPhase::Idle;
            return;
        };
        let op = c.next_op();
        self.weather = WeatherPhase::Loading(op);
        let url = holm_tools::weather::forecast_url(lat as f64 / 1e4, lon as f64 / 1e4);
        c.emit(Effect::Get { op, url });
    }

    fn weather_fresh(&mut self, c: &mut C) {
        self.weather = WeatherPhase::Fresh;
        c.arm(TimerKey::WeatherTick, after(c, TICK));
    }

    fn weather_failed(&mut self, c: &mut C) {
        self.weather = WeatherPhase::Failed;
        c.arm(TimerKey::WeatherRetry, after(c, RETRY));
    }

    fn young(&self, c: &C) -> Option<Forecast> {
        self.forecast
            .filter(|f| Some(f.place) == self.s.place && c.now.mono.0 < f.at.0 + TICK)
    }

    fn weather_on(&mut self, c: &mut C) {
        match self.young(c) {
            Some(f) => {
                self.weather = WeatherPhase::Fresh;
                c.arm(TimerKey::WeatherTick, Due::mono(Mono(f.at.0 + TICK), 0));
            }
            None => self.weather_load(c),
        }
    }

    fn weather_off(&mut self, c: &mut C) {
        if let WeatherPhase::Loading(op) = self.weather {
            c.cancel(op);
        }
        c.disarm(TimerKey::WeatherTick);
        c.disarm(TimerKey::WeatherRetry);
        self.weather = WeatherPhase::Off;
    }

    fn weather_resumed(&mut self, c: &mut C) {
        if !self.s.weather {
            return;
        }
        match self.weather {
            WeatherPhase::Idle | WeatherPhase::Failed => self.weather_load(c),
            WeatherPhase::Fresh if self.young(c).is_none() => self.weather_load(c),
            _ => {}
        }
    }

    // ---- Focumon (F1, F3, F5 and the *Focumon* table) ----

    fn focumon_status(&mut self, c: &mut C, s: Option<Shown>) {
        if !self.s.focumon {
            return;
        }
        let Some(s) = s else {
            self.focumon_clear(c);
            return;
        };
        let old = self.status.as_ref().and_then(|o| o.s.picture.clone());
        let keep = old.is_some() && old == s.picture;
        let picture = if keep {
            self.status.as_ref().and_then(|o| o.picture)
        } else {
            None
        };
        if !keep {
            if let Some(op) = self.picture_op.take() {
                c.cancel(op);
            }
            if let Some(url) = &s.picture {
                let op = c.next_op();
                self.picture_op = Some(op);
                c.emit(Effect::Get {
                    op,
                    url: url.clone(),
                });
            }
        }
        let anchor = c.now.mono.0 as i64 + s.anchor_ms;
        self.status = Some(Status { s, anchor, picture });
        c.arm(TimerKey::FocumonStale, after(c, FOCUMON_STALE));
        self.arm_second(c);
    }

    fn focumon_clear(&mut self, c: &mut C) {
        self.status = None;
        if let Some(op) = self.picture_op.take() {
            c.cancel(op);
        }
        c.disarm(TimerKey::FocumonSecond);
        c.disarm(TimerKey::FocumonStale);
    }

    /// Milliseconds on the clock, never below 0; `None` for idle.
    fn clock_ms(&self, now: Mono) -> Option<i64> {
        let st = self.status.as_ref()?;
        if st.s.phase == Phase::Idle {
            return None;
        }
        let n = now.0 as i64;
        Some(
            if st.s.down {
                st.anchor - n
            } else {
                n - st.anchor
            }
            .max(0),
        )
    }

    /// F3: armed at the next change of the shown second, tolerance 0; a count-down at 0 stops.
    fn arm_second(&mut self, c: &mut C) {
        let down = self.status.as_ref().is_some_and(|s| s.s.down);
        match self.clock_ms(c.now.mono) {
            Some(ms) if down && ms > 0 => {
                c.arm(TimerKey::FocumonSecond, after(c, (ms % 1000 + 1) as u64))
            }
            Some(ms) if !down => {
                c.arm(TimerKey::FocumonSecond, after(c, (1000 - ms % 1000) as u64))
            }
            _ => c.disarm(TimerKey::FocumonSecond),
        }
    }

    fn publish(&mut self, c: &mut C) {
        let live = self
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.s.phase, Phase::Focus | Phase::Break));
        if live != self.live {
            self.live = live;
            c.emit(Effect::FocumonLive(live));
        }
        let view = self.status.as_ref().map(|st| FocumonView {
            letter: if st.picture.is_some() {
                None
            } else {
                st.s.name
                    .chars()
                    .next()
                    .map(|l| l.to_uppercase().next().unwrap_or(l))
            },
            picture: st.picture,
            name: st.s.name.clone(),
            phase: st.s.phase,
            down: st.s.down,
            clock: self.clock_ms(c.now.mono).map(|ms| clock_text(ms / 1000)),
            orange: st.s.phase == Phase::Break,
        });
        if view != self.view {
            self.view = view.clone();
            c.emit(Effect::Focumon(view));
        }
        let now = self
            .forecast
            .filter(|f| self.s.weather && Some(f.place) == self.s.place)
            .map(|f| (f.now.code, f.now.is_day));
        if now != self.weather_now {
            self.weather_now = now;
            c.emit(Effect::WeatherNow(now));
        }
        let text = self.weather_text();
        if text != self.weather_text {
            self.weather_text = text.clone();
            c.emit(Effect::Weather(text));
        }
    }

    /// W1: a fresh forecast (the stale timer drops it after 3 hours), else the one text by place and position.
    fn weather_text(&self) -> Option<WeatherText> {
        use holm_tools::weather as w;
        if !self.s.weather {
            return None;
        }
        if let Some(f) = self.forecast.filter(|f| Some(f.place) == self.s.place) {
            let n = f.now;
            return Some(WeatherText::Forecast {
                degrees: w::degrees(n.degrees as f64),
                summary: w::summary(n.code as i32, n.is_day),
                code: n.code,
                is_day: n.is_day,
                rain: n.rain.map(|(minutes, milli)| {
                    w::rain_note(w::Rain {
                        minutes,
                        mm: milli as f64 / 1000.0,
                    })
                }),
            });
        }
        Some(WeatherText::Line(match (self.s.place, self.t.position) {
            (None, Position::NotAsked) => "+ Weather",
            (None, Position::Asking) => "Finding approximate location…",
            (None, Position::Failed) => "Choose weather city",
            (Some(_), _) if self.weather == WeatherPhase::Failed => {
                "Weather unavailable · will retry"
            }
            (Some(_), _) => "Loading weather…",
        }))
    }
}

/// Cancels the table's running operation, if any.
fn cancel(c: &mut C, slot: &mut Option<OpId>) {
    if let Some(op) = slot.take() {
        c.cancel(op);
    }
}

/// F3: "24:13" or "1:02:03".
pub fn clock_text(s: i64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub mod tables;
#[cfg(test)]
mod tests;

//! Area `outside` (`docs/design/tools-outside.md`): the *Weather* and *Focumon* state tables. Logic only; the other
//! tables of the document (place field, position, scan, dictation, screenshot card, code store) are listed as gaps in
//! `docs/findings-pkg-2-10.md`. Outgoing facts go out as this area's effects until `notch-cards.md` owns them.

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent, WorkerId};
use crate::scheduler::Due;
use holm_base::msg::Mono;
pub use holm_wire::focumon::Phase;

const MIN: u64 = 60_000;
const TICK: u64 = 30 * MIN;
const RETRY: u64 = 5 * MIN;
const STALE: u64 = 180 * MIN;
const FOCUMON_STALE: u64 = 150_000;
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
    /// Facts of `notch-cards.md`.
    CloseNotch {
        stay_closed: bool,
    },
    ToolLine(&'static str),
    FocumonLive(bool),
    Focumon(Option<FocumonView>),
    /// `WeatherNow` (`look.md`), at each change.
    WeatherNow(Option<(u16, bool)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    WeatherTick,
    WeatherRetry,
    WeatherStale,
    FocumonSecond,
    FocumonStale,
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
            | OpenFailed(op) => Some(Answer { op, last: true }),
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
            Effect::Get { op, .. } | Effect::DecodePicture(op, _) | Effect::Open(op, _) => Some(op),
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

#[derive(Debug, Default)]
pub struct State {
    s: Settings,
    started: bool,
    pub weather: WeatherPhase,
    forecast: Option<Forecast>,
    weather_now: Option<(u16, bool)>,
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
            SystemEvent::WorkerDied { ops, .. } => {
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
                c.emit(Effect::CloseNotch { stay_closed: false });
                let op = c.next_op();
                self.open_op = Some(op);
                c.emit(Effect::Open(op, FOCUMON_APP.into()));
            }
            Event::OpenFailed(op) if self.open_op == Some(op) => {
                self.open_op = None;
                c.emit(Effect::ToolLine("Can't open Focumon"));
            }
            Event::Opened(_) | Event::OpenFailed(_) => self.open_op = None,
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

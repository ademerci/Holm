//! Table tests of `tools-outside.md`: *Weather* (TLB-005) and *Focumon* (TLB-023), scripted clock, no network.

use super::*;
use crate::common::{Now, Ops, Out, Seed, SystemEffect};
use crate::facts::AreaId;
use holm_base::msg::Wall;
use std::collections::BTreeMap;

struct H {
    st: State,
    ops: Ops,
    t: u64,
    timers: BTreeMap<TimerKey, u64>,
    cancelled: Vec<OpId>,
}

impl H {
    fn new(s: Settings) -> Self {
        let mut h = H {
            st: State::default(),
            ops: Ops::default(),
            t: 0,
            timers: BTreeMap::new(),
            cancelled: Vec::new(),
        };
        h.ev(Event::Settings(s));
        h.sys(SystemEvent::Started);
        h
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.t),
            wall: Wall(self.t as i64),
        };
        let mut c = Ctx::new(AreaId::Outside, now, Seed([1; 32]), &mut self.ops);
        self.st.handle(&mut c, input);
        let (eff, timers, _) = c.into_parts();
        for (k, d) in timers {
            match d {
                Some(Due::Once {
                    at: crate::scheduler::Time::Mono(m),
                    ..
                }) => {
                    self.timers.insert(k, m.0);
                }
                _ => {
                    self.timers.remove(&k);
                }
            }
        }
        let mut own = Vec::new();
        for e in eff {
            match e {
                Out::Own(e) => own.push(e),
                Out::System(SystemEffect::Cancel(op)) => self.cancelled.push(op),
                Out::System(_) => {}
            }
        }
        own
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    fn sys(&mut self, s: SystemEvent) -> Vec<Effect> {
        self.run(Input::System(&s))
    }
    /// Moves the clock to `t`, firing every timer due on the way, in order.
    fn to(&mut self, t: u64) -> Vec<Effect> {
        let mut out = Vec::new();
        loop {
            let next = self
                .timers
                .iter()
                .filter(|(_, at)| **at <= t)
                .min_by_key(|(_, at)| **at)
                .map(|(k, at)| (*k, *at));
            let Some((k, at)) = next else { break };
            self.timers.remove(&k);
            self.t = at.max(self.t);
            out.extend(self.run(Input::Timer(k)));
        }
        self.t = t;
        out
    }
    fn gets(out: &[Effect]) -> Vec<OpId> {
        out.iter()
            .filter_map(|e| match e {
                Effect::Get { op, .. } => Some(*op),
                _ => None,
            })
            .collect()
    }
    fn focumon(out: &[Effect]) -> Option<Option<FocumonView>> {
        out.iter().rev().find_map(|e| match e {
            Effect::Focumon(v) => Some(v.clone()),
            _ => None,
        })
    }
    fn clock(&self) -> Option<String> {
        self.st.view.as_ref().and_then(|v| v.clock.clone())
    }
}

const ZURICH: (i32, i32) = (473769, 85417);
const BERN: (i32, i32) = (469480, 74474);
const MIN: u64 = 60_000;
const NOW: Current = Current {
    degrees: 7,
    code: 3,
    is_day: true,
};

fn weather(place: Option<(i32, i32)>) -> Settings {
    Settings {
        weather: true,
        place,
        focumon: false,
    }
}

#[test]
fn tlb_005_one_request_per_30_minutes_retry_and_stale() {
    let mut h = H::new(weather(Some(ZURICH)));
    let op = match h.st.weather {
        WeatherPhase::Loading(op) => op,
        p => panic!("{p:?}"),
    };
    // Tick while loading: one at a time.
    assert!(H::gets(&h.run(Input::Timer(TimerKey::WeatherTick))).is_empty());
    let out = h.ev(Event::ForecastDone(op, Some(NOW)));
    assert!(out.contains(&Effect::WeatherNow(Some((3, true)))));
    assert_eq!(h.st.weather, WeatherPhase::Fresh);
    assert_eq!(h.timers[&TimerKey::WeatherTick], 30 * MIN);
    // A late or unknown answer is dropped.
    h.ev(Event::ForecastFailed(op));
    assert_eq!(h.st.weather, WeatherPhase::Fresh);
    let out = h.to(30 * MIN);
    let op2 = H::gets(&out)[0];
    h.ev(Event::ForecastFailed(op2));
    assert_eq!(h.st.weather, WeatherPhase::Failed);
    assert_eq!(h.timers[&TimerKey::WeatherRetry], 35 * MIN);
    // Every retry fails: the first success's forecast goes 3 h after it, then nothing more shows.
    let mut t = 35 * MIN;
    let mut requests = 0;
    while t <= 200 * MIN {
        for op in H::gets(&h.to(t)) {
            requests += 1;
            h.ev(Event::ForecastFailed(op));
        }
        t += MIN;
    }
    assert!(requests >= 30);
    assert!(h.st.forecast.is_none(), "nothing after 3 h");
    assert_eq!(h.st.weather_now, None);
}

#[test]
fn tlb_005_new_place_at_once_and_off_sends_nothing() {
    let mut h = H::new(weather(Some(ZURICH)));
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    let out = h.ev(Event::PlaceChosen(BERN));
    assert_eq!(h.cancelled, vec![op]);
    let Effect::Get { url, .. } = &out[0] else {
        panic!("{out:?}")
    };
    assert!(
        url.contains("latitude=46.948&longitude=7.4474"),
        "coordinates, not the name: {url}"
    );
    // Off: cancel, no timers, nothing more.
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    h.ev(Event::Settings(Settings {
        weather: false,
        ..weather(Some(BERN))
    }));
    assert_eq!(h.st.weather, WeatherPhase::Off);
    assert!(h.cancelled.contains(&op));
    assert!(
        !h.timers.contains_key(&TimerKey::WeatherTick)
            && !h.timers.contains_key(&TimerKey::WeatherRetry)
    );
    assert!(H::gets(&h.sys(SystemEvent::Resumed { slept: true })).is_empty());
    assert!(H::gets(&h.to(600 * MIN)).is_empty());
    // A place chosen while off is only saved.
    assert!(H::gets(&h.ev(Event::PlaceChosen(ZURICH))).is_empty());
}

#[test]
fn weather_on_with_a_young_forecast_sends_nothing() {
    let mut h = H::new(weather(Some(ZURICH)));
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    h.ev(Event::ForecastDone(op, Some(NOW)));
    h.t = 10 * MIN;
    h.ev(Event::Settings(Settings {
        weather: false,
        ..weather(Some(ZURICH))
    }));
    h.t = 20 * MIN;
    let out = h.ev(Event::Settings(weather(Some(ZURICH))));
    assert!(H::gets(&out).is_empty());
    assert_eq!(h.st.weather, WeatherPhase::Fresh);
    assert_eq!(h.timers[&TimerKey::WeatherTick], 30 * MIN);
    assert_eq!(
        h.timers[&TimerKey::WeatherStale],
        180 * MIN,
        "the stale timer stays"
    );
    // Off again, then on after 40 min: a request.
    h.ev(Event::Settings(Settings {
        weather: false,
        ..weather(Some(ZURICH))
    }));
    h.t = 40 * MIN;
    assert_eq!(
        H::gets(&h.ev(Event::Settings(weather(Some(ZURICH))))).len(),
        1
    );
}

#[test]
fn weather_answer_without_current() {
    // With a forecast of this place in memory: a success for the tick.
    let mut h = H::new(weather(Some(ZURICH)));
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    h.ev(Event::ForecastDone(op, Some(NOW)));
    let op = H::gets(&h.to(30 * MIN))[0];
    h.ev(Event::ForecastDone(op, None));
    assert_eq!(h.st.weather, WeatherPhase::Fresh);
    assert_eq!(h.timers[&TimerKey::WeatherStale], 180 * MIN);
    // With none: a failure.
    let mut h = H::new(weather(Some(ZURICH)));
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    h.ev(Event::ForecastDone(op, None));
    assert_eq!(h.st.weather, WeatherPhase::Failed);
}

#[test]
fn weather_resumed_and_stale_cells() {
    let mut h = H::new(weather(Some(ZURICH)));
    let WeatherPhase::Loading(op) = h.st.weather else {
        panic!()
    };
    assert!(
        H::gets(&h.sys(SystemEvent::Resumed { slept: true })).is_empty(),
        "Loading: nothing"
    );
    h.ev(Event::ForecastDone(op, Some(NOW)));
    h.t = 10 * MIN;
    assert!(
        H::gets(&h.sys(SystemEvent::Resumed { slept: true })).is_empty(),
        "under 30 min"
    );
    h.t = 31 * MIN;
    assert_eq!(
        H::gets(&h.sys(SystemEvent::Resumed { slept: true })).len(),
        1
    );
    // Stale while loading: forecast dropped, stays Loading.
    h.t = 180 * MIN;
    h.run(Input::Timer(TimerKey::WeatherStale));
    assert!(matches!(h.st.weather, WeatherPhase::Loading(_)));
    assert!(h.st.forecast.is_none());
    // No place: nothing is sent, ever.
    let mut h = H::new(weather(None));
    assert_eq!(h.st.weather, WeatherPhase::Idle);
    assert!(H::gets(&h.sys(SystemEvent::Resumed { slept: true })).is_empty());
}

fn focumon_on() -> Settings {
    Settings {
        focumon: true,
        ..Settings::default()
    }
}

fn status(phase: Phase, down: bool, secs: i64, picture: Option<&str>) -> Option<Shown> {
    Some(Shown {
        phase,
        down,
        anchor_ms: if down { secs * 1000 } else { -secs * 1000 },
        name: "breeze".into(),
        picture: picture.map(str::to_owned),
    })
}

#[test]
fn focumon_listen_busy_and_off() {
    let mut h = H::new(Settings::default());
    assert_eq!(h.ev(Event::Settings(focumon_on())), vec![Effect::Listen]);
    h.ev(Event::ListenerBusy);
    assert!(
        h.sys(SystemEvent::WorkerBack(WorkerId::Listener))
            .is_empty(),
        "busy stays off silently"
    );
    h.ev(Event::FocumonStatus(status(Phase::Focus, false, 5, None)));
    let out = h.ev(Event::Settings(Settings::default()));
    assert!(out.contains(&Effect::StopListening) && out.contains(&Effect::FocumonLive(false)));
    assert_eq!(H::focumon(&out), Some(None));
    assert!(h.timers.is_empty());
    // Off: a status is dropped.
    assert!(
        h.ev(Event::FocumonStatus(status(Phase::Focus, false, 5, None)))
            .is_empty()
    );
    // Off and on tries again.
    assert_eq!(h.ev(Event::Settings(focumon_on())), vec![Effect::Listen]);
    assert_eq!(
        h.sys(SystemEvent::WorkerBack(WorkerId::Listener)),
        vec![Effect::Listen]
    );
}

#[test]
fn tlb_023_clock_gone_and_stale() {
    let mut h = H::new(focumon_on());
    h.t = 10_000;
    let out = h.ev(Event::FocumonStatus(status(Phase::Break, true, 180, None)));
    assert!(out.contains(&Effect::FocumonLive(true)));
    let v = H::focumon(&out).unwrap().unwrap();
    assert_eq!(
        (v.clock.as_deref(), v.orange, v.letter),
        (Some("3:00"), true, Some('B'))
    );
    // 2:00 → 3:00 upward in a minute, one wake-up a second.
    let mut h = H::new(focumon_on());
    h.t = 5_000;
    h.ev(Event::FocumonStatus(status(Phase::Focus, false, 120, None)));
    assert_eq!(h.clock().as_deref(), Some("2:00"));
    let mut wakes = 0;
    let mut last = h.clock();
    while h.t < 65_000 {
        let next = h.timers[&TimerKey::FocumonSecond];
        h.to(next);
        wakes += 1;
        assert_ne!(h.clock(), last, "each wake-up changes the second");
        last = h.clock();
    }
    assert_eq!(wakes, 60);
    assert_eq!(h.clock().as_deref(), Some("3:00"));
    // Gone clears it.
    let out = h.ev(Event::FocumonStatus(None));
    assert_eq!(H::focumon(&out), Some(None));
    assert!(!h.timers.contains_key(&TimerKey::FocumonSecond));
    // 151 s without a status: stale.
    h.ev(Event::FocumonStatus(status(Phase::Idle, false, 0, None)));
    assert_eq!(h.clock(), None, "idle has no clock");
    assert!(!h.timers.contains_key(&TimerKey::FocumonSecond));
    let t = h.t;
    h.to(t + 149_000);
    assert!(h.st.view.is_some());
    h.to(t + 151_000);
    assert!(h.st.view.is_none());
}

#[test]
fn tlb_023_count_up_of_an_hour_one_second_after_start() {
    let mut h = H::new(focumon_on());
    h.t = 1_000;
    h.ev(Event::FocumonStatus(status(
        Phase::Focus,
        false,
        3600,
        None,
    )));
    assert_eq!(h.clock().as_deref(), Some("1:00:00"));
    h.to(2_000);
    assert_eq!(h.clock().as_deref(), Some("1:00:01"));
    // A count-down never goes below 0 and stops waking.
    h.ev(Event::FocumonStatus(status(Phase::Focus, true, 1, None)));
    h.to(5_000);
    assert_eq!(h.clock().as_deref(), Some("0:00"));
    assert!(!h.timers.contains_key(&TimerKey::FocumonSecond));
}

#[test]
fn focumon_picture_and_chip() {
    const A: &str = "https://www.focumon.com/assets/focumon/mini/a.png";
    const B: &str = "https://www.focumon.com/assets/focumon/mini/b.png";
    let mut h = H::new(focumon_on());
    let out = h.ev(Event::FocumonStatus(status(
        Phase::Focus,
        false,
        1,
        Some(A),
    )));
    let get = H::gets(&out)[0];
    // Same address: no second request.
    assert!(
        H::gets(&h.ev(Event::FocumonStatus(status(
            Phase::Focus,
            false,
            2,
            Some(A)
        ))))
        .is_empty()
    );
    // A new address cancels the running one.
    let out = h.ev(Event::FocumonStatus(status(
        Phase::Focus,
        false,
        3,
        Some(B),
    )));
    assert_eq!(h.cancelled, vec![get]);
    let get = H::gets(&out)[0];
    let out = h.ev(Event::PictureFetched(get, vec![1, 2]));
    let Effect::DecodePicture(dec, _) = out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(
        h.st.view.as_ref().unwrap().letter,
        Some('B'),
        "letter until the picture is there"
    );
    h.ev(Event::PictureDone(dec, 77));
    let v = h.st.view.clone().unwrap();
    assert_eq!((v.picture, v.letter), (Some(77), None));
    // Failure keeps the letter.
    let out = h.ev(Event::FocumonStatus(status(
        Phase::Focus,
        false,
        3,
        Some(A),
    )));
    h.ev(Event::PictureFailed(H::gets(&out)[0]));
    assert_eq!(h.st.view.as_ref().unwrap().letter, Some('B'));
    // Chip.
    let out = h.ev(Event::FocumonChip);
    assert_eq!(out[0], Effect::CloseNotch { stay_closed: false });
    let Effect::Open(op, ref url) = out[1] else {
        panic!()
    };
    assert_eq!(url, FOCUMON_APP);
    assert_eq!(
        h.ev(Event::OpenFailed(op)),
        vec![Effect::ToolLine("Can't open Focumon")]
    );
}

#[test]
fn clock_texts() {
    assert_eq!(clock_text(24 * 60 + 13), "24:13");
    assert_eq!(clock_text(3723), "1:02:03");
    assert_eq!(clock_text(0), "0:00");
}

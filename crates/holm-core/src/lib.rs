//! `holm-core`: the top message types, the one scheduler and the dispatch of `docs/design/events-and-effects.md`.

pub mod account;
pub mod ai;
pub mod beam;
pub mod calls;
pub mod chat;
pub mod common;
pub mod data;
pub mod facts;
pub mod friends;
pub mod hub;
pub mod look;
pub mod media;
pub mod notify;
pub mod outside;
pub mod overlay;
pub mod relay;
pub mod scheduler;
pub mod system;
pub mod tools;
pub mod update;

#[cfg(test)]
mod tests;

use common::{Answer, Ctx, EndReason, Input, Log, Now, Ops, Out, Seed, SystemEffect, SystemEvent};
use facts::{AreaId, Fact};
use holm_base::msg::{Mono, OpId, WorkerId};
use scheduler::Scheduler;
use std::collections::{BTreeMap, VecDeque};

/// Deepest level of facts (A.4, *proposal*).
pub const FACT_DEPTH: u8 = 8;

enum RootIn<'a> {
    System(&'a SystemEvent),
    Fact(&'a Fact),
    Own(Event),
    Timer(TimerKey),
}

macro_rules! areas {
    ($($v:ident $m:ident),* $(,)?) => {
        /// Events into the core: one variant per area, plus `Timer`.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Event {
            System(SystemEvent),
            Timer(TimerKey),
            $($v($m::Event),)*
        }

        /// Effects out of the core, in the order they must be carried out.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Effect {
            System(SystemEffect),
            $($v($m::Effect),)*
        }

        /// One variant per area, so each area names its own timers.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum TimerKey {
            System(system::TimerKey),
            $($v($m::TimerKey),)*
        }

        impl Event {
            pub fn answer(&self) -> Option<Answer> {
                match self {
                    Event::System(s) => s.answer(),
                    Event::Timer(_) => None,
                    $(Event::$v(e) => e.answer(),)*
                }
            }
            /// The effect that releases what a dropped event owns (rule 4).
            pub fn discard(&self) -> Option<Effect> {
                match self {
                    Event::System(_) | Event::Timer(_) => None,
                    $(Event::$v(e) => e.discard().map(Effect::$v),)*
                }
            }
        }

        impl Effect {
            pub fn starts(&self) -> Option<OpId> {
                match self {
                    Effect::System(s) => s.starts(),
                    $(Effect::$v(e) => e.starts(),)*
                }
            }
        }

        impl TimerKey {
            fn area(&self) -> AreaId {
                match self {
                    TimerKey::System(_) => AreaId::System,
                    $(TimerKey::$v(_) => AreaId::$v,)*
                }
            }
        }

        #[derive(Default)]
        struct Areas {
            system: system::State,
            $($m: $m::State,)*
        }

        impl Core {
            fn run(&mut self, area: AreaId, input: RootIn<'_>, now: Now, seed: Seed, out: &mut Vec<Effect>) -> Vec<Fact> {
                match area {
                    AreaId::System => {
                        let mut ctx = Ctx::new(area, now, seed, &mut self.ops);
                        let i = match input {
                            RootIn::System(s) => Input::System(s),
                            RootIn::Fact(f) => Input::Fact(f),
                            RootIn::Timer(TimerKey::System(k)) => Input::Timer(k),
                            _ => unreachable!("not an input of System"),
                        };
                        self.areas.system.handle(&mut ctx, i);
                        let (effects, timers, facts) = ctx.into_parts();
                        for e in effects {
                            out.push(match e {
                                Out::Own(x) => match x {},
                                Out::System(s) => Effect::System(s),
                            });
                        }
                        for (k, d) in timers {
                            self.set_timer(TimerKey::System(k), d);
                        }
                        facts
                    }
                    $(AreaId::$v => {
                        let mut ctx = Ctx::new(area, now, seed, &mut self.ops);
                        let i = match input {
                            RootIn::System(s) => Input::System(s),
                            RootIn::Fact(f) => Input::Fact(f),
                            RootIn::Own(Event::$v(e)) => Input::Own(e),
                            RootIn::Timer(TimerKey::$v(k)) => Input::Timer(k),
                            _ => unreachable!("input of another area"),
                        };
                        self.areas.$m.handle(&mut ctx, i);
                        let (effects, timers, facts) = ctx.into_parts();
                        for e in effects {
                            out.push(match e {
                                Out::Own(x) => Effect::$v(x),
                                Out::System(s) => Effect::System(s),
                            });
                        }
                        for (k, d) in timers {
                            self.set_timer(TimerKey::$v(k), d);
                        }
                        facts
                    })*
                }
            }
        }
    };
}

areas!(
    Overlay overlay, Look look, Media media, Notify notify, Tools tools, Outside outside, Ai ai, Hub hub,
    Data data, Relay relay, Friends friends, Chat chat, Beam beam, Calls calls, Account account, Update update,
);

impl Event {
    fn area(&self) -> Option<AreaId> {
        match self {
            Event::System(_) => None,
            Event::Timer(k) => Some(k.area()),
            Event::Overlay(_) => Some(AreaId::Overlay),
            Event::Look(_) => Some(AreaId::Look),
            Event::Media(_) => Some(AreaId::Media),
            Event::Notify(_) => Some(AreaId::Notify),
            Event::Tools(_) => Some(AreaId::Tools),
            Event::Outside(_) => Some(AreaId::Outside),
            Event::Ai(_) => Some(AreaId::Ai),
            Event::Hub(_) => Some(AreaId::Hub),
            Event::Data(_) => Some(AreaId::Data),
            Event::Relay(_) => Some(AreaId::Relay),
            Event::Friends(_) => Some(AreaId::Friends),
            Event::Chat(_) => Some(AreaId::Chat),
            Event::Beam(_) => Some(AreaId::Beam),
            Event::Calls(_) => Some(AreaId::Calls),
            Event::Account(_) => Some(AreaId::Account),
            Event::Update(_) => Some(AreaId::Update),
        }
    }
}

/// The core: all state on the main thread (*State*).
pub struct Core {
    ops: Ops,
    sched: Scheduler<TimerKey>,
    areas: Areas,
    late: u64,
    ended: bool,
}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

impl Core {
    /// The `Locale`, `System` and `notch_keyboard` arguments come with `holm-platform` and `holm-view` (findings).
    pub fn new() -> Self {
        Self {
            ops: Ops::default(),
            sched: Scheduler::default(),
            areas: Areas::default(),
            late: 0,
            ended: false,
        }
    }

    pub fn late_answers(&self) -> u64 {
        self.late
    }
    pub fn live_ops(&self) -> usize {
        self.ops.len()
    }
    pub fn timers(&self) -> &Scheduler<TimerKey> {
        &self.sched
    }
    /// B.1: when the main loop must wake at the latest; none sleeps without a limit.
    pub fn wake(&self, now: Now) -> Option<Mono> {
        self.sched.wake(now)
    }
    /// B.3: the keys due, by `at`, then by key. Call `handle(Event::Timer(key))` for each.
    pub fn take_due(&mut self, now: Now) -> Vec<TimerKey> {
        self.sched.take_due(now)
    }

    fn set_timer(&mut self, key: TimerKey, due: Option<scheduler::Due>) {
        match due {
            Some(d) => self.sched.arm(key, d),
            None => self.sched.disarm(&key),
        }
    }

    /// Part A: one call of the core. Never waits, never fails.
    pub fn handle(&mut self, event: Event, now: Now, seed: Seed) -> Vec<Effect> {
        let dropped = |e: &Event| e.discard().into_iter().collect();
        if self.ended {
            return dropped(&event);
        }
        if let Some(Answer { op, last }) = event.answer() {
            if self.ops.area(op).is_none() {
                self.late += 1;
                return dropped(&event);
            }
            if last {
                self.ops.forget(op);
            }
        }
        if let Event::Timer(k) = &event
            && !self.sched.fire(k)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut facts: VecDeque<(Fact, u8)> = VecDeque::new();
        let push = |facts: &mut VecDeque<(Fact, u8)>, new: Vec<Fact>, level: u8| {
            facts.extend(new.into_iter().map(|f| (f, level)));
        };
        let ending = match &event {
            Event::System(SystemEvent::Ending { reason }) => Some(*reason),
            _ => None,
        };
        match event {
            Event::System(SystemEvent::WorkerDied { worker, ops }) => {
                let mut mine = self.split(ops);
                for a in AreaId::ALL {
                    let ev = SystemEvent::WorkerDied {
                        worker,
                        ops: mine.remove(&a).unwrap_or_default(),
                    };
                    let f = self.run(a, RootIn::System(&ev), now, seed, &mut out);
                    push(&mut facts, f, 1);
                }
            }
            Event::System(s) => {
                let data_first = matches!(
                    s,
                    SystemEvent::Started
                        | SystemEvent::Ending { .. }
                        | SystemEvent::WorkerBack(WorkerId::Disk)
                );
                let order: Vec<AreaId> = if data_first {
                    AreaId::data_first().collect()
                } else {
                    AreaId::ALL.to_vec()
                };
                for a in order {
                    let f = self.run(a, RootIn::System(&s), now, seed, &mut out);
                    push(&mut facts, f, 1);
                }
            }
            Event::Timer(k) => {
                let f = self.run(k.area(), RootIn::Timer(k), now, seed, &mut out);
                push(&mut facts, f, 1);
            }
            e => {
                let a = e.area().expect("an area event");
                let f = self.run(a, RootIn::Own(e), now, seed, &mut out);
                push(&mut facts, f, 1);
            }
        }
        if !self.facts(&mut facts, now, seed, &mut out) {
            return out;
        }
        // A.5: settle once; its facts are handled, settle does not run again.
        let mut ctx = Ctx::new(AreaId::Overlay, now, seed, &mut self.ops);
        self.areas.overlay.settle(&mut ctx);
        let (effects, timers, f) = ctx.into_parts();
        for e in effects {
            out.push(match e {
                Out::Own(x) => Effect::Overlay(x),
                Out::System(s) => Effect::System(s),
            });
        }
        for (k, d) in timers {
            self.set_timer(TimerKey::Overlay(k), d);
        }
        push(&mut facts, f, 1);
        if !self.facts(&mut facts, now, seed, &mut out) {
            return out;
        }
        if let Some(reason) = ending {
            self.end(reason, &mut out);
        }
        out
    }

    /// Removes the live ones of `ops` and groups them by area; dead or cancelled numbers are left out (E.2).
    fn split(&mut self, ops: Vec<OpId>) -> BTreeMap<AreaId, Vec<OpId>> {
        let mut mine: BTreeMap<AreaId, Vec<OpId>> = BTreeMap::new();
        for op in ops {
            if let Some(a) = self.ops.forget(op) {
                mine.entry(a).or_default().push(op);
            }
        }
        mine
    }

    /// A.4: hand each fact to its hearers, first in, first out. False when the depth limit cut the call.
    fn facts(
        &mut self,
        facts: &mut VecDeque<(Fact, u8)>,
        now: Now,
        seed: Seed,
        out: &mut Vec<Effect>,
    ) -> bool {
        while let Some((fact, level)) = facts.pop_front() {
            if level > FACT_DEPTH {
                if cfg!(debug_assertions) {
                    panic!("fact depth over {FACT_DEPTH}: {fact:?}");
                }
                facts.clear();
                out.push(Effect::System(SystemEffect::Log(Log::Error {
                    area: "core",
                    cause: "fact-depth",
                })));
                return false;
            }
            for a in fact.hearers() {
                let f = self.run(*a, RootIn::Fact(&fact), now, seed, out);
                facts.extend(f.into_iter().map(|f| (f, level + 1)));
            }
        }
        true
    }

    /// F.2: the closing effects after every area spoke.
    fn end(&mut self, reason: EndReason, out: &mut Vec<Effect>) {
        self.ended = true;
        self.ops.clear();
        self.sched.disarm_all();
        out.push(Effect::System(SystemEffect::Log(Log::Diag {
            area: "core",
            what: "late-answers",
            number: self.late,
        })));
        if reason != EndReason::LockLost {
            out.push(Effect::Data(data::Effect::Flush));
        }
        let code = u8::from(reason == EndReason::NoWindow);
        out.push(Effect::System(SystemEffect::Exit { code }));
    }

    /// Test and program use: take a number for an operation that an area would start.
    #[doc(hidden)]
    pub fn start_op(&mut self, area: AreaId) -> OpId {
        self.ops.next(area)
    }
}

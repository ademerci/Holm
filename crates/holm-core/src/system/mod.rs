//! Area `System`: restarts dead workers after the pauses of part E, step 3.

use crate::common::{Answer, Ctx, Input, Mono, OpId, SystemEffect, SystemEvent, WorkerId};
use crate::scheduler::Due;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Restart(WorkerId),
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {}
    }
    pub fn discard(&self) -> Option<Effect> {
        match *self {}
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {}
    }
}

/// Pauses before a restart, by number of earlier deaths (*proposal*).
pub const PAUSES_S: [u64; 7] = [0, 2, 4, 8, 16, 32, 60];
/// Time without a death that resets the count.
pub const RESET_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Default)]
pub struct State {
    deaths: BTreeMap<WorkerId, (usize, Mono)>,
}

impl State {
    pub fn handle(&mut self, ctx: &mut Ctx<Effect, TimerKey>, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::System(SystemEvent::WorkerDied { worker, .. })
                if !matches!(worker, WorkerId::Job | WorkerId::Session) =>
            {
                let now = ctx.now.mono;
                let e = self.deaths.entry(*worker).or_insert((0, now));
                if e.0 > 0 && now.0.saturating_sub(e.1.0) >= RESET_MS {
                    e.0 = 0;
                }
                let pause = PAUSES_S[e.0.min(PAUSES_S.len() - 1)] * 1000;
                *e = (e.0 + 1, now);
                if pause == 0 {
                    ctx.system(SystemEffect::RestartWorker(*worker));
                } else {
                    // A once-only background step: a tenth of the delay (C.9).
                    ctx.arm(
                        TimerKey::Restart(*worker),
                        Due::mono(Mono(now.0 + pause), pause / 10),
                    );
                }
            }
            Input::Timer(TimerKey::Restart(w)) => ctx.system(SystemEffect::RestartWorker(w)),
            #[cfg(test)]
            Input::Fact(crate::facts::Fact::Echo) => ctx.raise(crate::facts::Fact::Echo),
            _ => {}
        }
    }
}

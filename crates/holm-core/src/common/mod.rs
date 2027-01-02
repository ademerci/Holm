//! Messages every area may name: `SystemEvent`, `SystemEffect`, `EndReason`, the operations and the call context.

use crate::facts::{AreaId, Fact};
use crate::scheduler::Due;
pub use holm_base::msg::{Mono, Now, OpId, Seed, Wall, WorkerId};
use std::collections::BTreeMap;

/// Which operation an event answers, and whether it is the final answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub op: OpId,
    pub last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Quit,
    Restart,
    Update,
    SessionEnd,
    LockLost,
    NoWindow,
}

/// Answer to `RetryClaim` (`first-start.md` P1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    Owner,
    Alone,
    Unsure,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    /// First event of a run. Its fields belong to `first-start.md`, `storage.md`, `look.md`, `update.md`.
    Started,
    ClaimResult(OpId, Claim),
    Suspending,
    Resumed {
        slept: bool,
    },
    ClockChanged,
    WorkerDied {
        worker: WorkerId,
        ops: Vec<OpId>,
    },
    WorkerBack(WorkerId),
    Ending {
        reason: EndReason,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Log {
    Error {
        area: &'static str,
        cause: &'static str,
    },
    Diag {
        area: &'static str,
        what: &'static str,
        number: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemEffect {
    Cancel(OpId),
    Log(Log),
    RestartWorker(WorkerId),
    RetryClaim(OpId),
    RequestEnd(EndReason),
    Exit { code: u8 },
}

impl SystemEvent {
    pub fn answer(&self) -> Option<Answer> {
        match *self {
            SystemEvent::ClaimResult(op, _) => Some(Answer { op, last: true }),
            _ => None,
        }
    }
}

impl SystemEffect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {
            SystemEffect::RetryClaim(op) => Some(op),
            _ => None,
        }
    }
}

/// The live operations: one map `OpId` → area (part D).
#[derive(Debug)]
pub struct Ops {
    next: u64,
    live: BTreeMap<OpId, AreaId>,
}

impl Default for Ops {
    fn default() -> Self {
        Self {
            next: 1,
            live: BTreeMap::new(),
        }
    }
}

impl Ops {
    pub fn next(&mut self, area: AreaId) -> OpId {
        let op = OpId(self.next);
        self.next += 1;
        self.live.insert(op, area);
        op
    }
    pub fn area(&self, op: OpId) -> Option<AreaId> {
        self.live.get(&op).copied()
    }
    pub fn forget(&mut self, op: OpId) -> Option<AreaId> {
        self.live.remove(&op)
    }
    pub fn clear(&mut self) {
        self.live.clear();
    }
    pub fn len(&self) -> usize {
        self.live.len()
    }
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }
}

/// One input of an area's handler.
pub enum Input<'a, E, K> {
    Own(E),
    System(&'a SystemEvent),
    Timer(K),
    Fact(&'a Fact),
}

/// What an area returns: its own effects or system ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out<E> {
    Own(E),
    System(SystemEffect),
}

/// The context of one area call (part A).
pub struct Ctx<'a, E, K> {
    pub area: AreaId,
    pub now: Now,
    pub seed: Seed,
    ops: &'a mut Ops,
    effects: Vec<Out<E>>,
    timers: Vec<(K, Option<Due>)>,
    facts: Vec<Fact>,
}

impl<'a, E, K> Ctx<'a, E, K> {
    pub fn new(area: AreaId, now: Now, seed: Seed, ops: &'a mut Ops) -> Self {
        Self {
            area,
            now,
            seed,
            ops,
            effects: Vec::new(),
            timers: Vec::new(),
            facts: Vec::new(),
        }
    }
    pub fn next_op(&mut self) -> OpId {
        self.ops.next(self.area)
    }
    /// Removes the entry and sends `Cancel` (D.4).
    pub fn cancel(&mut self, op: OpId) {
        if self.ops.forget(op).is_some() {
            self.effects.push(Out::System(SystemEffect::Cancel(op)));
        }
    }
    pub fn forget(&mut self, op: OpId) {
        self.ops.forget(op);
    }
    pub fn arm(&mut self, key: K, due: Due) {
        self.timers.push((key, Some(due)));
    }
    pub fn disarm(&mut self, key: K) {
        self.timers.push((key, None));
    }
    pub fn emit(&mut self, e: E) {
        self.effects.push(Out::Own(e));
    }
    pub fn system(&mut self, e: SystemEffect) {
        self.effects.push(Out::System(e));
    }
    pub fn raise(&mut self, f: Fact) {
        self.facts.push(f);
    }
    /// What the call made: effects, timer changes (none = disarm) and facts.
    #[allow(clippy::type_complexity)]
    pub fn into_parts(self) -> (Vec<Out<E>>, Vec<(K, Option<Due>)>, Vec<Fact>) {
        (self.effects, self.timers, self.facts)
    }
}

/// The answer of `Silence::decide` (`notch-cards.md` step 15.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Show,
    ShowNoSound,
    DropCounted,
    DropUncounted,
    Wait,
    Decline,
    RunOutUnseen,
}

/// Why a pop-out or card was refused (`notch-cards.md` *Types*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    Silenced(Verdict),
}

/// Who sent a pop-out (`notch-cards.md` *Inputs*): the messenger key's name and the title.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sender {
    pub app: Option<String>,
    pub title: String,
}

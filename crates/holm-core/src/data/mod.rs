//! Area `data`: the core's half of `first-start.md` (the permit copy, the quiet time, the backup and its retries,
//! the late claim, the wake answer and the end of a run). The disk thread's half is `holm_data::first`.

use crate::common::{
    Answer, Claim, Ctx, EndReason, Input, Log, Mono, OpId, SystemEffect, SystemEvent, WorkerId,
};
use crate::facts::Fact;
use crate::scheduler::Due;
pub use holm_data::first::{BackupCause, PermitState, StartKind};

/// Quiet time and earliest end: 6 s from the start time (*Limits*).
pub const QUIET_MS: u64 = 6_000;
/// Backup and lock retries: 10 minutes (*Limits*).
pub const RETRY_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The first-start fields of `System::Started` (kind, permit, claim, newest backup); see the findings.
    Began {
        kind: StartKind,
        permit: PermitState,
        /// The claim was `Unsure(NoFolder | LockFailed)`: `LockRetry` is armed.
        retry_claim: bool,
        newest_backup: Option<String>,
    },
    /// `Data::Woken`: a second start set the wake event or connected to the socket.
    Woken,
    KindDecided(StartKind),
    PermitChanged(PermitState),
    BackupDone(OpId, String),
    BackupFailed(OpId, BackupCause),
    /// `moved`: (send-queue item id, new path).
    TidyDone(OpId, Vec<(String, String)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// `Disk::Flush` of `storage.md`: try every pending save once, then answer `Flushed`.
    Flush,
    Backup(OpId),
    OpenPermit,
    FirstTidy(OpId),
    Rejoin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    QuietOver,
    BackupRetry,
    LockRetry,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {
            Event::BackupDone(op, _) | Event::BackupFailed(op, _) | Event::TidyDone(op, _) => {
                Some(Answer { op, last: true })
            }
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
            Effect::Backup(op) | Effect::FirstTidy(op) => Some(op),
            _ => None,
        }
    }
}

/// The `first.*` message the Data view shows (once per cause; the line on General stays until the cause is gone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    BackupFailed(BackupCause),
}

#[derive(Debug)]
pub struct State {
    pub kind: StartKind,
    pub permit: PermitState,
    began: bool,
    quiet_over: bool,
    backup: Option<OpId>,
    tidy: Option<OpId>,
    /// The disk thread died and no `PermitChanged` came since (P2, step 13).
    died: bool,
    pub notice: Option<Notice>,
    pub newest_backup: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            kind: StartKind::Unknown,
            permit: PermitState::Quiet,
            began: false,
            quiet_over: false,
            backup: None,
            tidy: None,
            died: false,
            notice: None,
            newest_backup: None,
        }
    }
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

impl State {
    pub fn handle(&mut self, ctx: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.own(ctx, e),
            Input::Timer(TimerKey::QuietOver) => {
                self.quiet_over = true;
                self.step4(ctx);
            }
            Input::Timer(TimerKey::BackupRetry) => {
                if self.permit == PermitState::BackingUp && self.backup.is_none() {
                    self.send_backup(ctx);
                }
            }
            Input::Timer(TimerKey::LockRetry) => {
                let op = ctx.next_op();
                ctx.system(SystemEffect::RetryClaim(op));
            }
            Input::System(s) => self.system(ctx, s),
            Input::Fact(_) => {}
        }
    }

    fn own(&mut self, ctx: &mut C, e: Event) {
        match e {
            Event::Began {
                kind,
                permit,
                retry_claim,
                newest_backup,
            } => {
                self.began = true;
                self.kind = kind;
                self.permit = permit;
                self.newest_backup = newest_backup;
                self.quiet_over = ctx.now.mono.0 >= QUIET_MS;
                if !self.quiet_over {
                    ctx.arm(TimerKey::QuietOver, Due::mono(Mono(QUIET_MS), 0));
                }
                if retry_claim {
                    self.arm_lock_retry(ctx);
                }
                if permit == PermitState::Open {
                    self.opened(ctx);
                }
            }
            Event::Woken => ctx.raise(Fact::OpenSettings),
            Event::KindDecided(k) => {
                self.kind = k;
                if self.quiet_over {
                    self.step4(ctx);
                }
            }
            Event::PermitChanged(p) => {
                self.died = false;
                let was = self.permit;
                self.permit = p;
                ctx.system(SystemEffect::Log(Log::Diag {
                    area: "first",
                    what: "permit",
                    number: p as u64,
                }));
                if p == PermitState::Open && was != PermitState::Open {
                    self.opened(ctx);
                }
            }
            Event::BackupDone(op, name) => {
                if self.backup == Some(op) {
                    self.backup = None;
                    ctx.disarm(TimerKey::BackupRetry);
                    self.notice = None;
                    self.newest_backup = Some(name);
                    ctx.emit(Effect::OpenPermit);
                }
            }
            Event::BackupFailed(op, cause) => {
                if self.backup == Some(op) {
                    self.backup = None;
                    self.notice = Some(Notice::BackupFailed(cause));
                    ctx.system(SystemEffect::Log(Log::Error {
                        area: "first",
                        cause: "backup-failed",
                    }));
                    let at = ctx.now.mono.0 + RETRY_MS;
                    ctx.arm(TimerKey::BackupRetry, Due::mono(Mono(at), RETRY_MS / 10));
                }
            }
            Event::TidyDone(op, moved) => {
                if self.tidy == Some(op) {
                    self.tidy = None;
                    ctx.raise(Fact::TidyDone(moved));
                }
            }
        }
    }

    fn system(&mut self, ctx: &mut C, s: &SystemEvent) {
        match s {
            SystemEvent::ClaimResult(_, Claim::Owner | Claim::Alone) => {
                ctx.disarm(TimerKey::LockRetry);
                ctx.emit(Effect::Rejoin);
            }
            SystemEvent::ClaimResult(_, Claim::Unsure) => self.arm_lock_retry(ctx),
            SystemEvent::WorkerDied {
                worker: WorkerId::Disk,
                ..
            } => {
                // The core already removed the dead worker's operations (E.2).
                self.backup = None;
                self.tidy = None;
                ctx.disarm(TimerKey::BackupRetry);
                if self.permit != PermitState::Never {
                    self.permit = PermitState::Quiet;
                }
                self.died = true;
            }
            SystemEvent::WorkerBack(WorkerId::Disk) => ctx.emit(Effect::Rejoin),
            SystemEvent::Ending { reason } => self.ending(ctx, *reason),
            _ => {}
        }
    }

    /// P2, step 4 (also at `KindDecided` once the quiet time passed).
    fn step4(&mut self, ctx: &mut C) {
        if !self.began || self.permit != PermitState::Quiet {
            return;
        }
        match self.kind {
            StartKind::New | StartKind::NewVersion => ctx.emit(Effect::OpenPermit),
            StartKind::TakeOver => {
                self.permit = PermitState::BackingUp;
                self.send_backup(ctx);
            }
            // `Same` opens from the disk thread unasked; `Unknown` waits for `KindDecided`.
            StartKind::Same | StartKind::Unknown => {}
        }
    }

    fn send_backup(&mut self, ctx: &mut C) {
        let op = ctx.next_op();
        self.backup = Some(op);
        ctx.emit(Effect::Backup(op));
    }

    fn arm_lock_retry(&mut self, ctx: &mut C) {
        let at = ctx.now.mono.0 + RETRY_MS;
        ctx.arm(TimerKey::LockRetry, Due::mono(Mono(at), RETRY_MS / 10));
    }

    /// P2, step 9: every area starts; the file tidying runs once per `Open`.
    fn opened(&mut self, ctx: &mut C) {
        ctx.raise(Fact::PermitOpen);
        let op = ctx.next_op();
        self.tidy = Some(op);
        ctx.emit(Effect::FirstTidy(op));
    }

    /// P3, step 2 and P2, step 13 at `Ending`; the pending saves follow from `Core::end` (`Flush`).
    fn ending(&mut self, ctx: &mut C, reason: EndReason) {
        if reason == EndReason::LockLost {
            return;
        }
        if self.died {
            ctx.emit(Effect::Rejoin);
            if self.kind == StartKind::TakeOver {
                let op = ctx.next_op();
                ctx.emit(Effect::Backup(op));
            }
            if self.kind != StartKind::Same && self.quiet_over {
                ctx.emit(Effect::OpenPermit);
            }
        } else if self.permit == PermitState::BackingUp && reason != EndReason::SessionEnd {
            let op = ctx.next_op();
            ctx.emit(Effect::Backup(op));
            ctx.emit(Effect::OpenPermit);
        }
    }
}

#[cfg(test)]
mod tests;

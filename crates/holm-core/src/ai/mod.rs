//! Area `ai` (`docs/design/ai-usage.md`): consent, phases and the pass cycle (steps 1 to 4). Logic only; merging the
//! lines and answers into `ToolUsage` and building the views are listed as gaps in `docs/findings-pkg-2-10.md`.
//! Outgoing facts go out as this area's effects until `notch-cards.md` owns them.

use crate::common::{Answer, Ctx, Input, OpId, SystemEvent};
use crate::scheduler::Due;
use holm_base::msg::Mono;
use std::collections::{BTreeMap, BTreeSet};

const START_WAIT: u64 = 8_000;
const PASS: u64 = 60_000;
const QUIET_PASS: u64 = 300_000;
const GATE: u64 = 300_000;
const SLACK: u64 = 5_000;
const CARD_AGAIN: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tool {
    Claude,
    Codex,
    Gemini,
    Antigravity,
    Copilot,
    Pi,
    Cursor,
}

/// The six tools with logs (step 3).
pub const LOG_TOOLS: [Tool; 6] = [
    Tool::Claude,
    Tool::Codex,
    Tool::Gemini,
    Tool::Antigravity,
    Tool::Copilot,
    Tool::Pi,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Vendor {
    Claude,
    Copilot,
    Cursor,
}

pub const VENDORS: [Vendor; 3] = [Vendor::Claude, Vendor::Copilot, Vendor::Cursor];

/// What an unanswered operation is (`pending`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Tools,
    Log(Tool),
    SignIn(Vendor),
    Request(Vendor),
    Desktop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `AiUsage` from `Started`, a retried `Loaded(Settings)` or `SettingsChanged`.
    Switch(bool),
    /// `Loaded(Holm3)`: `Answers["ai-usage"].Yes`, `None` when there is no answer.
    Consent(Option<bool>),
    ToolsFound(OpId, Vec<Tool>),
    LogsRead(OpId, Tool),
    /// `true` when the sign-in gave a token (a request follows).
    SignIn(OpId, Vendor, bool),
    Answer(OpId, Vendor),
    DesktopDone(OpId),
    /// Facts of `notch-cards.md`.
    PageShown(bool),
    Covered(bool),
    CardAllow,
    CardNotNow,
    CardTimedOut,
    CardRefused,
    /// Intents.
    Allow,
    StopHere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    FindTools(OpId),
    ReadLogs(OpId, Tool),
    ReadSignIn(OpId, Vendor),
    Request(OpId, Vendor),
    AskDesktop(OpId),
    /// `Disk::Save(Holm3)` of `Answers["ai-usage"]`; `None` removes it.
    SaveConsent(Option<bool>),
    /// Facts: the consent card and its end.
    Card,
    CardDone,
    /// `SourceChanged(AiRings([]))` and `AiWorking(false)` when the rings go.
    RingsGone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    Pass,
    Card,
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        use Event::*;
        match *self {
            ToolsFound(op, _)
            | LogsRead(op, _)
            | SignIn(op, ..)
            | Answer(op, _)
            | DesktopDone(op) => Some(crate::common::Answer { op, last: true }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        use Effect::*;
        match *self {
            FindTools(op)
            | ReadLogs(op, _)
            | ReadSignIn(op, _)
            | Request(op, _)
            | AskDesktop(op) => Some(op),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Unknown,
    Off,
    Asking,
    Declined,
    Idle,
    Passing,
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

#[derive(Debug, Default)]
pub struct State {
    pub phase: Phase,
    switch: Option<bool>,
    /// `None` until `Loaded(Holm3)`; then the answer.
    consent: Option<Option<bool>>,
    start_at: Mono,
    /// The card was shown or stays away in this run.
    card_done: bool,
    pub present: BTreeSet<Tool>,
    page: bool,
    covered: bool,
    pass: BTreeSet<OpId>,
    pub pending: BTreeMap<OpId, Kind>,
    /// A pass has ended or been cut off.
    pub seen: bool,
    gates: BTreeMap<Vendor, Mono>,
    desktop_next: Mono,
}

impl State {
    pub fn handle(&mut self, c: &mut C, input: Input<'_, Event, TimerKey>) {
        match input {
            Input::Own(e) => self.event(c, e),
            Input::Timer(TimerKey::Pass) => self.pass(c, true),
            Input::Timer(TimerKey::Card) => self.card_due(c),
            Input::System(SystemEvent::Started) => self.start_at = Mono(c.now.mono.0 + START_WAIT),
            Input::System(SystemEvent::Resumed { .. }) => self.pass(c, false),
            Input::System(SystemEvent::WorkerDied { ops, .. }) => {
                for op in ops {
                    self.pending.remove(op);
                    self.pass.remove(op);
                }
                self.maybe_end(c);
            }
            Input::System(_) | Input::Fact(_) => {}
        }
    }

    fn event(&mut self, c: &mut C, e: Event) {
        match e {
            Event::Switch(on) => {
                let was = self.switch.replace(on);
                if was.is_none() {
                    self.first_phase(c);
                } else if was != Some(on) {
                    self.switched(c, on);
                }
            }
            Event::Consent(a) => {
                if self.consent.is_none() {
                    self.consent = Some(a);
                    self.first_phase(c);
                }
            }
            Event::ToolsFound(op, tools) => {
                if self.answered(op).is_some() {
                    self.present = tools.into_iter().collect();
                    if self.phase == Phase::Asking && !self.card_done && !self.present.is_empty() {
                        self.card_done = true;
                        c.emit(Effect::Card);
                    }
                    self.maybe_end(c);
                }
            }
            Event::SignIn(op, v, token) => {
                if self.answered(op).is_some() {
                    if token && matches!(self.phase, Phase::Idle | Phase::Passing) {
                        self.start(c, Kind::Request(v));
                    }
                    self.maybe_end(c);
                }
            }
            Event::LogsRead(op, _) | Event::Answer(op, _) | Event::DesktopDone(op) => {
                if self.answered(op).is_some() {
                    self.maybe_end(c);
                }
            }
            Event::PageShown(shown) => {
                self.page = shown;
                if shown {
                    self.pass(c, false);
                }
            }
            Event::Covered(covered) => self.covered = covered,
            Event::Allow | Event::CardAllow => {
                if matches!(self.phase, Phase::Asking | Phase::Declined) {
                    self.consent = Some(Some(true));
                    c.emit(Effect::SaveConsent(Some(true)));
                    c.emit(Effect::CardDone);
                    c.disarm(TimerKey::Card);
                    self.phase = Phase::Idle;
                    self.pass(c, false);
                }
            }
            Event::CardNotNow => {
                if self.phase == Phase::Asking {
                    self.consent = Some(Some(false));
                    c.emit(Effect::SaveConsent(Some(false)));
                    self.phase = Phase::Declined;
                }
            }
            Event::CardTimedOut => {}
            Event::CardRefused => {
                if self.phase == Phase::Asking {
                    self.card_done = false;
                    c.arm(
                        TimerKey::Card,
                        Due::mono(Mono(c.now.mono.0 + CARD_AGAIN), 0),
                    );
                }
            }
            Event::StopHere => {
                if matches!(self.phase, Phase::Idle | Phase::Passing) {
                    self.stop_all(c);
                    self.consent = Some(None);
                    c.emit(Effect::SaveConsent(None));
                    self.present.clear();
                    self.seen = false;
                    // The card stays away in this run (step 4).
                    self.card_done = true;
                    self.phase = Phase::Asking;
                }
            }
        }
    }

    /// Removes an answered operation; `None` when it was not this area's (dropped).
    fn answered(&mut self, op: OpId) -> Option<Kind> {
        self.pass.remove(&op);
        self.pending.remove(&op)
    }

    fn first_phase(&mut self, c: &mut C) {
        let (Some(on), Some(answer)) = (self.switch, self.consent) else {
            return;
        };
        let at = Due::mono(Mono(self.start_at.0.max(c.now.mono.0)), 0);
        self.phase = match (on, answer) {
            (false, _) => Phase::Off,
            (true, None) => {
                c.arm(TimerKey::Card, at);
                Phase::Asking
            }
            (true, Some(false)) => Phase::Declined,
            (true, Some(true)) => {
                c.arm(TimerKey::Pass, at);
                Phase::Idle
            }
        };
    }

    fn switched(&mut self, c: &mut C, on: bool) {
        if self.phase == Phase::Unknown {
            return self.first_phase(c);
        }
        if !on {
            self.stop_all(c);
            c.emit(Effect::CardDone);
            self.phase = Phase::Off;
            return;
        }
        match self.consent.flatten() {
            Some(true) => {
                self.phase = Phase::Idle;
                self.pass(c, false);
            }
            Some(false) => self.phase = Phase::Declined,
            // The page asks; the card comes at the next start.
            None => {
                self.card_done = true;
                self.phase = Phase::Asking;
            }
        }
    }

    /// Cancels every pending operation, disarms both timers and takes the rings away.
    fn stop_all(&mut self, c: &mut C) {
        for op in std::mem::take(&mut self.pending).into_keys() {
            c.cancel(op);
        }
        self.pass.clear();
        c.disarm(TimerKey::Pass);
        c.disarm(TimerKey::Card);
        c.emit(Effect::RingsGone);
    }

    fn card_due(&mut self, c: &mut C) {
        if self.phase == Phase::Asking && !self.card_done {
            self.start(c, Kind::Tools);
        }
    }

    fn passed(&self, c: &C, at: Mono) -> bool {
        at.0 <= c.now.mono.0 + SLACK
    }

    fn start(&mut self, c: &mut C, kind: Kind) {
        if self.pending.values().any(|k| *k == kind) {
            return;
        }
        let op = c.next_op();
        self.pending.insert(op, kind);
        if self.phase == Phase::Passing {
            self.pass.insert(op);
        }
        c.emit(match kind {
            Kind::Tools => Effect::FindTools(op),
            Kind::Log(t) => Effect::ReadLogs(op, t),
            Kind::SignIn(v) => Effect::ReadSignIn(op, v),
            Kind::Request(v) => Effect::Request(op, v),
            Kind::Desktop => Effect::AskDesktop(op),
        });
    }

    /// Step 3. `timer`: the trigger is `Ai(Pass)`, which also cuts off a running pass.
    fn pass(&mut self, c: &mut C, timer: bool) {
        if timer && self.phase == Phase::Passing {
            self.end(c);
        }
        if self.phase != Phase::Idle {
            return;
        }
        if self.covered {
            c.arm(
                TimerKey::Pass,
                Due::mono(Mono(c.now.mono.0 + self.period()), SLACK),
            );
            return;
        }
        self.phase = Phase::Passing;
        self.start(c, Kind::Tools);
        for t in LOG_TOOLS {
            self.start(c, Kind::Log(t));
        }
        for v in VENDORS {
            let next = self.gates.get(&v).copied().unwrap_or(Mono(0));
            if self.passed(c, next) && !self.pending.values().any(|k| *k == Kind::SignIn(v)) {
                self.gates.insert(v, Mono(c.now.mono.0 + GATE));
                self.start(c, Kind::SignIn(v));
            }
        }
        if self.passed(c, self.desktop_next) {
            self.start(c, Kind::Desktop);
        }
        c.arm(TimerKey::Pass, Due::mono(Mono(c.now.mono.0 + PASS), 0));
        self.maybe_end(c);
    }

    fn period(&self) -> u64 {
        if self.present.is_empty() && !self.page {
            QUIET_PASS
        } else {
            PASS
        }
    }

    fn maybe_end(&mut self, c: &mut C) {
        if self.phase == Phase::Passing && self.pass.is_empty() {
            self.end(c);
            c.arm(
                TimerKey::Pass,
                Due::mono(Mono(c.now.mono.0 + self.period()), SLACK),
            );
        }
    }

    /// The pass ends with what arrived; open operations stay in `pending`.
    fn end(&mut self, _c: &mut C) {
        self.pass.clear();
        self.seen = true;
        self.phase = Phase::Idle;
    }
}

#[cfg(test)]
mod tests;

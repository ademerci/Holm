//! Area `ai` (`docs/design/ai-usage.md`): consent, phases and the pass cycle (steps 1 to 4), vendor sign-ins,
//! requests, refusals and reasons (steps 8 and 9, *When something goes wrong*) and the rings. Logic only; the log merge
//! and the page view are listed as gaps in `docs/findings-pkg-2-10.md`. Cards and rings go out as `Fact::Card`.

use crate::common::{Answer, Ctx, Input, Log, OpId, SystemEffect, SystemEvent};
use crate::facts::{CardFact, Fact, RingView};
use crate::scheduler::Due;
use holm_base::Zeroizing;
use holm_base::msg::Mono;
use holm_tools::ai_usage::Limit;
use std::collections::{BTreeMap, BTreeSet};

const START_WAIT: u64 = 8_000;
const PASS: u64 = 60_000;
const QUIET_PASS: u64 = 300_000;
const GATE: u64 = 300_000;
const SLACK: u64 = 5_000;
const CARD_AGAIN: u64 = 60_000;
const MIN: u64 = 60_000;
/// Waits after the 1st, 2nd, … refusal (AI-005), then 15 minutes.
const REFUSAL_WAITS: [u64; 5] = [5, 5, 5, 8, 15];
/// Anthropic, Copilot and Cursor numbers are stale after 10 minutes (step 13).
const STALE: u64 = 10 * MIN;

/// What a sign-in read gives (`SignInResult`); the job judged the expiry (steps 8 and 10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInResult {
    Token {
        token: Zeroizing<String>,
        /// Expires within one minute: not sent.
        expired: bool,
    },
    Reason(Reason),
    Absent,
}

/// `HttpOutcome`: `limits` is `None` for a malformed body; an empty list is an answer without limits.
#[derive(Clone, Debug, PartialEq)]
pub enum HttpOutcome {
    Offline,
    Answer {
        status: u16,
        retry_after_s: Option<u64>,
        limits: Option<Vec<Limit>>,
    },
}
impl Eq for HttpOutcome {}

/// A reason of a tool card (*When something goes wrong*); the number is the one `Log::Diag` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    NotSignedIn,
    Expired,
    NotOpenable,
    Keyring,
    Database,
    Offline,
    /// 401 (also Copilot 404): the sign-in is no longer valid.
    Invalid(u16),
    /// 429 (Copilot also 403).
    TooOften(u16),
    /// Another status.
    Answered(u16),
    /// A 2xx answer without limits (Copilot "No quotas reported for this plan").
    NoQuotas,
}

impl Reason {
    /// The number of `Log::Diag("ai", tool, number)`: the status when not 2xx, else 1 to 7.
    pub fn number(self) -> u64 {
        match self {
            Reason::NotSignedIn => 1,
            Reason::Expired => 2,
            Reason::Offline => 3,
            Reason::NoQuotas => 4,
            Reason::NotOpenable => 5,
            Reason::Keyring => 6,
            Reason::Database => 7,
            Reason::Invalid(s) | Reason::TooOften(s) | Reason::Answered(s) => s as u64,
        }
    }

    pub fn text(self, v: Vendor) -> String {
        use Vendor::*;
        match (self, v) {
            (Reason::NotSignedIn | Reason::Database, Claude) => {
                "Not signed in to Claude Code".into()
            }
            (Reason::NotSignedIn | Reason::Database, Copilot) => {
                "Not signed in to GitHub Copilot".into()
            }
            (Reason::NotSignedIn | Reason::Database, Cursor) => "Not signed in to Cursor".into(),
            (Reason::Expired, Claude) => "Sign-in expired · run claude once to renew it".into(),
            (Reason::Expired, _) => "Sign-in expired · open Cursor once to renew it".into(),
            (Reason::NotOpenable, _) => "Couldn't open Cursor's stored sign-in".into(),
            (Reason::Keyring, _) => {
                "Cursor keeps its sign-in in the system keyring · not readable yet".into()
            }
            (Reason::Offline, _) => "Offline".into(),
            (Reason::Invalid(_), Copilot) => {
                "Sign-in no longer valid · sign in to Copilot in your editor".into()
            }
            (Reason::Invalid(_), _) => "Sign-in no longer valid · run claude once".into(),
            (Reason::TooOften(_), _) => "Asked too often · trying again later".into(),
            (Reason::Answered(s), Copilot) => format!("GitHub answered {s}"),
            // shortcut: AI-017's own reasons for Cursor come with the Cursor follow-up (part 2 of 2.10).
            (Reason::Answered(s), Cursor) => format!("Cursor answered {s}"),
            (Reason::Answered(s), _) => format!("Claude answered {s}"),
            (Reason::NoQuotas, Cursor) => "No usage reported for this plan".into(),
            (Reason::NoQuotas, _) => "No quotas reported for this plan".into(),
        }
    }
}

/// `VendorGate`: next allowed sign-in read and the refusals in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    pub next: Mono,
    pub refusals: u8,
}

/// `VendorRun`: the chain in progress; the token is wiped when dropped.
#[derive(Debug, Default)]
struct Run {
    token: Option<Zeroizing<String>>,
    retried: bool,
}

/// `ToolUsage` of a vendor: kept limits, when they came, the reason.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub limits: Vec<Limit>,
    pub reported: Option<Mono>,
    pub reason: Option<Reason>,
}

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
#[allow(clippy::large_enum_variant)]
pub enum Event {
    /// `AiUsage` from `Started`, a retried `Loaded(Settings)` or `SettingsChanged`.
    Switch(bool),
    /// `Loaded(Holm3)`: `Answers["ai-usage"].Yes`, `None` when there is no answer.
    Consent(Option<bool>),
    ToolsFound(OpId, Vec<Tool>),
    LogsRead(OpId, Tool),
    SignIn(OpId, Vendor, SignInResult),
    Answer(OpId, Vendor, HttpOutcome),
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
            | Answer(op, ..)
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
    pub gates: BTreeMap<Vendor, Gate>,
    desktop_next: Mono,
    runs: BTreeMap<Vendor, Run>,
    pub usage: BTreeMap<Vendor, Usage>,
    /// The last reason number logged per vendor.
    logged: BTreeMap<Vendor, u64>,
    rings: Option<Vec<RingView>>,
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
                        c.raise(Fact::Card(CardFact::AiConsent));
                    }
                    self.maybe_end(c);
                }
            }
            Event::SignIn(op, v, r) => {
                if self.answered(op).is_some() {
                    self.signed_in(c, v, r);
                    self.answer_done(c);
                }
            }
            Event::Answer(op, v, o) => {
                if self.answered(op).is_some() {
                    self.vendor_answer(c, v, o);
                    self.answer_done(c);
                }
            }
            Event::LogsRead(op, _) | Event::DesktopDone(op) => {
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
                    c.raise(Fact::Card(CardFact::AiConsentDone));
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
                    self.usage.clear();
                    self.logged.clear();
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
            c.raise(Fact::Card(CardFact::AiConsentDone));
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
        // Tokens are wiped with the run.
        self.runs.clear();
        c.disarm(TimerKey::Pass);
        c.disarm(TimerKey::Card);
        self.rings = None;
        c.raise(Fact::Card(CardFact::AiRings(Vec::new())));
        c.raise(Fact::Card(CardFact::AiWorking(false)));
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
            let gate = self.gates.entry(v).or_default();
            if gate.next.0 <= c.now.mono.0 + SLACK
                && !self.pending.values().any(|k| *k == Kind::SignIn(v))
            {
                gate.next = Mono(c.now.mono.0 + GATE);
                self.runs.remove(&v);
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

    /// An answer in a pass waits for its end; a late one gets a view update of its own (step 3).
    fn answer_done(&mut self, c: &mut C) {
        if self.phase == Phase::Passing {
            self.maybe_end(c);
        } else if self.phase == Phase::Idle {
            self.publish(c);
        }
    }

    fn signed_in(&mut self, c: &mut C, v: Vendor, r: SignInResult) {
        if !matches!(self.phase, Phase::Idle | Phase::Passing) {
            self.runs.remove(&v);
            return;
        }
        match r {
            SignInResult::Token { expired: true, .. } => {
                self.last_answer(c, v, Some(Reason::Expired))
            }
            SignInResult::Token { token, .. } => {
                let run = self.runs.entry(v).or_default();
                // Step 9: after a 401 a second request only with a new token.
                if run.retried && run.token.as_ref() == Some(&token) {
                    return self.last_answer(c, v, Some(Reason::Invalid(401)));
                }
                run.token = Some(token);
                self.start(c, Kind::Request(v));
            }
            SignInResult::Reason(r) => self.last_answer(c, v, Some(r)),
            // Copilot without a sign-in and Cursor without its database: no request and no reason.
            SignInResult::Absent => self.last_answer(c, v, None),
        }
    }

    fn vendor_answer(&mut self, c: &mut C, v: Vendor, o: HttpOutcome) {
        if !matches!(self.phase, Phase::Idle | Phase::Passing) {
            self.runs.remove(&v);
            return;
        }
        let (status, retry_after_s, limits) = match o {
            HttpOutcome::Offline => return self.last_answer(c, v, Some(Reason::Offline)),
            HttpOutcome::Answer {
                status,
                retry_after_s,
                limits,
            } => (status, retry_after_s, limits),
        };
        let gate = self.gates.entry(v).or_default();
        if (200..300).contains(&status) {
            gate.refusals = 0;
            let usage = self.usage.entry(v).or_default();
            let reason = match limits {
                Some(l) if !l.is_empty() => {
                    usage.limits = l;
                    usage.reported = Some(c.now.mono);
                    None
                }
                // Anthropic goes back to the estimate; the others keep their numbers.
                Some(_) if v == Vendor::Claude => {
                    usage.limits.clear();
                    usage.reported = None;
                    None
                }
                Some(_) => Some(Reason::NoQuotas),
                None if v == Vendor::Cursor => Some(Reason::NoQuotas),
                // Not JSON or not an object: the old reason stays.
                None => usage.reason,
            };
            return self.last_answer(c, v, reason);
        }
        let refused = status == 429 || (v == Vendor::Copilot && status == 403);
        if refused {
            gate.refusals = gate.refusals.saturating_add(1);
            let i = (gate.refusals as usize - 1).min(REFUSAL_WAITS.len() - 1);
            let wait =
                (REFUSAL_WAITS[i] * MIN).max(retry_after_s.unwrap_or(0).saturating_mul(1000));
            gate.next = Mono(c.now.mono.0 + wait);
            return self.last_answer(c, v, Some(Reason::TooOften(status)));
        }
        match (v, status) {
            (Vendor::Claude, 401) => {
                let run = self.runs.entry(v).or_default();
                if run.retried {
                    self.last_answer(c, v, Some(Reason::Invalid(401)))
                } else {
                    // Once more in the same pass, past the gate.
                    run.retried = true;
                    self.start(c, Kind::SignIn(v));
                }
            }
            (Vendor::Copilot, 401 | 404) => self.last_answer(c, v, Some(Reason::Invalid(status))),
            _ => self.last_answer(c, v, Some(Reason::Answered(status))),
        }
    }

    /// The vendor's last answer: the run and its token go, the reason is set and logged when its number changed.
    fn last_answer(&mut self, c: &mut C, v: Vendor, reason: Option<Reason>) {
        self.runs.remove(&v);
        self.usage.entry(v).or_default().reason = reason;
        let Some(r) = reason else { return };
        if self.logged.insert(v, r.number()) != Some(r.number()) {
            c.system(SystemEffect::Log(Log::Diag {
                area: "ai",
                what: vendor_name(v),
                number: r.number(),
            }));
        }
    }

    /// The rings of the vendors with numbers, in the page order; sent when they changed.
    fn publish(&mut self, c: &mut C) {
        let now = c.now.mono.0;
        let rings: Vec<RingView> = VENDORS
            .iter()
            .filter_map(|v| {
                let u = self.usage.get(v)?;
                let first = u.limits.first()?;
                let old = u.reported.is_none_or(|at| now >= at.0 + STALE);
                Some(RingView {
                    tool: vendor_name(*v),
                    percent: Some(first.percent as f32),
                    stale: old,
                })
            })
            .collect();
        if self.rings.as_ref() != Some(&rings) {
            self.rings = Some(rings.clone());
            c.raise(Fact::Card(CardFact::AiRings(rings)));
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
    fn end(&mut self, c: &mut C) {
        self.pass.clear();
        self.seen = true;
        self.phase = Phase::Idle;
        self.publish(c);
    }
}

fn vendor_name(v: Vendor) -> &'static str {
    match v {
        Vendor::Claude => "claude",
        Vendor::Copilot => "copilot",
        Vendor::Cursor => "cursor",
    }
}

#[cfg(test)]
mod tests;

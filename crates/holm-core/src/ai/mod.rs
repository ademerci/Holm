//! Area `ai` (`docs/design/ai-usage.md`): consent, phases and the pass cycle (steps 1 to 4), vendor sign-ins,
//! requests, refusals and reasons (steps 8 and 9, *When something goes wrong*), the Claude and Codex log merge with
//! the estimate (steps 6 and 7) and the rings. The page view is a gap in `docs/findings-pkg-2-10.md`. Cards and rings
//! go out as `Fact::Card`.

use crate::common::{Answer, Ctx, Input, Log, OpId, SystemEffect, SystemEvent};
use crate::facts::{CardFact, Fact, RingView};
use crate::scheduler::Due;
use holm_base::Zeroizing;
use holm_base::msg::Mono;
use holm_tools::ai_usage::{
    Limit, TokenTool, claude_estimate, claude_line, codex_line, token_events,
};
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
/// Codex limits are stale after 15 minutes (AI-006).
const CODEX_STALE: i64 = 15 * 60 * TICKS_PER_MS * 1000;
const TICKS_PER_MS: i64 = 10_000;
/// Ticks of 1970-01-01.
const UNIX_TICKS: i64 = 621_355_968_000_000_000;
const DAY_MS: i64 = 86_400_000;
/// The 512-id rule of 9.3.
const MAX_IDS: usize = 512;

/// `LogDelta` of step 6: what the job read from one log since its position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogDelta {
    pub path: String,
    /// Write time (wall ms): the core drops a state past its tool's age limit.
    pub written: i64,
    pub subagent: bool,
    /// Empties the log's data before the lines are applied.
    pub from_start: bool,
    pub lines: Vec<String>,
}

/// Parsed data of one Claude log (step 6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClaudeLog {
    /// Sequence number → (tokens, time in ticks).
    pub entries: BTreeMap<u64, (i64, i64)>,
    ids: BTreeMap<String, u64>,
    next: u64,
    pub folder: Option<String>,
    pub step: Option<String>,
    pub last_was_user: bool,
    pub ended: bool,
}

/// Parsed data of one Codex log (step 6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexLog {
    pub folder: Option<String>,
    pub step: Option<String>,
    pub ended: bool,
    pub total: Option<i64>,
    /// The last limit report and its time in ticks.
    pub limits: Option<(Vec<Limit>, Option<i64>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LogData {
    Claude(ClaudeLog),
    Codex(CodexLog),
    /// 9.5 to 9.8: key → (time in ticks, tokens, prompt); a later item with the same key replaces the earlier one.
    Tokens(BTreeMap<String, (i64, i64, bool)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LogState {
    pub tool: Tool,
    pub written: i64,
    pub subagent: bool,
    pub data: LogData,
}

fn age_limit(t: Tool) -> i64 {
    match t {
        Tool::Claude | Tool::Codex => 7 * DAY_MS,
        _ => DAY_MS,
    }
}

fn wall_ticks(wall_ms: i64) -> i64 {
    UNIX_TICKS + wall_ms * TICKS_PER_MS
}

impl ClaudeLog {
    fn apply(&mut self, raw: &str) {
        let l = claude_line(raw);
        if self.folder.is_none() {
            self.folder = l.folder;
        }
        if l.user {
            self.last_was_user = true;
            self.ended = false;
            return;
        }
        if let Some(e) = l.ended {
            self.last_was_user = false;
            self.ended = e;
        }
        if l.step.is_some() {
            self.step = l.step;
        }
        let Some((id, tokens, time)) = l.usage else {
            return;
        };
        match id.as_ref().and_then(|i| self.ids.get(i)).copied() {
            Some(seq) if self.entries.contains_key(&seq) => {
                self.entries.get_mut(&seq).unwrap().0 = tokens;
            }
            _ => {
                let seq = self.next;
                self.next += 1;
                self.entries.insert(seq, (tokens, time));
                if let Some(i) = id {
                    self.ids.insert(i, seq);
                    if self.ids.len() > MAX_IDS {
                        self.ids.clear();
                    }
                }
            }
        }
    }
}

impl CodexLog {
    fn apply(&mut self, raw: &str) {
        let l = codex_line(raw);
        if self.folder.is_none() {
            self.folder = l.folder;
        }
        if let Some(e) = l.ended {
            self.ended = e;
        }
        if l.step.is_some() {
            self.step = l.step;
        }
        if l.total_tokens.is_some() {
            self.total = l.total_tokens;
        }
        if l.limits.is_some() {
            self.limits = l.limits;
        }
    }
}

/// What a sign-in read gives (`SignInResult`); the job judged the expiry (steps 8 and 10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInResult {
    Token {
        token: Zeroizing<String>,
        /// Expires within one minute: not sent.
        expired: bool,
        /// Cursor's account id (step 10), for `CursorSummary`; `None` for the others.
        account: Option<String>,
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

/// Why the Antigravity desktop app (step 11) or `agy` (step 12) gave no limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgFail {
    /// Antigravity not present or no descriptor (desktop); writes nothing.
    NotHere,
    Refused,
    Offline,
    BadAnswer,
    /// `agy` not found (9.13); writes nothing.
    NotFound,
    /// `agy` hung, failed, gave too much or malformed output.
    Failed,
}

/// The answer of `AskDesktop` or `RunAgy`: Antigravity's limits, or why there are none.
#[derive(Clone, Debug, PartialEq)]
pub enum AgAnswer {
    Limits(Vec<Limit>),
    Fail(AgFail),
}
impl Eq for AgAnswer {}

/// A session at work (AI-010): newest first in `State::sessions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub tool: Tool,
    /// The last part of the working folder, else "A session".
    pub project: String,
    pub step: String,
    /// Write time of its log (wall ms).
    pub written: i64,
}

/// Sessions count as at work while their log changed within 5 minutes (AI-010).
const AT_WORK: i64 = 5 * 60_000;
/// Codex tokens are the totals of the logs written in the last 5 hours (9.4).
const CODEX_TOKENS: i64 = 5 * 3_600_000;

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
            (Reason::Invalid(_), Cursor) => "Sign-in no longer valid · open Cursor once".into(),
            (Reason::Invalid(_), _) => "Sign-in no longer valid · run claude once".into(),
            (Reason::TooOften(_), _) => "Asked too often · trying again later".into(),
            (Reason::Answered(s), Copilot) => format!("GitHub answered {s}"),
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
    /// Cursor: the account id of the sign-in, and the first answer's reason once `CursorSummary` is asked.
    account: Option<String>,
    first: Option<Option<Reason>>,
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
    /// Cursor's second request (step 10).
    Summary,
    Desktop,
    Agy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Event {
    /// `AiUsage` from `Started`, a retried `Loaded(Settings)` or `SettingsChanged`.
    Switch(bool),
    /// `Loaded(Holm3)`: `Answers["ai-usage"].Yes`, `None` when there is no answer.
    Consent(Option<bool>),
    ToolsFound(OpId, Vec<Tool>),
    /// The deltas of one tool's logs and the paths found too old or gone.
    LogsRead(OpId, Tool, Vec<LogDelta>, Vec<String>),
    SignIn(OpId, Vendor, SignInResult),
    Answer(OpId, Vendor, HttpOutcome),
    DesktopDone(OpId, AgAnswer),
    AgyDone(OpId, AgAnswer),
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
    /// `Request(CursorSummary(account, token))` of step 10; the job takes both from the run.
    CursorSummary(OpId),
    AskDesktop(OpId),
    RunAgy(OpId),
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
            | LogsRead(op, ..)
            | SignIn(op, ..)
            | Answer(op, ..)
            | DesktopDone(op, _)
            | AgyDone(op, _) => Some(crate::common::Answer { op, last: true }),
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
            | CursorSummary(op)
            | AskDesktop(op)
            | RunAgy(op) => Some(op),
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
    agy_next: Mono,
    /// Antigravity's limits from the desktop app or `agy` (steps 11 and 12).
    pub antigravity: Usage,
    ag_logged: Option<u64>,
    /// `AiWorking` as last sent.
    working: bool,
    runs: BTreeMap<Vendor, Run>,
    pub usage: BTreeMap<Vendor, Usage>,
    /// The last reason number logged per vendor.
    logged: BTreeMap<Vendor, u64>,
    rings: Option<Vec<RingView>>,
    /// Per log path: its parsed data (step 6).
    pub logs: BTreeMap<String, LogState>,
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
                if let Some(k) = self.answered(op) {
                    self.vendor_answer(c, v, o, k == Kind::Summary);
                    self.answer_done(c);
                }
            }
            Event::LogsRead(op, tool, deltas, gone) => {
                if self.answered(op).is_some() {
                    if matches!(self.phase, Phase::Idle | Phase::Passing) {
                        self.merge(tool, deltas, gone);
                    }
                    self.answer_done(c);
                }
            }
            Event::DesktopDone(op, a) => {
                if self.answered(op).is_some() {
                    if matches!(self.phase, Phase::Idle | Phase::Passing) {
                        let good = self.antigravity(c, a, false);
                        self.desktop_next = Mono(c.now.mono.0 + if good { GATE } else { MIN });
                        if !good && self.passed(c, self.agy_next) {
                            self.start(c, Kind::Agy);
                        }
                    }
                    self.answer_done(c);
                }
            }
            Event::AgyDone(op, a) => {
                if self.answered(op).is_some() {
                    if matches!(self.phase, Phase::Idle | Phase::Passing) {
                        let good = self.antigravity(c, a, true);
                        self.agy_next = Mono(c.now.mono.0 + if good { GATE } else { MIN });
                    }
                    self.answer_done(c);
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
                    self.logs.clear();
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
        self.working = false;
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
            Kind::Summary => Effect::CursorSummary(op),
            Kind::Desktop => Effect::AskDesktop(op),
            Kind::Agy => Effect::RunAgy(op),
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
            SignInResult::Token { token, account, .. } => {
                let run = self.runs.entry(v).or_default();
                run.account = account;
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

    fn vendor_answer(&mut self, c: &mut C, v: Vendor, o: HttpOutcome, summary: bool) {
        if !matches!(self.phase, Phase::Idle | Phase::Passing) {
            self.runs.remove(&v);
            return;
        }
        let Some((reason, limits, status)) = self.judge(c, v, o) else {
            return;
        };
        if v != Vendor::Cursor {
            return self.last_answer(c, v, reason);
        }
        let run = self.runs.entry(v).or_default();
        if !summary {
            // Step 10: no numbers and no 429 asks the summary, if the account is known.
            if !limits && status != Some(429) && run.account.is_some() {
                run.first = Some(reason);
                return self.start(c, Kind::Summary);
            }
            return self.last_answer(c, v, reason);
        }
        let reason = match run.first.flatten() {
            _ if limits => None,
            None | Some(Reason::NoQuotas) => reason,
            first => first,
        };
        self.last_answer(c, v, reason)
    }

    /// Step 9: the reason of one answer, whether it brought limits, its status; `None` while Anthropic reads its
    /// sign-in once more.
    fn judge(
        &mut self,
        c: &mut C,
        v: Vendor,
        o: HttpOutcome,
    ) -> Option<(Option<Reason>, bool, Option<u16>)> {
        let (status, retry_after_s, limits) = match o {
            HttpOutcome::Offline => return Some((Some(Reason::Offline), false, None)),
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
            let got = limits.as_ref().is_some_and(|l| !l.is_empty());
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
            return Some((reason, got, Some(status)));
        }
        let refused = status == 429 || (v == Vendor::Copilot && status == 403);
        if refused {
            gate.refusals = gate.refusals.saturating_add(1);
            let i = (gate.refusals as usize - 1).min(REFUSAL_WAITS.len() - 1);
            let wait =
                (REFUSAL_WAITS[i] * MIN).max(retry_after_s.unwrap_or(0).saturating_mul(1000));
            gate.next = Mono(c.now.mono.0 + wait);
            return Some((Some(Reason::TooOften(status)), false, Some(status)));
        }
        let reason = match (v, status) {
            (Vendor::Claude, 401) => {
                let run = self.runs.entry(v).or_default();
                if !run.retried {
                    // Once more in the same pass, past the gate.
                    run.retried = true;
                    self.start(c, Kind::SignIn(v));
                    return None;
                }
                Reason::Invalid(401)
            }
            (Vendor::Copilot, 401 | 404) | (Vendor::Cursor, 401 | 403) => Reason::Invalid(status),
            _ => Reason::Answered(status),
        };
        Some((Some(reason), false, Some(status)))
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

    /// Step 6: deltas replace (from the start) or extend a log's data; gone paths are forgotten.
    fn merge(&mut self, tool: Tool, deltas: Vec<LogDelta>, gone: Vec<String>) {
        for p in gone {
            self.logs.remove(&p);
        }
        for d in deltas {
            let fresh = || match tool {
                Tool::Claude => Some(LogData::Claude(ClaudeLog::default())),
                Tool::Codex => Some(LogData::Codex(CodexLog::default())),
                Tool::Cursor => None,
                _ => Some(LogData::Tokens(BTreeMap::new())),
            };
            let Some(empty) = fresh() else { continue };
            let st = self.logs.entry(d.path).or_insert_with(|| LogState {
                tool,
                written: d.written,
                subagent: d.subagent,
                data: empty.clone(),
            });
            st.written = d.written;
            if d.from_start {
                st.data = empty;
            }
            for line in &d.lines {
                match &mut st.data {
                    LogData::Claude(l) => l.apply(line),
                    LogData::Codex(l) => l.apply(line),
                    LogData::Tokens(m) => {
                        let tt = match tool {
                            Tool::Gemini => TokenTool::Gemini,
                            Tool::Antigravity => TokenTool::Antigravity,
                            Tool::Copilot => TokenTool::Copilot,
                            _ => TokenTool::Pi,
                        };
                        for e in token_events(tt, line) {
                            m.insert(e.key, (e.time, e.tokens, e.prompt));
                        }
                    }
                }
            }
        }
    }

    /// The Claude estimate (AI-003): `None` without a Claude log of the last 7 days.
    pub fn estimate(&self, now_wall: i64) -> Option<holm_tools::ai_usage::Estimate> {
        let mut any = false;
        let mut entries = Vec::new();
        for s in self.logs.values() {
            if let LogData::Claude(l) = &s.data {
                any = true;
                entries.extend(l.entries.values().map(|&(n, t)| (t, n)));
            }
        }
        any.then(|| claude_estimate(&entries, wall_ticks(now_wall)))
    }

    /// AI-009: a tool's tokens of the last 24 hours (none in the future); each key once over all its logs, taken
    /// from the log whose path sorts first (the copies are equal).
    pub fn tokens_24h(&self, tool: Tool, now_wall: i64) -> i64 {
        let now = wall_ticks(now_wall);
        let day = DAY_MS * TICKS_PER_MS;
        let mut seen = BTreeMap::new();
        for s in self.logs.values().filter(|s| s.tool == tool) {
            if let LogData::Tokens(m) = &s.data {
                for (k, &(t, n, _)) in m {
                    seen.entry(k).or_insert((t, n));
                }
            }
        }
        seen.values()
            .filter(|&&(t, _)| t <= now && t > now - day)
            .map(|&(_, n)| n)
            .sum()
    }

    /// AI-006: the newest timed Codex report over all logs, and whether it is stale.
    pub fn codex_limits(&self, now_wall: i64) -> Option<(&[Limit], bool)> {
        let (set, at) = self
            .logs
            .values()
            .filter_map(|s| match &s.data {
                LogData::Codex(CodexLog {
                    limits: Some((set, Some(at))),
                    ..
                }) => Some((set, *at)),
                _ => None,
            })
            .max_by_key(|&(_, at)| at)?;
        let now = wall_ticks(now_wall);
        let stale =
            now >= at + CODEX_STALE || set.iter().any(|l| l.reset.is_some_and(|r| r <= now));
        Some((set, stale))
    }

    /// Steps 11 and 12: keeps Antigravity's limits or logs why there are none (8 refused, 9 `agy` failed, only when
    /// the number changes); true with limits.
    fn antigravity(&mut self, c: &mut C, a: AgAnswer, agy: bool) -> bool {
        let f = match a {
            AgAnswer::Limits(l) if !l.is_empty() => {
                self.antigravity = Usage {
                    limits: l,
                    reported: Some(c.now.mono),
                    reason: None,
                };
                return true;
            }
            AgAnswer::Limits(_) => AgFail::BadAnswer,
            AgAnswer::Fail(f) => f,
        };
        let number = match f {
            AgFail::NotHere | AgFail::NotFound => return false,
            _ if agy => 9,
            AgFail::Offline => 3,
            _ => 8,
        };
        if self.ag_logged.replace(number) != Some(number) {
            c.system(SystemEffect::Log(Log::Diag {
                area: "ai",
                what: "antigravity",
                number,
            }));
        }
        false
    }

    /// AI-010: Claude and Codex sessions whose log changed within 5 minutes and whose turn has not ended, newest
    /// first; subagent logs are none.
    pub fn sessions(&self, now_wall: i64) -> Vec<Session> {
        let mut v: Vec<Session> = self
            .logs
            .values()
            .filter(|s| !s.subagent && now_wall - s.written <= AT_WORK)
            .filter_map(|s| {
                let (tool, folder, step) = match &s.data {
                    LogData::Claude(l) if !l.ended => (
                        Tool::Claude,
                        &l.folder,
                        l.step.clone().unwrap_or_else(|| {
                            if l.last_was_user {
                                "Thinking"
                            } else {
                                "Writing"
                            }
                            .into()
                        }),
                    ),
                    LogData::Codex(l) if !l.ended => (
                        Tool::Codex,
                        &l.folder,
                        l.step.clone().unwrap_or_else(|| "Working".into()),
                    ),
                    _ => return None,
                };
                let project = folder
                    .as_deref()
                    .map(|f| f.trim_end_matches(['/', '\\']))
                    .and_then(|f| f.rsplit(['/', '\\']).next())
                    .filter(|p| !p.is_empty())
                    .unwrap_or("A session")
                    .to_string();
                Some(Session {
                    tool,
                    project,
                    step,
                    written: s.written,
                })
            })
            .collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.written));
        v
    }

    /// 9.4: the sum of the Codex session totals of the logs written in the last 5 hours.
    pub fn codex_tokens_5h(&self, now_wall: i64) -> i64 {
        self.logs
            .values()
            .filter(|s| now_wall - s.written <= CODEX_TOKENS)
            .filter_map(|s| match &s.data {
                LogData::Codex(l) => l.total,
                _ => None,
            })
            .sum()
    }

    /// The rings of the tools with numbers, in the page order; sent when they changed.
    fn publish(&mut self, c: &mut C) {
        let wall = c.now.wall.0;
        self.logs
            .retain(|_, s| wall - s.written <= age_limit(s.tool));
        let now = c.now.mono.0;
        let claude_limits = self
            .usage
            .get(&Vendor::Claude)
            .is_some_and(|u| !u.limits.is_empty());
        let estimate = (!claude_limits)
            .then(|| self.estimate(wall))
            .flatten()
            .map(|e| RingView {
                tool: "claude",
                percent: Some(e.percent as f32),
                stale: false,
            });
        let codex = self.codex_limits(wall).and_then(|(set, stale)| {
            Some(RingView {
                tool: "codex",
                percent: Some(set.first()?.percent as f32),
                stale,
            })
        });
        let vendors = VENDORS.iter().filter_map(|v| {
            let u = self.usage.get(v)?;
            let first = u.limits.first()?;
            let old = u.reported.is_none_or(|at| now >= at.0 + STALE);
            Some(RingView {
                tool: vendor_name(*v),
                percent: Some(first.percent as f32),
                stale: old,
            })
        });
        let mut rings: Vec<RingView> = estimate.into_iter().chain(codex).chain(vendors).collect();
        // Claude first, then Codex, then the other vendors (AI-011 order).
        rings.sort_by_key(|r| {
            ["claude", "codex", "copilot", "cursor"]
                .iter()
                .position(|t| *t == r.tool)
        });
        let working = self.sessions(wall).iter().any(|s| {
            let t = if s.tool == Tool::Claude {
                "claude"
            } else {
                "codex"
            };
            rings.iter().any(|r| r.tool == t)
        });
        if self.rings.as_ref() != Some(&rings) {
            self.rings = Some(rings.clone());
            c.raise(Fact::Card(CardFact::AiRings(rings)));
        }
        if working != self.working {
            self.working = working;
            c.raise(Fact::Card(CardFact::AiWorking(working)));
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

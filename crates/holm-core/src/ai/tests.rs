//! Core tests of `ai-usage.md` (T1 to T5, T7, T30's pass rules): event lists with a fake clock.

use super::*;
use crate::common::{Now, Ops, Out, Seed};
use crate::facts::AreaId;
use crate::scheduler::Time;
use holm_base::msg::Wall;

struct H {
    st: State,
    ops: Ops,
    t: u64,
    timers: BTreeMap<TimerKey, u64>,
    out: Vec<Effect>,
    cancelled: Vec<OpId>,
    facts: Vec<Fact>,
    logs: Vec<(&'static str, u64)>,
    /// Wall ms at `t = 0`.
    wall0: i64,
}

const AI_CARD: Fact = Fact::Card(CardFact::AiConsent);
fn card_done() -> Fact {
    Fact::Card(CardFact::AiConsentDone)
}
fn rings_gone() -> Fact {
    Fact::Card(CardFact::AiRings(Vec::new()))
}

impl H {
    fn new() -> Self {
        let mut h = H {
            st: State::default(),
            ops: Ops::default(),
            t: 0,
            timers: BTreeMap::new(),
            out: Vec::new(),
            cancelled: Vec::new(),
            facts: Vec::new(),
            logs: Vec::new(),
            wall0: 0,
        };
        h.run(Input::System(&SystemEvent::Started));
        h
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.t),
            wall: Wall(self.wall0 + self.t as i64),
        };
        let mut c = Ctx::new(AreaId::Ai, now, Seed([2; 32]), &mut self.ops);
        self.st.handle(&mut c, input);
        let (eff, timers, facts) = c.into_parts();
        self.facts.extend(facts);
        for (k, d) in timers {
            match d {
                Some(Due::Once {
                    at: Time::Mono(m), ..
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
                Out::System(SystemEffect::Log(Log::Diag { what, number, .. })) => {
                    self.logs.push((what, number))
                }
                Out::System(_) => {}
            }
        }
        self.out.extend(own.clone());
        own
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    fn to(&mut self, t: u64) -> Vec<Effect> {
        let mut out = Vec::new();
        while let Some((k, at)) = self
            .timers
            .iter()
            .filter(|(_, a)| **a <= t)
            .min_by_key(|(_, a)| **a)
            .map(|(k, a)| (*k, *a))
        {
            self.timers.remove(&k);
            self.t = at.max(self.t);
            out.extend(self.run(Input::Timer(k)));
        }
        self.t = t;
        out
    }
    /// Answers every open operation of the given effects as a job would.
    fn answer_all(&mut self, out: &[Effect], tools: &[Tool]) -> Vec<Effect> {
        let mut more = Vec::new();
        for e in out {
            more.extend(match *e {
                Effect::FindTools(op) => self.ev(Event::ToolsFound(op, tools.to_vec())),
                Effect::ReadLogs(op, t) => self.ev(Event::LogsRead(op, t, Vec::new(), Vec::new())),
                Effect::ReadSignIn(op, v) => self.ev(Event::SignIn(op, v, SignInResult::Absent)),
                Effect::Request(op, v) => self.ev(Event::Answer(op, v, HttpOutcome::Offline)),
                Effect::AskDesktop(op) => {
                    self.ev(Event::DesktopDone(op, AgAnswer::Fail(AgFail::NotHere)))
                }
                Effect::RunAgy(op) => self.ev(Event::AgyDone(op, AgAnswer::Fail(AgFail::NotFound))),
                Effect::CursorSummary(op) => {
                    self.ev(Event::Answer(op, Vendor::Cursor, HttpOutcome::Offline))
                }
                _ => Vec::new(),
            });
        }
        // Follow-ups (`RunAgy` after the desktop app) are answered too; sign-in requests are left to the test.
        let agy: Vec<Effect> = more
            .iter()
            .filter(|e| matches!(e, Effect::RunAgy(_)))
            .cloned()
            .collect();
        if !agy.is_empty() {
            self.answer_all(&agy, tools);
        }
        more
    }
}

fn reads(out: &[Effect]) -> usize {
    out.iter()
        .filter(|e| {
            matches!(
                e,
                Effect::ReadLogs(..)
                    | Effect::ReadSignIn(..)
                    | Effect::Request(..)
                    | Effect::AskDesktop(_)
                    | Effect::RunAgy(_)
                    | Effect::CursorSummary(_)
            )
        })
        .count()
}

fn allowed() -> H {
    let mut h = H::new();
    h.ev(Event::Switch(true));
    h.ev(Event::Consent(Some(true)));
    h
}

#[test]
fn t1_consent_first_card_once_and_again_after_refusal() {
    let mut h = H::new();
    h.ev(Event::Switch(true));
    assert_eq!(h.st.phase, Phase::Unknown);
    assert!(h.to(20_000).is_empty(), "nothing before Loaded(Holm3)");
    h.ev(Event::Consent(None));
    assert_eq!(h.st.phase, Phase::Asking);
    let out = h.to(20_000);
    let Effect::FindTools(op) = out[0] else {
        panic!("{out:?}")
    };
    assert!(h.ev(Event::ToolsFound(op, vec![Tool::Claude])).is_empty());
    assert_eq!(h.facts.last(), Some(&AI_CARD));
    h.ev(Event::CardRefused);
    let out = h.to(80_000);
    let Effect::FindTools(op) = out[0] else {
        panic!("{out:?}")
    };
    assert!(h.ev(Event::ToolsFound(op, vec![Tool::Claude])).is_empty());
    assert_eq!(h.facts.last(), Some(&AI_CARD));
    h.ev(Event::CardTimedOut);
    h.ev(Event::PageShown(true));
    h.run(Input::System(&SystemEvent::Resumed { slept: true }));
    h.to(10_000_000);
    assert_eq!(reads(&h.out), 0, "until Allow no reading at all");
    assert_eq!(h.facts.iter().filter(|f| **f == AI_CARD).count(), 2);
    // Allow: saved, card done, a pass.
    let out = h.ev(Event::CardAllow);
    assert_eq!(out[0], Effect::SaveConsent(Some(true)));
    assert!(h.facts.contains(&card_done()));
    assert_eq!(h.st.phase, Phase::Passing);
    assert_eq!(reads(&out), 6 + 3 + 1);
}

#[test]
fn t1_first_pass_waits_8_s_and_no_tool_no_card() {
    let mut h = allowed();
    assert!(h.to(7_999).is_empty());
    assert_eq!(reads(&h.to(8_000)), 10);
    let mut h = H::new();
    h.ev(Event::Switch(true));
    h.ev(Event::Consent(None));
    let out = h.to(8_000);
    let Effect::FindTools(op) = out[0] else {
        panic!()
    };
    assert!(
        h.ev(Event::ToolsFound(op, vec![])).is_empty(),
        "no tool: no card"
    );
}

#[test]
fn t2_not_now_then_restart() {
    let mut h = H::new();
    h.ev(Event::Switch(true));
    h.ev(Event::Consent(None));
    let out = h.to(8_000);
    let Effect::FindTools(op) = out[0] else {
        panic!()
    };
    h.ev(Event::ToolsFound(op, vec![Tool::Codex]));
    assert_eq!(
        h.ev(Event::CardNotNow),
        vec![Effect::SaveConsent(Some(false))]
    );
    assert_eq!(h.st.phase, Phase::Declined);
    // Next start with `Yes = false`: no card, nothing read; the page's Allow still works.
    let mut h = H::new();
    h.ev(Event::Switch(true));
    h.ev(Event::Consent(Some(false)));
    h.to(1_000_000);
    assert!(h.out.is_empty());
    h.ev(Event::Allow);
    assert_eq!(h.st.phase, Phase::Passing);
}

#[test]
fn t3_synced_switch_without_this_computers_answer_reads_nothing() {
    let mut h = H::new();
    h.ev(Event::Switch(false));
    h.ev(Event::Consent(None));
    assert_eq!(h.st.phase, Phase::Off);
    h.t = 60_000;
    h.ev(Event::Switch(true));
    assert_eq!(h.st.phase, Phase::Asking);
    h.to(10_000_000);
    assert_eq!(reads(&h.out), 0);
    assert!(
        !h.facts.contains(&AI_CARD),
        "the card comes at the next start"
    );
}

#[test]
fn t4_stop_here_cancels_forgets_and_asks_again() {
    let mut h = allowed();
    let out = h.to(8_000);
    let open: Vec<OpId> = h.st.pending.keys().copied().collect();
    assert_eq!(open.len(), out.len());
    let out = h.ev(Event::StopHere);
    assert!(out.contains(&Effect::SaveConsent(None)) && h.facts.contains(&rings_gone()));
    assert_eq!(h.cancelled, open);
    assert!(h.st.pending.is_empty() && h.st.present.is_empty());
    assert_eq!(h.st.phase, Phase::Asking);
    assert!(h.timers.is_empty());
    let n = h.out.len();
    h.to(10_000_000);
    assert_eq!(h.out.len(), n, "no pass and no card in this run");
    // Restart without an answer: the card comes again, no pass.
    let mut h = H::new();
    h.ev(Event::Switch(true));
    h.ev(Event::Consent(None));
    assert_eq!(reads(&h.to(10_000_000)), 0);
}

#[test]
fn t5_switched_off_no_effect_at_all() {
    let mut h = allowed();
    h.to(8_000);
    let out = h.ev(Event::Switch(false));
    assert!(out.is_empty() && h.facts.contains(&card_done()) && h.facts.contains(&rings_gone()));
    assert_eq!(
        h.cancelled.len(),
        11,
        "the tool check, six logs, three sign-ins, the desktop app"
    );
    let n = h.out.len();
    h.ev(Event::PageShown(true));
    h.to(8_000 + 600_000);
    assert_eq!(h.out.len(), n);
    // On again with Yes: a pass at once.
    assert_eq!(
        reads(&h.ev(Event::Switch(true))),
        10,
        "the sign-in waits have passed"
    );
}

#[test]
fn t7_covered_then_page_opened() {
    let mut h = allowed();
    h.ev(Event::Covered(true));
    assert!(h.to(8_000).is_empty());
    assert_eq!(h.timers[&TimerKey::Pass], 8_000 + 300_000);
    h.ev(Event::Covered(false));
    let out = h.ev(Event::PageShown(true));
    assert_eq!(reads(&out), 10);
    // A pass runs: opening the page again starts none.
    h.ev(Event::PageShown(false));
    assert!(h.ev(Event::PageShown(true)).is_empty());
}

#[test]
fn t30_hung_job_pass_ends_at_60_s_no_second_job_late_answer_stored() {
    let mut h = allowed();
    let out = h.to(8_000);
    let hung = out
        .iter()
        .find_map(|e| match *e {
            Effect::ReadLogs(op, Tool::Codex) => Some(op),
            _ => None,
        })
        .unwrap();
    let rest: Vec<Effect> = out
        .into_iter()
        .filter(|e| e.starts() != Some(hung))
        .collect();
    h.answer_all(&rest, &[Tool::Codex]);
    assert_eq!(h.st.phase, Phase::Passing);
    let out = h.to(68_000);
    assert!(h.st.seen);
    assert_eq!(h.st.phase, Phase::Passing, "the next one started");
    assert!(
        !out.iter()
            .any(|e| matches!(e, Effect::ReadLogs(_, Tool::Codex))),
        "no second job of that kind"
    );
    // Sign-ins wait 5 minutes: not in this pass.
    assert!(!out.iter().any(|e| matches!(e, Effect::ReadSignIn(..))));
    h.answer_all(&out, &[Tool::Codex]);
    assert_eq!(
        h.st.phase,
        Phase::Idle,
        "the hung job is not part of the new pass"
    );
    h.ev(Event::LogsRead(hung, Tool::Codex, Vec::new(), Vec::new()));
    assert!(!h.st.pending.contains_key(&hung));
}

#[test]
fn t30_pass_ends_when_all_answered_and_signin_token_joins() {
    let mut h = allowed();
    let out = h.to(8_000);
    let signin = out
        .iter()
        .find_map(|e| match *e {
            Effect::ReadSignIn(op, Vendor::Claude) => Some(op),
            _ => None,
        })
        .unwrap();
    let rest: Vec<Effect> = out
        .into_iter()
        .filter(|e| e.starts() != Some(signin))
        .collect();
    h.answer_all(&rest, &[Tool::Claude]);
    let out = h.ev(Event::SignIn(signin, Vendor::Claude, token("t")));
    let Effect::Request(req, Vendor::Claude) = out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(h.st.phase, Phase::Passing);
    h.t = 9_000;
    h.ev(Event::Answer(req, Vendor::Claude, HttpOutcome::Offline));
    assert_eq!(h.st.phase, Phase::Idle);
    assert_eq!(h.timers[&TimerKey::Pass], 69_000);
    // A failed request is not repeated for 5 minutes: next pass reads no sign-in.
    let out = h.to(69_000);
    assert!(!out.iter().any(|e| matches!(e, Effect::ReadSignIn(..))));
    h.answer_all(&out, &[Tool::Claude]);
    let out = h.to(309_000);
    assert_eq!(
        out.iter()
            .filter(|e| matches!(e, Effect::ReadSignIn(..)))
            .count(),
        3
    );
}

#[test]
fn worker_died_removes_its_ops_and_ends_the_pass() {
    let mut h = allowed();
    let out = h.to(8_000);
    let ops: Vec<OpId> = out.iter().filter_map(Effect::starts).collect();
    h.run(Input::System(&SystemEvent::WorkerDied {
        worker: crate::common::WorkerId::Job,
        ops,
    }));
    assert_eq!(h.st.phase, Phase::Idle);
    assert!(h.st.pending.is_empty());
}

fn token(t: &str) -> SignInResult {
    SignInResult::Token {
        token: Zeroizing::new(t.into()),
        expired: false,
        account: None,
    }
}

fn limit(p: f64) -> Limit {
    Limit {
        id: "session".into(),
        name: "Current session".into(),
        percent: p,
        reset: None,
        window_minutes: Some(300),
        group: None,
        paused: false,
    }
}

fn answer(status: u16, retry_after_s: Option<u64>, limits: Option<Vec<Limit>>) -> HttpOutcome {
    HttpOutcome::Answer {
        status,
        retry_after_s,
        limits,
    }
}

/// Runs a pass at `t` with every operation answered, except the vendor's sign-in, which is returned.
fn pass_at(h: &mut H, t: u64, v: Vendor) -> Option<OpId> {
    let out = h.to(t);
    let signin = out.iter().find_map(|e| match *e {
        Effect::ReadSignIn(op, w) if w == v => Some(op),
        _ => None,
    });
    let rest: Vec<Effect> = out.into_iter().filter(|e| e.starts() != signin).collect();
    h.answer_all(&rest, &[Tool::Claude]);
    signin
}

/// Signs in with `t` and returns the request.
fn request(h: &mut H, op: OpId, v: Vendor, t: &str) -> OpId {
    let out = h.ev(Event::SignIn(op, v, token(t)));
    let [Effect::Request(req, w)] = out[..] else {
        panic!("{out:?}")
    };
    assert_eq!(w, v);
    req
}

#[test]
fn t14_good_answer_sets_limits_ring_and_clears_the_reason() {
    let mut h = allowed();
    let s = pass_at(&mut h, 8_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "t");
    h.ev(Event::Answer(req, Vendor::Claude, answer(500, None, None)));
    assert_eq!(
        h.st.usage[&Vendor::Claude].reason,
        Some(Reason::Answered(500))
    );
    assert_eq!(
        Reason::Answered(500).text(Vendor::Claude),
        "Claude answered 500"
    );
    assert_eq!(h.logs, vec![("claude", 500)]);
    // The pass has ended; 5 minutes later the next sign-in, a good answer.
    let s = pass_at(&mut h, 308_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "t");
    h.t = 309_000;
    h.ev(Event::Answer(
        req,
        Vendor::Claude,
        answer(200, None, Some(vec![limit(42.0)])),
    ));
    let u = &h.st.usage[&Vendor::Claude];
    assert_eq!((u.reason, u.limits.len()), (None, 1));
    assert_eq!(
        h.facts.last(),
        Some(&Fact::Card(CardFact::AiRings(vec![RingView {
            tool: "claude",
            percent: Some(42.0),
            stale: false,
        }])))
    );
    // A later 500 keeps the numbers; after 10 minutes they are stale.
    let s = pass_at(&mut h, 609_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "t");
    h.ev(Event::Answer(req, Vendor::Claude, answer(500, None, None)));
    assert_eq!(h.st.usage[&Vendor::Claude].limits.len(), 1);
    assert_eq!(h.logs, vec![("claude", 500)], "same number: logged once");
    let s = pass_at(&mut h, 909_000, Vendor::Claude).unwrap();
    h.ev(Event::SignIn(s, Vendor::Claude, SignInResult::Absent));
    let Some(Fact::Card(CardFact::AiRings(r))) = h
        .facts
        .iter()
        .rev()
        .find(|f| matches!(f, Fact::Card(CardFact::AiRings(_))))
    else {
        panic!()
    };
    assert!(
        r[0].stale && r[0].percent == Some(42.0),
        "never set to 0 by staleness"
    );
    // A JSON object without limits: Anthropic goes back to the estimate.
    let s = pass_at(&mut h, 1_209_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "t");
    h.ev(Event::Answer(
        req,
        Vendor::Claude,
        answer(200, None, Some(vec![])),
    ));
    assert!(h.st.usage[&Vendor::Claude].limits.is_empty());
}

#[test]
fn t14_anthropic_401_reads_the_sign_in_once_more_in_the_same_pass() {
    let mut h = allowed();
    let s = pass_at(&mut h, 8_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "old");
    let out = h.ev(Event::Answer(req, Vendor::Claude, answer(401, None, None)));
    let [Effect::ReadSignIn(s2, Vendor::Claude)] = out[..] else {
        panic!("{out:?}")
    };
    assert_eq!(h.st.phase, Phase::Passing, "the new read joins the pass");
    // The same token again: no second request, final.
    assert!(
        h.ev(Event::SignIn(s2, Vendor::Claude, token("old")))
            .is_empty()
    );
    assert_eq!(
        h.st.usage[&Vendor::Claude].reason,
        Some(Reason::Invalid(401))
    );
    assert_eq!(
        Reason::Invalid(401).text(Vendor::Claude),
        "Sign-in no longer valid · run claude once"
    );
    assert_eq!(h.st.phase, Phase::Idle);
    // Next time: a new token gets a second request; a second 401 is final.
    let s = pass_at(&mut h, 308_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "a");
    let out = h.ev(Event::Answer(req, Vendor::Claude, answer(401, None, None)));
    let [Effect::ReadSignIn(s2, _)] = out[..] else {
        panic!()
    };
    let req = request(&mut h, s2, Vendor::Claude, "b");
    assert!(
        h.ev(Event::Answer(req, Vendor::Claude, answer(401, None, None)))
            .is_empty()
    );
    assert_eq!(
        h.st.usage[&Vendor::Claude].reason,
        Some(Reason::Invalid(401))
    );
}

#[test]
fn t14_refusals_wait_5_5_5_8_15_and_retry_after_wins() {
    let mut h = allowed();
    let mut t = 8_000;
    for (i, wait) in [5u64, 5, 5, 8, 15, 15].into_iter().enumerate() {
        let s = pass_at(&mut h, t, Vendor::Copilot).expect("sign-in due");
        let req = request(&mut h, s, Vendor::Copilot, "t");
        let status = if i % 2 == 0 { 429 } else { 403 };
        h.ev(Event::Answer(
            req,
            Vendor::Copilot,
            answer(status, None, None),
        ));
        assert_eq!(
            h.st.gates[&Vendor::Copilot].next,
            Mono(t + wait * 60_000),
            "refusal {i}"
        );
        assert_eq!(
            h.st.usage[&Vendor::Copilot].reason,
            Some(Reason::TooOften(status))
        );
        // Not before the wait.
        if wait > 5 {
            assert!(pass_at(&mut h, t + 300_000, Vendor::Copilot).is_none());
        }
        t += wait * 60_000;
    }
    // A longer Retry-After wins; a 200 sets the count back.
    let s = pass_at(&mut h, t, Vendor::Copilot).unwrap();
    let req = request(&mut h, s, Vendor::Copilot, "t");
    h.ev(Event::Answer(
        req,
        Vendor::Copilot,
        answer(429, Some(3600), None),
    ));
    assert_eq!(h.st.gates[&Vendor::Copilot].next, Mono(t + 3_600_000));
    t += 3_600_000;
    let s = pass_at(&mut h, t, Vendor::Copilot).unwrap();
    let req = request(&mut h, s, Vendor::Copilot, "t");
    h.ev(Event::Answer(
        req,
        Vendor::Copilot,
        answer(200, None, Some(vec![])),
    ));
    let g = h.st.gates[&Vendor::Copilot];
    assert_eq!((g.refusals, g.next), (0, Mono(t + 300_000)));
    assert_eq!(h.st.usage[&Vendor::Copilot].reason, Some(Reason::NoQuotas));
    // Claude's 403 is not a refusal.
    let s = pass_at(&mut h, t + 300_000, Vendor::Claude).unwrap();
    let req = request(&mut h, s, Vendor::Claude, "t");
    h.ev(Event::Answer(req, Vendor::Claude, answer(403, None, None)));
    assert_eq!(h.st.gates[&Vendor::Claude].refusals, 0);
}

#[test]
fn sign_in_reasons_and_their_log_numbers() {
    let mut h = allowed();
    let out = h.to(8_000);
    for e in &out {
        match *e {
            Effect::ReadSignIn(op, Vendor::Claude) => {
                h.ev(Event::SignIn(
                    op,
                    Vendor::Claude,
                    SignInResult::Reason(Reason::NotSignedIn),
                ));
            }
            Effect::ReadSignIn(op, Vendor::Cursor) => {
                h.ev(Event::SignIn(
                    op,
                    Vendor::Cursor,
                    SignInResult::Token {
                        token: Zeroizing::new("x".into()),
                        expired: true,
                        account: None,
                    },
                ));
            }
            Effect::ReadSignIn(op, Vendor::Copilot) => {
                assert!(
                    h.ev(Event::SignIn(op, Vendor::Copilot, SignInResult::Absent))
                        .is_empty()
                );
            }
            _ => {}
        }
    }
    assert_eq!(h.logs, vec![("claude", 1), ("cursor", 2)]);
    assert_eq!(h.st.usage[&Vendor::Copilot].reason, None);
    assert_eq!(
        Reason::Expired.text(Vendor::Cursor),
        "Sign-in expired · open Cursor once to renew it"
    );
    assert_eq!(Reason::Offline.number(), 3);
    assert_eq!(Reason::Keyring.number(), 6);
    assert_eq!(
        Reason::Invalid(404).text(Vendor::Copilot),
        "Sign-in no longer valid · sign in to Copilot in your editor"
    );
    // Switching off wipes the runs; a late answer is dropped.
    h.ev(Event::Switch(false));
    assert!(h.st.runs.is_empty());
}

// ---- Step 6 and 7: log merge, estimate (T12), Codex limits (T15) ----

/// 2026-12-27 00:00 UTC in wall ms.
const DAY0: i64 = 1_798_329_600_000;
const H_MS: i64 = 3_600_000;

fn claude(id: &str, at: &str, tokens: (u32, u32, u32, u32)) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-12-27T{at}:00Z","message":{{"id":"{id}","stop_reason":"end_turn","usage":{{"input_tokens":{},"cache_creation_input_tokens":{},"cache_read_input_tokens":{},"output_tokens":{}}}}}}}"#,
        tokens.0, tokens.1, tokens.2, tokens.3
    )
}

fn delta(path: &str, from_start: bool, lines: Vec<String>) -> LogDelta {
    LogDelta {
        path: path.into(),
        written: DAY0 + 11 * H_MS,
        subagent: false,
        from_start,
        lines,
    }
}

/// One pass at 11:00 on 2026-12-27 where `tool`'s logs answer with `deltas` and everything else with nothing.
fn log_pass(h: &mut H, tool: Tool, deltas: Vec<LogDelta>, gone: Vec<String>) {
    let t = h.t + 60_000;
    let out = h.to(t);
    let mut rest = Vec::new();
    let mut deltas = Some(deltas);
    for e in out {
        match e {
            Effect::ReadLogs(op, tl) if tl == tool => {
                h.ev(Event::LogsRead(
                    op,
                    tl,
                    deltas.take().unwrap(),
                    gone.clone(),
                ));
            }
            e => rest.push(e),
        }
    }
    let more = h.answer_all(&rest, &[tool]);
    h.answer_all(&more, &[tool]);
}

fn at_eleven() -> H {
    let mut h = allowed();
    h.wall0 = DAY0 + 11 * H_MS - 8_000;
    h
}

fn last_rings(h: &H) -> Vec<RingView> {
    h.facts
        .iter()
        .rev()
        .find_map(|f| match f {
            Fact::Card(CardFact::AiRings(r)) => Some(r.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn t12_estimate_from_claude_lines_ai1() {
    let mut h = at_eleven();
    let lines = vec![
        claude("a", "09:20", (100, 20, 999, 30)),
        claude("b", "10:00", (300, 0, 0, 0)),
        claude("c", "16:30", (1000, 0, 0, 0)),
    ];
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, lines)],
        vec![],
    );
    let e = h.st.estimate(h.wall0 + h.t as i64).unwrap();
    assert_eq!((e.tokens, e.busiest), (450, 1000));
    assert_eq!(e.percent, 0.0); // 450 / 2,000,000
    assert_eq!(e.reset, Some(wall_ticks(DAY0 + 14 * H_MS)));
    let r = last_rings(&h);
    assert_eq!(r.len(), 1);
    assert_eq!(
        (r[0].tool, r[0].percent, r[0].stale),
        ("claude", Some(0.0), false)
    );
}

#[test]
fn claude_log_alone_gives_0_and_gone_removes_it() {
    let mut h = at_eleven();
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, vec![])],
        vec![],
    );
    let e = h.st.estimate(h.wall0 + h.t as i64).unwrap();
    assert_eq!((e.percent, e.reset), (0.0, None));
    log_pass(&mut h, Tool::Claude, vec![], vec!["/c/1.jsonl".into()]);
    assert!(h.st.estimate(h.wall0 + h.t as i64).is_none());
    assert!(last_rings(&h).is_empty());
}

#[test]
fn reread_replaces_and_known_id_replaces_tokens() {
    let mut h = at_eleven();
    let big = |id: &str, n| claude(id, "10:30", (n, 0, 0, 0));
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, vec![big("a", 3_000_000)])],
        vec![],
    );
    // A later line with the same id replaces its tokens (last numbers, first time).
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta(
            "/c/1.jsonl",
            false,
            vec![claude("a", "10:50", (1_000_000, 0, 0, 0))],
        )],
        vec![],
    );
    let now = h.wall0 + h.t as i64;
    assert_eq!(h.st.estimate(now).unwrap().tokens, 1_000_000);
    // From the start: data emptied first, never doubled.
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, vec![big("a", 1_000_000)])],
        vec![],
    );
    let e = h.st.estimate(h.wall0 + h.t as i64).unwrap();
    assert_eq!((e.tokens, e.percent), (1_000_000, 50.0));
    let LogData::Claude(l) = &h.st.logs["/c/1.jsonl"].data else {
        panic!()
    };
    assert_eq!(l.entries.len(), 1);
}

#[test]
fn over_512_ids_empties_ids_but_keeps_entries() {
    let mut l = ClaudeLog::default();
    for i in 0..=MAX_IDS {
        l.apply(&claude(&format!("m{i}"), "10:00", (1, 0, 0, 0)));
    }
    assert_eq!((l.entries.len(), l.ids.len()), (513, 0));
    // The id is forgotten: the same id makes a new entry.
    l.apply(&claude("m0", "10:00", (1, 0, 0, 0)));
    assert_eq!(l.entries.len(), 514);
}

#[test]
fn anthropic_answer_replaces_the_estimate_ring() {
    let mut h = at_eleven();
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, vec![])],
        vec![],
    );
    h.st.usage.entry(Vendor::Claude).or_default().limits = vec![limit(42.0)];
    h.st.usage.get_mut(&Vendor::Claude).unwrap().reported = Some(Mono(h.t));
    log_pass(&mut h, Tool::Claude, vec![], vec![]);
    let r = last_rings(&h);
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].tool, r[0].percent), ("claude", Some(42.0)));
}

fn codex(at: &str, pct: u32) -> String {
    format!(
        r#"{{"timestamp":"2026-12-27T{at}:00Z","payload":{{"type":"token_count","rate_limits":{{"primary":{{"used_percent":{pct},"window_minutes":300,"resets_in_seconds":7200}}}}}}}}"#
    )
}

#[test]
fn t15_newest_codex_report_wins_and_goes_stale_after_15_minutes() {
    let mut h = at_eleven();
    log_pass(
        &mut h,
        Tool::Codex,
        vec![
            delta("/x/new.jsonl", true, vec![codex("10:55", 30)]),
            delta("/x/old.jsonl", true, vec![codex("10:40", 90)]),
        ],
        vec![],
    );
    let r = last_rings(&h);
    assert_eq!(
        (r[0].tool, r[0].percent, r[0].stale),
        ("codex", Some(30.0), false)
    );
    // 11:10 passed: 15 minutes after 10:55, the percentage kept.
    h.wall0 += 10 * 60_000;
    log_pass(&mut h, Tool::Codex, vec![], vec![]);
    let r = last_rings(&h);
    assert_eq!((r[0].percent, r[0].stale), (Some(30.0), true));
}

#[test]
fn logs_older_than_7_days_are_dropped_and_stop_here_forgets() {
    let mut h = at_eleven();
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta("/c/1.jsonl", true, vec![])],
        vec![],
    );
    h.wall0 += 8 * 24 * H_MS;
    log_pass(&mut h, Tool::Claude, vec![], vec![]);
    assert!(h.st.logs.is_empty());
    let fresh = LogDelta {
        written: h.wall0 + h.t as i64,
        ..delta("/x/1", true, vec![codex("10:55", 5)])
    };
    log_pass(&mut h, Tool::Codex, vec![fresh], vec![]);
    assert_eq!(h.st.logs.len(), 1);
    h.ev(Event::StopHere);
    assert!(h.st.logs.is_empty());
}

// ---- Step 7: tokens of 24 hours (AI-009, T17) ----

#[test]
fn t17_tokens_of_24_hours() {
    let mut st = at_eleven().st;
    let now = DAY0 + 11 * H_MS;
    let t = "2026-12-27T10:00:00Z";
    let old = "2026-12-25T10:00:00Z";
    let gem = |id: &str, at: &str, n: u32| {
        format!(r#"{{"type":"gemini","timestamp":"{at}","id":"{id}","tokens":{{"total":{n}}}}}"#)
    };
    let a = gem("a", t, 110);
    let set = format!(
        r#"{{"$set":{{"messages":[{a},{}]}}}}"#,
        gem("old", old, 9999)
    );
    st.merge(
        Tool::Gemini,
        vec![
            delta("/g/s.json", true, vec![format!(r#"{{"messages":[{a}]}}"#)]),
            delta("/g/s.jsonl", true, vec![a.clone(), set]),
            delta(
                "/g/t.json",
                true,
                vec![format!(r#"{{"messages":[{}]}}"#, gem("b", t, 20))],
            ),
        ],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Gemini, now), 130);
    st.merge(
        Tool::Gemini,
        vec![delta("/g/s.jsonl", false, vec![gem("c", t, 13)])],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Gemini, now), 143);
    // The 25-hour line and a line in the future do not count.
    st.merge(
        Tool::Gemini,
        vec![delta(
            "/g/u.jsonl",
            true,
            vec![
                gem("d", "2026-12-26T10:00:00Z", 5),
                gem("e", "2026-12-27T12:00:00Z", 7),
            ],
        )],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Gemini, now), 143);

    let ag = |step: u32, kind: &str, src: &str, status: &str, inp: u32| {
        format!(
            r#"{{"step_index":{step},"source":"{src}","type":"{kind}","status":"{status}","created_at":"{t}","input_tokens":{inp},"cache_read_tokens":72,"output_tokens":19}}"#
        )
    };
    let step1 = ag(1, "PLANNER_RESPONSE", "MODEL", "DONE", 40);
    let lines = vec![
        ag(0, "USER_INPUT", "USER_EXPLICIT", "DONE", 0),
        step1.clone(),
        step1.clone(),
        ag(2, "PLANNER_RESPONSE", "MODEL", "RUNNING", 999),
    ];
    st.merge(
        Tool::Antigravity,
        vec![delta("/a/x.jsonl", true, lines.clone())],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Antigravity, now), 131);
    let mut again = lines;
    again[3] = ag(2, "PLANNER_RESPONSE", "MODEL", "DONE", 908);
    st.merge(
        Tool::Antigravity,
        vec![delta("/a/x.jsonl", true, again.clone())],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Antigravity, now), 1130);
    // A reread from the start does not double.
    st.merge(
        Tool::Antigravity,
        vec![delta("/a/x.jsonl", true, again)],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Antigravity, now), 1130);

    let cp = |id: &str| {
        format!(
            r#"{{"type":"session.usage_record","timestamp":"{t}","id":"{id}","data":{{"usage":{{"inputTokens":500,"outputTokens":40,"cacheReadTokens":100,"accounting":{{"usageId":"stable"}}}}}}}}"#
        )
    };
    let prompt = format!(r#"{{"type":"user.message","timestamp":"{t}","id":"p","data":{{}}}}"#);
    st.merge(
        Tool::Copilot,
        vec![
            delta("/p/1/events.jsonl", true, vec![prompt, cp("x")]),
            delta("/p/2/events.jsonl", true, vec![cp("y")]),
        ],
        vec![],
    );
    assert_eq!(st.tokens_24h(Tool::Copilot, now), 540);

    let pi = vec![
        format!(
            r#"{{"type":"message","timestamp":"{t}","id":"1","message":{{"role":"assistant","usage":{{"totalTokens":150}}}}}}"#
        ),
        format!(
            r#"{{"type":"compaction","timestamp":"{t}","id":"2","usage":{{"totalTokens":90}}}}"#
        ),
    ];
    st.merge(Tool::Pi, vec![delta("/pi/s.jsonl", true, pi)], vec![]);
    assert_eq!(st.tokens_24h(Tool::Pi, now), 240);
}

// ---- AI-010 sessions (T18), Codex tokens, AiWorking, Cursor summary, Antigravity follow-ups ----

fn claude_tool(name: &str, input: &str) -> String {
    format!(
        r#"{{"type":"assistant","cwd":"C:\\x\\Holm","timestamp":"2026-12-27T10:59:00Z","message":{{"id":"m1","stop_reason":"tool_use","content":[{{"type":"tool_use","name":"{name}","input":{input}}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#
    )
}

fn working(h: &H) -> Option<bool> {
    h.facts.iter().rev().find_map(|f| match f {
        Fact::Card(CardFact::AiWorking(w)) => Some(*w),
        _ => None,
    })
}

#[test]
fn t18_sessions_at_work_ai2_ai4() {
    let mut h = at_eleven();
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta(
            "/c/a.jsonl",
            true,
            vec![claude_tool(
                "mcp__srv__search_docs",
                r#"{"command":"npm test -- --watch=false --reporter dot --bail 1 --verbose"}"#,
            )],
        )],
        vec![],
    );
    let s = h.st.sessions(h.wall0 + h.t as i64);
    assert_eq!(s.len(), 1, "{s:?}");
    // AI2: the step of the mcp tool, cut to 40 units in the command.
    assert_eq!(
        s[0].step,
        "search_docs: npm test -- --watch=false --reporter do…"
    );
    assert_eq!(s[0].project, "Holm");
    // The Claude ring is there and its session is at work.
    assert_eq!(working(&h), Some(true));

    // AI4 through the core: Codex's call, newest first.
    let mut cx = delta(
        "/x/r.jsonl",
        true,
        vec![r#"{"payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"npm test\"]}"}}"#.into()],
    );
    cx.written += 1;
    log_pass(&mut h, Tool::Codex, vec![cx], vec![]);
    let s = h.st.sessions(h.wall0 + h.t as i64);
    assert_eq!(
        (s[0].tool, s[0].step.as_str(), s[0].project.as_str()),
        (Tool::Codex, "shell: bash -lc npm test", "A session")
    );

    // The turn ended: not at work.
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta(
            "/c/a.jsonl",
            false,
            vec![claude("m2", "10:59", (1, 0, 0, 1))],
        )],
        vec![],
    );
    assert!(
        h.st.sessions(h.wall0 + h.t as i64)
            .iter()
            .all(|s| s.tool != Tool::Claude)
    );
    assert_eq!(working(&h), Some(false));
}

#[test]
fn sessions_stop_after_5_minutes_and_subagents_are_none() {
    let mut h = at_eleven();
    let mut sub = delta(
        "/c/sub.jsonl",
        true,
        vec![claude_tool("Bash", r#"{"command":"ls"}"#)],
    );
    sub.subagent = true;
    log_pass(&mut h, Tool::Claude, vec![sub], vec![]);
    assert!(h.st.sessions(h.wall0 + h.t as i64).is_empty());
    log_pass(
        &mut h,
        Tool::Claude,
        vec![delta(
            "/c/a.jsonl",
            true,
            vec![r#"{"type":"user","message":{"content":"hi"}}"#.into()],
        )],
        vec![],
    );
    let w = DAY0 + 11 * H_MS;
    assert_eq!(h.st.sessions(w)[0].step, "Thinking");
    assert_eq!(h.st.sessions(w + 5 * 60_000).len(), 1);
    assert!(h.st.sessions(w + 5 * 60_000 + 1).is_empty());
}

#[test]
fn codex_tokens_are_the_totals_of_5_hours() {
    let mut h = at_eleven();
    let tc = |n: u32| {
        format!(
            r#"{{"payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":{n}}}}}}}}}"#
        )
    };
    let mut old = delta("/x/old.jsonl", true, vec![tc(500)]);
    old.written -= 5 * H_MS + 1;
    log_pass(
        &mut h,
        Tool::Codex,
        vec![
            delta("/x/a.jsonl", true, vec![tc(100), tc(300)]),
            delta("/x/b.jsonl", true, vec![tc(40)]),
            old,
        ],
        vec![],
    );
    assert_eq!(h.st.codex_tokens_5h(DAY0 + 11 * H_MS), 340);
}

/// Runs a pass and signs Cursor in with an account; returns the period request.
fn cursor_request(h: &mut H, t: u64) -> OpId {
    let s = pass_at(h, t, Vendor::Cursor).unwrap();
    let out = h.ev(Event::SignIn(
        s,
        Vendor::Cursor,
        SignInResult::Token {
            token: Zeroizing::new("a.b.c".into()),
            expired: false,
            account: Some("user_1".into()),
        },
    ));
    let [Effect::Request(req, Vendor::Cursor)] = out[..] else {
        panic!("{out:?}")
    };
    req
}

#[test]
fn cursor_summary_follow_up_and_its_reasons() {
    let mut h = allowed();
    // A good answer without numbers asks the summary; its 401 reason is shown.
    let req = cursor_request(&mut h, 8_000);
    let out = h.ev(Event::Answer(
        req,
        Vendor::Cursor,
        answer(200, None, Some(vec![])),
    ));
    let [Effect::CursorSummary(sum)] = out[..] else {
        panic!("{out:?}")
    };
    h.ev(Event::Answer(sum, Vendor::Cursor, answer(401, None, None)));
    let r = h.st.usage[&Vendor::Cursor].reason.unwrap();
    assert_eq!(
        r.text(Vendor::Cursor),
        "Sign-in no longer valid · open Cursor once"
    );

    // A first 403 keeps its reason even if the summary has no numbers.
    let req = cursor_request(&mut h, 8_000 + 5 * 60_000);
    let out = h.ev(Event::Answer(req, Vendor::Cursor, answer(403, None, None)));
    let [Effect::CursorSummary(sum)] = out[..] else {
        panic!("{out:?}")
    };
    h.ev(Event::Answer(sum, Vendor::Cursor, answer(200, None, None)));
    assert_eq!(
        h.st.usage[&Vendor::Cursor].reason,
        Some(Reason::Invalid(403))
    );

    // Limits from the summary: no reason at all.
    let req = cursor_request(&mut h, 8_000 + 10 * 60_000);
    let out = h.ev(Event::Answer(req, Vendor::Cursor, HttpOutcome::Offline));
    let [Effect::CursorSummary(sum)] = out[..] else {
        panic!("{out:?}")
    };
    h.ev(Event::Answer(
        sum,
        Vendor::Cursor,
        answer(200, None, Some(vec![limit(12.0)])),
    ));
    assert_eq!(h.st.usage[&Vendor::Cursor].reason, None);
    assert_eq!(h.st.usage[&Vendor::Cursor].limits[0].percent, 12.0);

    // A 429 asks no summary.
    let req = cursor_request(&mut h, 8_000 + 15 * 60_000);
    let out = h.ev(Event::Answer(req, Vendor::Cursor, answer(429, None, None)));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(
        h.st.usage[&Vendor::Cursor].reason,
        Some(Reason::TooOften(429))
    );
}

#[test]
fn cursor_without_account_asks_no_summary() {
    let mut h = allowed();
    let s = pass_at(&mut h, 8_000, Vendor::Cursor).unwrap();
    let out = h.ev(Event::SignIn(s, Vendor::Cursor, token("a.b.c")));
    let [Effect::Request(req, _)] = out[..] else {
        panic!()
    };
    let out = h.ev(Event::Answer(
        req,
        Vendor::Cursor,
        answer(200, None, Some(vec![])),
    ));
    assert!(out.is_empty());
    assert_eq!(h.st.usage[&Vendor::Cursor].reason, Some(Reason::NoQuotas));
}

/// Runs a pass at `t` and answers everything but the desktop app, whose op is returned.
fn desktop_at(h: &mut H, t: u64) -> Option<OpId> {
    let out = h.to(t);
    let d = out.iter().find_map(|e| match *e {
        Effect::AskDesktop(op) => Some(op),
        _ => None,
    });
    let rest: Vec<Effect> = out.into_iter().filter(|e| e.starts() != d).collect();
    let more = h.answer_all(&rest, &[Tool::Antigravity]);
    h.answer_all(&more, &[Tool::Antigravity]);
    d
}

#[test]
fn t30_desktop_then_agy_follow_ups() {
    let mut h = allowed();
    // A good desktop answer: no agy, and no desktop again for 5 minutes.
    let d = desktop_at(&mut h, 8_000).unwrap();
    let out = h.ev(Event::DesktopDone(d, AgAnswer::Limits(vec![limit(40.0)])));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(h.st.antigravity.limits[0].percent, 40.0);
    assert!(desktop_at(&mut h, 68_000).is_none());
    // Due again after 5 minutes; refused: agy runs, and the log gets 8 once.
    let d = desktop_at(&mut h, 8_000 + 300_000).unwrap();
    let out = h.ev(Event::DesktopDone(d, AgAnswer::Fail(AgFail::Refused)));
    let [Effect::RunAgy(agy)] = out[..] else {
        panic!("{out:?}")
    };
    assert!(h.logs.contains(&("antigravity", 8)));
    // A second pass while agy runs starts no second agy.
    let d = desktop_at(&mut h, 8_000 + 360_000).unwrap();
    let out = h.ev(Event::DesktopDone(d, AgAnswer::Fail(AgFail::Refused)));
    assert!(out.is_empty(), "{out:?}");
    h.ev(Event::AgyDone(agy, AgAnswer::Fail(AgFail::Failed)));
    assert!(h.logs.contains(&("antigravity", 9)));
    // The old limits are kept after failures.
    assert_eq!(h.st.antigravity.limits[0].percent, 40.0);
    // agy_next is 1 minute after a failure.
    let d = desktop_at(&mut h, 8_000 + 420_000).unwrap();
    let out = h.ev(Event::DesktopDone(d, AgAnswer::Fail(AgFail::NotHere)));
    let [Effect::RunAgy(agy)] = out[..] else {
        panic!("{out:?}")
    };
    h.ev(Event::AgyDone(agy, AgAnswer::Limits(vec![limit(55.0)])));
    assert_eq!(h.st.antigravity.limits[0].percent, 55.0);
    // After agy's success it waits 5 minutes.
    let d = desktop_at(&mut h, 8_000 + 480_000).unwrap();
    let out = h.ev(Event::DesktopDone(d, AgAnswer::Fail(AgFail::NotHere)));
    assert!(out.is_empty(), "{out:?}");
}

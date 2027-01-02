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
        };
        h.run(Input::System(&SystemEvent::Started));
        h
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.t),
            wall: Wall(self.t as i64),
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
                Effect::ReadLogs(op, t) => self.ev(Event::LogsRead(op, t)),
                Effect::ReadSignIn(op, v) => self.ev(Event::SignIn(op, v, SignInResult::Absent)),
                Effect::Request(op, v) => self.ev(Event::Answer(op, v, HttpOutcome::Offline)),
                Effect::AskDesktop(op) => self.ev(Event::DesktopDone(op)),
                _ => Vec::new(),
            });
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
    h.ev(Event::LogsRead(hung, Tool::Codex));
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

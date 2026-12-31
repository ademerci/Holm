//! The core part of `first-start.md` *Tests*: kinds of start, the permit table and the order at `Open` and
//! `Ending`, with fake disk answers and a fake clock (one test per table row).

use super::*;
use crate::common::{Ops, Out};
use crate::facts::AreaId;
use holm_base::msg::{Now, Seed, Wall};

struct H {
    s: State,
    ops: Ops,
    now: Now,
}

#[derive(Default, Debug)]
struct R {
    own: Vec<Effect>,
    sys: Vec<SystemEffect>,
    facts: Vec<Fact>,
    timers: Vec<(TimerKey, bool)>,
}

impl H {
    fn new() -> Self {
        Self {
            s: State::default(),
            ops: Ops::default(),
            now: Now {
                mono: Mono(100),
                wall: Wall(1_000_000),
            },
        }
    }
    fn at(&mut self, ms: u64) -> &mut Self {
        self.now.mono = Mono(ms);
        self
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> R {
        let mut ctx = Ctx::new(AreaId::Data, self.now, Seed([0; 32]), &mut self.ops);
        self.s.handle(&mut ctx, input);
        let (e, t, f) = ctx.into_parts();
        let mut r = R::default();
        for x in e {
            match x {
                Out::Own(x) => r.own.push(x),
                Out::System(s) => r.sys.push(s),
            }
        }
        r.timers = t.into_iter().map(|(k, d)| (k, d.is_some())).collect();
        r.facts = f;
        r
    }
    fn ev(&mut self, e: Event) -> R {
        self.run(Input::Own(e))
    }
    fn begin(&mut self, kind: StartKind, permit: PermitState) -> R {
        self.ev(Event::Began {
            kind,
            permit,
            retry_claim: false,
            newest_backup: None,
        })
    }
    fn quiet_over(&mut self) -> R {
        self.at(QUIET_MS);
        self.run(Input::Timer(TimerKey::QuietOver))
    }
}

fn backup_op(r: &R) -> OpId {
    r.own
        .iter()
        .find_map(|e| match e {
            Effect::Backup(op) => Some(*op),
            _ => None,
        })
        .expect("a backup")
}

#[test]
fn same_is_open_at_once_and_tidies() {
    let mut h = H::new();
    let r = h.begin(StartKind::Same, PermitState::Open);
    assert!(matches!(r.own[..], [Effect::FirstTidy(_)]));
    assert!(r.facts.contains(&Fact::PermitOpen));
    assert!(
        h.quiet_over().own.is_empty(),
        "Same: QuietOver does nothing"
    );
}

#[test]
fn new_and_new_version_open_after_the_quiet_time_without_backup() {
    for k in [StartKind::New, StartKind::NewVersion] {
        let mut h = H::new();
        let r = h.begin(k, PermitState::Quiet);
        assert!(r.own.is_empty(), "nothing in the quiet time");
        assert_eq!(r.timers, vec![(TimerKey::QuietOver, true)]);
        assert_eq!(h.quiet_over().own, vec![Effect::OpenPermit]);
    }
}

#[test]
fn take_over_backs_up_then_opens() {
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    let r = h.quiet_over();
    assert_eq!(h.s.permit, PermitState::BackingUp);
    let op = backup_op(&r);
    let r = h.ev(Event::BackupDone(op, "backup-before-3.0.0".into()));
    assert_eq!(r.own, vec![Effect::OpenPermit]);
    assert_eq!(h.s.newest_backup.as_deref(), Some("backup-before-3.0.0"));
    let r = h.ev(Event::PermitChanged(PermitState::Open));
    let tidy = match r.own[..] {
        [Effect::FirstTidy(op)] => op,
        _ => panic!("{r:?}"),
    };
    let moved = vec![("id".to_string(), "Later/x".to_string())];
    let r = h.ev(Event::TidyDone(tidy, moved.clone()));
    assert_eq!(r.facts, vec![Fact::TidyDone(moved)]);
}

#[test]
fn a_failed_backup_retries_every_ten_minutes_and_says_so() {
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    let op = backup_op(&h.quiet_over());
    let r = h.ev(Event::BackupFailed(op, BackupCause::NoSpace));
    assert!(r.own.is_empty(), "no write without a backup");
    assert_eq!(r.timers, vec![(TimerKey::BackupRetry, true)]);
    assert_eq!(h.s.notice, Some(Notice::BackupFailed(BackupCause::NoSpace)));
    assert_eq!(h.s.permit, PermitState::BackingUp);
    let op2 = backup_op(&h.run(Input::Timer(TimerKey::BackupRetry)));
    assert_ne!(op, op2);
    h.ev(Event::BackupDone(op2, "backup-before-3.0.0".into()));
    assert_eq!(h.s.notice, None, "the message goes when a later try works");
}

#[test]
fn unknown_waits_for_kind_decided() {
    let mut h = H::new();
    h.begin(StartKind::Unknown, PermitState::Quiet);
    assert!(h.quiet_over().own.is_empty());
    let r = h.ev(Event::KindDecided(StartKind::TakeOver));
    backup_op(&r);
    // Decided inside the quiet time: nothing until QuietOver.
    let mut h = H::new();
    h.begin(StartKind::Unknown, PermitState::Quiet);
    assert!(h.ev(Event::KindDecided(StartKind::New)).own.is_empty());
    assert_eq!(h.quiet_over().own, vec![Effect::OpenPermit]);
}

#[test]
fn never_stays_and_retries_the_claim() {
    let mut h = H::new();
    let r = h.ev(Event::Began {
        kind: StartKind::TakeOver,
        permit: PermitState::Never,
        retry_claim: true,
        newest_backup: None,
    });
    assert!(r.timers.contains(&(TimerKey::LockRetry, true)));
    assert!(h.quiet_over().own.is_empty(), "Never stays");
    let r = h.run(Input::Timer(TimerKey::LockRetry));
    assert!(matches!(r.sys[..], [SystemEffect::RetryClaim(_)]));
    let r = h.run(Input::System(&SystemEvent::ClaimResult(
        OpId(1),
        Claim::Unsure,
    )));
    assert_eq!(r.timers, vec![(TimerKey::LockRetry, true)]);
    let r = h.run(Input::System(&SystemEvent::ClaimResult(
        OpId(2),
        Claim::Owner,
    )));
    assert_eq!(r.own, vec![Effect::Rejoin]);
    // Nothing is written at the end of a Never run.
    let r = h.run(Input::System(&SystemEvent::Ending {
        reason: EndReason::Quit,
    }));
    assert!(r.own.is_empty());
}

#[test]
fn woken_opens_settings() {
    let mut h = H::new();
    assert_eq!(h.ev(Event::Woken).facts, vec![Fact::OpenSettings]);
}

#[test]
fn ending_while_backing_up_backs_up_then_opens() {
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    h.quiet_over();
    let r = h.run(Input::System(&SystemEvent::Ending {
        reason: EndReason::Quit,
    }));
    assert!(matches!(r.own[..], [Effect::Backup(_), Effect::OpenPermit]));
    // Not at the end of a session.
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    h.quiet_over();
    let r = h.run(Input::System(&SystemEvent::Ending {
        reason: EndReason::SessionEnd,
    }));
    assert!(r.own.is_empty());
    // Quiet: nothing.
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    let r = h.run(Input::System(&SystemEvent::Ending {
        reason: EndReason::Quit,
    }));
    assert!(r.own.is_empty());
}

#[test]
fn a_dead_disk_thread_goes_quiet_and_rejoins() {
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    h.quiet_over();
    let died = SystemEvent::WorkerDied {
        worker: WorkerId::Disk,
        ops: vec![],
    };
    let r = h.run(Input::System(&died));
    assert_eq!(h.s.permit, PermitState::Quiet);
    assert!(r.timers.contains(&(TimerKey::BackupRetry, false)));
    let r = h.run(Input::System(&SystemEvent::WorkerBack(WorkerId::Disk)));
    assert_eq!(r.own, vec![Effect::Rejoin]);
    // KindDecided after Rejoin: the backup again (step 5 finds a finished one).
    backup_op(&h.ev(Event::KindDecided(StartKind::TakeOver)));
    // Ending with no PermitChanged since the death: Rejoin, Backup, OpenPermit.
    let r = h.run(Input::System(&SystemEvent::Ending {
        reason: EndReason::Quit,
    }));
    assert!(matches!(
        r.own[..],
        [Effect::Rejoin, Effect::Backup(_), Effect::OpenPermit]
    ));
}

#[test]
fn a_late_answer_of_an_old_backup_is_ignored() {
    let mut h = H::new();
    h.begin(StartKind::TakeOver, PermitState::Quiet);
    let op = backup_op(&h.quiet_over());
    h.run(Input::System(&SystemEvent::WorkerDied {
        worker: WorkerId::Disk,
        ops: vec![op],
    }));
    assert!(h.ev(Event::BackupDone(op, "x".into())).own.is_empty());
}

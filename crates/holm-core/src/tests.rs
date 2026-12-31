//! The *Tests* of `events-and-effects.md` that the core can prove alone: fake `Now`, fixed `Seed`, no sleep.

use super::*;
use common::{Claim, Ctx};
use holm_base::msg::Wall;
use scheduler::{Due, Scheduler};

fn at(mono: u64) -> Now {
    Now {
        mono: Mono(mono),
        wall: Wall(1_700_000_000_000 + mono as i64),
    }
}
const SEED: Seed = Seed([7; 32]);

fn claim(op: OpId) -> Event {
    Event::System(SystemEvent::ClaimResult(op, Claim::Owner))
}

fn died(worker: WorkerId, ops: Vec<OpId>) -> Event {
    Event::System(SystemEvent::WorkerDied { worker, ops })
}

fn restart(w: WorkerId) -> Effect {
    Effect::System(SystemEffect::RestartWorker(w))
}

#[test]
fn late_answer_after_cancel_changes_nothing_and_counts_once() {
    let mut core = Core::new();
    let op = core.start_op(AreaId::Data);
    let mut ctx: Ctx<data::Effect, data::TimerKey> =
        Ctx::new(AreaId::Data, at(0), SEED, &mut core.ops);
    ctx.cancel(op);
    let (effects, _, _) = ctx.into_parts();
    assert_eq!(effects, vec![Out::System(SystemEffect::Cancel(op))]);
    assert_eq!(core.live_ops(), 0);
    assert!(core.handle(claim(op), at(1), SEED).is_empty());
    assert_eq!(core.late_answers(), 1);
}

#[test]
fn final_answer_removes_entry_before_the_area() {
    let mut core = Core::new();
    let op = core.start_op(AreaId::Data);
    core.handle(claim(op), at(1), SEED);
    assert_eq!((core.live_ops(), core.late_answers()), (0, 0));
    core.handle(claim(op), at(2), SEED);
    assert_eq!(core.late_answers(), 1);
}

#[test]
fn unknown_op_from_a_fresh_core_is_dropped() {
    let mut core = Core::new();
    assert!(core.handle(claim(OpId(42)), at(0), SEED).is_empty());
    assert_eq!(core.late_answers(), 1);
}

#[test]
fn op_ids_start_at_one_and_grow() {
    let mut core = Core::new();
    assert_eq!(core.start_op(AreaId::Data), OpId(1));
    assert_eq!(core.start_op(AreaId::Look), OpId(2));
}

#[test]
fn worker_died_splits_ops_by_area_and_restarts_after_pauses() {
    let mut core = Core::new();
    let a = core.start_op(AreaId::Data);
    let b = core.start_op(AreaId::Look);
    let gone = OpId(99);
    let split = core.split(vec![a, b, gone]);
    assert_eq!(split[&AreaId::Data], vec![a]);
    assert_eq!(split[&AreaId::Look], vec![b]);
    assert_eq!(split.len(), 2);
    assert_eq!(core.live_ops(), 0);

    let mut core = Core::new();
    let a = core.start_op(AreaId::Data);
    let b = core.start_op(AreaId::Look);
    // First death: at once.
    let out = core.handle(died(WorkerId::Disk, vec![a, b]), at(0), SEED);
    assert_eq!(out, vec![restart(WorkerId::Disk)]);
    assert_eq!(core.live_ops(), 0);
    // Later deaths: 2, 4, 8, 16, 32, 60, 60 s.
    let mut t = 1_000;
    for pause in [2u64, 4, 8, 16, 32, 60, 60] {
        assert!(
            core.handle(died(WorkerId::Disk, vec![]), at(t), SEED)
                .is_empty()
        );
        assert_eq!(core.wake(at(t)), Some(Mono(t + pause * 1000 + pause * 100)));
        assert!(core.take_due(at(t + pause * 1000 - 1)).is_empty());
        let due = core.take_due(at(t + pause * 1000));
        assert_eq!(
            due,
            vec![TimerKey::System(system::TimerKey::Restart(WorkerId::Disk))]
        );
        let out = core.handle(Event::Timer(due[0]), at(t + pause * 1000), SEED);
        assert_eq!(out, vec![restart(WorkerId::Disk)]);
        t += pause * 1000 + 1_000;
    }
    // Ten minutes without a death reset the count.
    t += system::RESET_MS;
    assert_eq!(
        core.handle(died(WorkerId::Disk, vec![]), at(t), SEED),
        vec![restart(WorkerId::Disk)]
    );
    // Job and Session are started on demand: never restarted.
    assert!(
        core.handle(died(WorkerId::Job, vec![]), at(t), SEED)
            .is_empty()
    );
    assert!(
        core.handle(died(WorkerId::Session, vec![]), at(t), SEED)
            .is_empty()
    );
}

#[test]
fn timer_disarmed_by_an_earlier_timer_of_the_batch_is_dropped() {
    let mut core = Core::new();
    let k1 = TimerKey::System(system::TimerKey::Restart(WorkerId::Disk));
    let k2 = TimerKey::System(system::TimerKey::Restart(WorkerId::Media));
    core.sched.arm(k1, Due::mono(Mono(10), 0));
    core.sched.arm(k2, Due::mono(Mono(20), 0));
    assert_eq!(core.take_due(at(30)), vec![k1, k2]);
    assert_eq!(
        core.handle(Event::Timer(k1), at(30), SEED),
        vec![restart(WorkerId::Disk)]
    );
    core.sched.disarm(&k2); // what the handler of k1 would do
    assert!(core.handle(Event::Timer(k2), at(30), SEED).is_empty());
    // Armed anew in the batch: also dropped.
    core.sched.arm(k1, Due::mono(Mono(10), 0));
    core.take_due(at(30));
    core.sched.arm(k1, Due::mono(Mono(500), 0));
    assert!(core.handle(Event::Timer(k1), at(30), SEED).is_empty());
    // A timer never taken by take_due is dropped too.
    assert!(core.handle(Event::Timer(k2), at(30), SEED).is_empty());
}

#[test]
fn overlapping_windows_fire_in_one_wake_up() {
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(1, Due::mono(Mono(1_000), 500));
    s.arm(2, Due::mono(Mono(1_200), 100));
    assert_eq!(s.wake(at(0)), Some(Mono(1_300)));
    assert_eq!(s.take_due(at(1_300)), vec![1, 2]);
    assert_eq!(s.wake(at(1_300)), None);
}

#[test]
fn an_entry_never_fires_early() {
    // A fixed pseudo-random walk instead of a property crate: no new dependency.
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = |m: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % m
    };
    for _ in 0..500 {
        let mut s: Scheduler<u64> = Scheduler::default();
        let mut ats = BTreeMap::new();
        for k in 0..8 {
            let a = rnd(100_000);
            if rnd(2) == 0 {
                s.arm(k, Due::mono(Mono(a), rnd(5_000)));
            } else {
                s.arm(k, Due::every(Mono(a), 1 + rnd(20_000), rnd(2_000)));
            }
            ats.insert(k, a);
        }
        let mut now = 0;
        for _ in 0..20 {
            now += rnd(20_000);
            let before: BTreeMap<u64, u64> = ats.clone();
            for k in s.take_due(at(now)) {
                assert!(
                    before[&k] <= now,
                    "key {k} at {} fired at {now}",
                    before[&k]
                );
            }
            for (k, a) in ats.iter_mut() {
                if let Some(Due::Every { at: m, .. }) = s.get(k) {
                    *a = m.0;
                } else if s.get(k).is_none() {
                    *a = u64::MAX;
                }
            }
        }
    }
}

#[test]
fn repeating_entry_after_three_hours_fires_once() {
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(1, Due::every(Mono(60_000), 60_000, 0));
    let now = 60_000 + 3 * 3_600_000 + 123;
    assert_eq!(s.take_due(at(now)), vec![1]);
    assert!(s.take_due(at(now)).is_empty());
    let Some(Due::Every { at: next, .. }) = s.get(&1) else {
        panic!("still armed")
    };
    assert!(next.0 > now && next.0 - now <= 60_000);
}

#[test]
fn first_wake_after_sleep_fires_past_alarm_and_repeat_once() {
    let mut s: Scheduler<u8> = Scheduler::default();
    let n0 = at(0);
    s.arm(1, Due::wall(Wall(n0.wall.0 + 3_600_000), 0)); // alarm in an hour
    s.arm(2, Due::every(Mono(600_000), 600_000, 0));
    // Mono counts sleep: 5 hours slept, wall moved alike.
    let after = at(5 * 3_600_000);
    let mut due = s.take_due(after);
    due.sort();
    assert_eq!(due, vec![1, 2]);
    assert!(s.take_due(after).is_empty());
    assert!(s.get(&1).is_none());
}

#[test]
fn zone_change_then_clock_changed_rearms_local_time_once() {
    // The area computes the instant of a local 09:00 with the offset and re-arms on ClockChanged.
    let local_nine = |offset_min: i64| Wall(9 * 3_600_000 - offset_min * 60_000);
    let start = Now {
        mono: Mono(0),
        wall: Wall(0),
    };
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(1, Due::wall(local_nine(60), 0)); // zone +1 h: 08:00 UTC
    // Zone changed to +2 h; ClockChanged: the area arms again (replaces the entry).
    s.arm(1, Due::wall(local_nine(120), 0)); // 07:00 UTC
    assert_eq!(s.len(), 1);
    let at7 = Now {
        mono: Mono(7 * 3_600_000),
        wall: Wall(7 * 3_600_000),
    };
    assert_eq!(s.wake(start), Some(Mono(7 * 3_600_000)));
    assert_eq!(s.take_due(at7), vec![1]);
    let at8 = Now {
        mono: Mono(8 * 3_600_000),
        wall: Wall(8 * 3_600_000),
    };
    assert!(s.take_due(at8).is_empty());
}

#[test]
fn wall_entry_follows_a_clock_set_back() {
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(1, Due::wall(Wall(10_000), 0));
    // Wall clock set back by an hour: the instant has not come yet.
    let now = Now {
        mono: Mono(20_000),
        wall: Wall(10_000 - 3_600_000),
    };
    assert!(s.take_due(now).is_empty());
    assert_eq!(s.wake(now), Some(Mono(20_000 + 3_600_000)));
}

#[test]
fn arm_twice_with_one_key_keeps_one_entry() {
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(1, Due::mono(Mono(5), 0));
    s.arm(1, Due::mono(Mono(50), 0));
    assert_eq!(s.len(), 1);
    assert!(s.take_due(at(10)).is_empty());
    s.disarm(&9); // no entry: nothing happens
    assert_eq!(s.len(), 1);
}

#[test]
fn due_keys_come_by_at_then_by_key() {
    let mut s: Scheduler<u8> = Scheduler::default();
    s.arm(3, Due::mono(Mono(10), 0));
    s.arm(1, Due::mono(Mono(20), 0));
    s.arm(2, Due::mono(Mono(10), 0));
    s.arm(0, Due::wall(Wall(at(0).wall.0 + 15), 0));
    assert_eq!(s.take_due(at(30)), vec![2, 3, 0, 1]);
}

#[test]
fn every_fact_is_heard_and_a_circle_is_caught() {
    for f in Fact::all() {
        assert!(!f.hearers().is_empty(), "{f:?} has no hearer");
    }
    assert_eq!(Fact::SettingsChanged.hearers()[0], AreaId::Data);
}

#[test]
#[should_panic(expected = "fact depth")]
fn a_fact_circle_ends_the_call_in_development_builds() {
    let mut core = Core::new();
    let mut facts = VecDeque::from([(Fact::Echo, 1)]);
    core.facts(&mut facts, at(0), SEED, &mut Vec::new());
}

#[test]
fn data_is_first_for_started_ending_and_disk_back() {
    let order: Vec<AreaId> = AreaId::data_first().collect();
    assert_eq!(order[0], AreaId::Data);
    assert_eq!(order.len(), AreaId::ALL.len());
    assert_eq!(order[1], AreaId::System);
}

#[test]
fn ending_flushes_then_exits_last_and_disarms_all() {
    let mut core = Core::new();
    core.start_op(AreaId::Data);
    core.sched.arm(
        TimerKey::System(system::TimerKey::Restart(WorkerId::Disk)),
        Due::mono(Mono(10_000), 0),
    );
    let out = core.handle(
        Event::System(SystemEvent::Ending {
            reason: EndReason::Quit,
        }),
        at(0),
        SEED,
    );
    let n = out.len();
    assert_eq!(out[n - 1], Effect::System(SystemEffect::Exit { code: 0 }));
    assert_eq!(out[n - 2], Effect::Data(data::Effect::Flush));
    assert!(matches!(
        out[n - 3],
        Effect::System(SystemEffect::Log(Log::Diag {
            what: "late-answers",
            ..
        }))
    ));
    assert!(core.timers().is_empty());
    assert_eq!(core.live_ops(), 0);
    // Events after Ending change nothing and are not counted.
    assert!(core.handle(claim(OpId(1)), at(1), SEED).is_empty());
    assert!(
        core.handle(died(WorkerId::Disk, vec![]), at(1), SEED)
            .is_empty()
    );
    assert_eq!(core.late_answers(), 0);
}

#[test]
fn ending_with_lock_lost_has_no_flush_and_no_window_exits_with_one() {
    let mut core = Core::new();
    let out = core.handle(
        Event::System(SystemEvent::Ending {
            reason: EndReason::LockLost,
        }),
        at(0),
        SEED,
    );
    assert!(!out.contains(&Effect::Data(data::Effect::Flush)));
    assert_eq!(
        out.last(),
        Some(&Effect::System(SystemEffect::Exit { code: 0 }))
    );
    let mut core = Core::new();
    let out = core.handle(
        Event::System(SystemEvent::Ending {
            reason: EndReason::NoWindow,
        }),
        at(0),
        SEED,
    );
    assert_eq!(
        out.last(),
        Some(&Effect::System(SystemEffect::Exit { code: 1 }))
    );
}

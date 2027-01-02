//! Core tests of `streams-and-calls.md` for the call table: scripted links, cards and devices with a fake clock.

use super::*;
use crate::common::{Now, Ops, Out, Seed, SystemEffect};
use crate::facts::AreaId;
use crate::scheduler::Time;
use std::collections::BTreeMap;

struct H {
    st: State,
    ops: Ops,
    t: u64,
    timers: BTreeMap<TimerKey, u64>,
    out: Vec<Effect>,
    cancelled: Vec<OpId>,
}

fn ana() -> Friend {
    Friend {
        key: vec![5; 91],
        name: "Ana".into(),
    }
}

impl H {
    fn new() -> Self {
        let mut h = H {
            st: State::default(),
            ops: Ops::default(),
            t: 1_000_000,
            timers: BTreeMap::new(),
            out: Vec::new(),
            cancelled: Vec::new(),
        };
        h.ev(Event::PermitOpen(true));
        h.ev(Event::Identity {
            key: vec![3; 91],
            held: true,
        });
        h
    }
    fn run(&mut self, input: Input<'_, Event, TimerKey>) -> Vec<Effect> {
        let now = Now {
            mono: Mono(self.t),
            wall: Wall(self.t as i64),
        };
        let mut c = Ctx::new(AreaId::Calls, now, Seed([7; 32]), &mut self.ops);
        self.st.handle(&mut c, input);
        let (eff, timers, _) = c.into_parts();
        for (k, d) in timers {
            match d {
                Some(Due::Once {
                    at: Time::Mono(m), ..
                }) => {
                    self.timers.insert(k, m.0);
                }
                Some(Due::Once {
                    at: Time::Wall(w), ..
                }) => {
                    self.timers.insert(k, w.0 as u64);
                }
                Some(Due::Every { at, .. }) => {
                    self.timers.insert(k, at.0);
                }
                None => {
                    self.timers.remove(&k);
                }
            }
        }
        let mut own = Vec::new();
        for e in eff {
            match e {
                Out::Own(e) => own.push(e),
                Out::System(SystemEffect::Cancel(op)) => self.cancelled.push(op),
                Out::System(_) => {}
            }
        }
        self.out.extend(own.clone());
        own
    }
    fn ev(&mut self, e: Event) -> Vec<Effect> {
        self.run(Input::Own(e))
    }
    /// Moves the clock by `ms`, firing due timers (an `Every` fires once).
    fn wait(&mut self, ms: u64) -> Vec<Effect> {
        let t = self.t + ms;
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
    /// The core forgets the op of a final answer; so does this harness.
    fn ended(&mut self, op: OpId, end: LinkEnd) -> Vec<Effect> {
        let out = self.ev(Event::LinkEnded { op, end });
        self.ops.forget(op);
        out
    }
    fn start_op(out: &[Effect]) -> OpId {
        out.iter()
            .find_map(|e| match e {
                Effect::Start { op, .. } => Some(*op),
                _ => None,
            })
            .expect("a Start")
    }
    /// Calls Ana up to `Met`; returns the link op and the card id.
    fn ringing_out(&mut self) -> (OpId, u32) {
        let out = self.ev(Event::CallFriend(ana()));
        let post = out
            .iter()
            .find_map(|e| match e {
                Effect::SendNote { post, .. } => Some(*post),
                _ => None,
            })
            .unwrap();
        let id = card_id(&out, CardKind::CallWait);
        let out = self.ev(Event::PostAnswer {
            post,
            answer: PostAnswer::Posted,
        });
        let op = H::start_op(&out);
        self.ev(Event::LinkPhase {
            op,
            phase: Phase::Met,
        });
        (op, id)
    }
    /// A call from Ana rings; returns the callee link op and the ringing card id.
    fn ringing_in(&mut self, secret: u8, sound: bool) -> (OpId, u32) {
        let out = self.ev(Event::CallNote {
            from: ana(),
            age_s: 1,
            secret: vec![secret; 16],
            ticket: 9,
        });
        let id = card_id(&out, CardKind::Call);
        let out = self.ev(Event::CardShown {
            kind: CardKind::Call,
            id,
            sound,
        });
        (H::start_op(&out), id)
    }
    fn in_call(&mut self) -> (OpId, OpId) {
        let (op, _) = self.ringing_out();
        let out = self.ev(Event::LinkPhase {
            op,
            phase: Phase::Answer(CallAnswer::Accepted),
        });
        let audio = out
            .iter()
            .find_map(|e| match e {
                Effect::OpenCallDevices(a, d, _) if d.len() == 2 => Some(*a),
                _ => None,
            })
            .unwrap();
        (op, audio)
    }
}

fn card_id(out: &[Effect], kind: CardKind) -> u32 {
    out.iter()
        .find_map(|e| match e {
            Effect::Card(c) if c.kind == kind => Some(c.id),
            _ => None,
        })
        .expect("a card")
}

fn titles(out: &[Effect]) -> Vec<String> {
    out.iter()
        .filter_map(|e| match e {
            Effect::Card(c) => Some(c.title.clone()),
            Effect::Popout { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn facts(out: &[Effect], f: &CallFact) -> usize {
    out.iter()
        .filter(|e| matches!(e, Effect::Fact(x) if x == f))
        .count()
}

fn sends(out: &[Effect], op: OpId) -> Vec<Send> {
    out.iter()
        .filter_map(|e| match e {
            Effect::Send { op: o, what } if *o == op => Some(*what),
            _ => None,
        })
        .collect()
}

#[test]
fn cal_012_call_accepted_and_hang_up_while_ringing() {
    let mut h = H::new();
    let out = h.ev(Event::CallFriend(ana()));
    assert_eq!(titles(&out), ["Calling Ana…"]);
    assert_eq!(facts(&out, &CallFact::CallsBusy(true)), 1);
    let (op, id) = {
        let post = out
            .iter()
            .find_map(|e| match e {
                Effect::SendNote { post, .. } => Some(*post),
                _ => None,
            })
            .unwrap();
        let out = h.ev(Event::PostAnswer {
            post,
            answer: PostAnswer::Posted,
        });
        assert!(out.iter().any(|e| matches!(e, Effect::Card(c) if c.line == "Their notch rings once the call reaches it")));
        assert!(out.iter().any(|e| matches!(
            e,
            Effect::Start {
                link: Link::Call(Role::Caller),
                wait_ms: 60_000,
                ..
            }
        )));
        (H::start_op(&out), card_id(&out, CardKind::CallWait))
    };
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Met,
    });
    assert_eq!(titles(&out), ["Ringing Ana…"]);
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Answer(CallAnswer::Accepted),
    });
    assert!(out.contains(&Effect::CardDone(CardKind::CallWait, id)));
    assert!(out.iter().any(|e| matches!(e, Effect::CreateCallWindow(_))));
    assert_eq!(facts(&out, &CallFact::CallStarted), 1);
    assert_eq!(facts(&out, &CallFact::CallsBusy(false)), 1);

    // Hang up while ringing sends End and shows "Call cancelled".
    let mut h = H::new();
    let (op, id) = h.ringing_out();
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::CallWait,
        id,
        button: 1,
    });
    assert_eq!(sends(&out, op), [Send::End]);
    assert_eq!(titles(&out), ["Call cancelled"]);
    assert_eq!(facts(&out, &CallFact::CallsRunning(false)), 1);
}

#[test]
fn c3_no_answer_in_60_s_sends_end_and_paces() {
    let mut h = H::new();
    let (op, _) = h.ringing_out();
    let out = h.wait(60_000);
    assert_eq!(sends(&out, op), [Send::End]);
    assert_eq!(titles(&out), ["Ana didn't answer"]);
    assert_eq!(facts(&out, &CallFact::SaveHolm3), 1);
    // CAL-031: the pause after a no holds the next call back.
    let out = h.ev(Event::CallFriend(ana()));
    assert!(titles(&out)[0].starts_with("You can call Ana again in "));
}

#[test]
fn m2_nobody_came_texts() {
    let mut h = H::new();
    let out = h.ev(Event::CallFriend(ana()));
    let post = out
        .iter()
        .find_map(|e| match e {
            Effect::SendNote { post, .. } => Some(*post),
            _ => None,
        })
        .unwrap();
    let op = H::start_op(&h.ev(Event::PostAnswer {
        post,
        answer: PostAnswer::Posted,
    }));
    let out = h.ended(
        op,
        LinkEnd::NobodyCame {
            reached_relay: false,
        },
    );
    assert_eq!(titles(&out), ["Couldn't call Ana"]);
    assert!(out.iter().any(
        |e| matches!(e, Effect::Card(c) if c.line == "Error HM-R01" && c.hide_ms == Some(10_000))
    ));
}

#[test]
fn cal_013_chime_only_outside_quiet_hours_and_45_s_declines() {
    let mut h = H::new();
    h.ev(Event::QuietHours(true));
    let (op, _) = h.ringing_in(1, true);
    assert!(!h.out.contains(&Effect::Chime));
    let out = h.wait(45_000);
    assert_eq!(facts(&out, &CallFact::TakeDecline), 1);
    assert_eq!(facts(&out, &CallFact::OfferDeclined(ana().key)), 1);
    assert_eq!(titles(&out), ["Missed call from Ana"]);
    let out = h.ev(Event::DeclineGranted(true));
    assert_eq!(sends(&out, op), [Send::Answer(Some(0x02))]);

    let mut h = H::new();
    let (_, _) = h.ringing_in(2, true);
    assert!(h.out.contains(&Effect::Chime));
    assert!(h.timers.contains_key(&TimerKey::Ring));
}

#[test]
fn cal_014_busy_in_a_call_and_c6_order() {
    let mut h = H::new();
    h.in_call();
    let out = h.ev(Event::CallNote {
        from: Friend {
            key: vec![9; 91],
            name: "Bo".into(),
        },
        age_s: 0,
        secret: vec![4; 16],
        ticket: 1,
    });
    assert!(out.contains(&Effect::Done(1)));
    assert_eq!(facts(&out, &CallFact::TakeDecline), 1);
    let out = h.ev(Event::DeclineGranted(true));
    assert!(out.iter().any(|e| matches!(
        e,
        Effect::Start {
            link: Link::AutoNo(0x01),
            ..
        }
    )));

    // Beam off comes before busy: `02`.
    let mut h = H::new();
    h.ev(Event::Beam(false));
    h.ev(Event::Busy(true));
    h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![4; 16],
        ticket: 1,
    });
    let out = h.ev(Event::DeclineGranted(true));
    assert!(out.iter().any(|e| matches!(
        e,
        Effect::Start {
            link: Link::AutoNo(0x02),
            ..
        }
    )));

    // The ringing card refused: `02`.
    let mut h = H::new();
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![4; 16],
        ticket: 1,
    });
    let id = card_id(&out, CardKind::Call);
    h.ev(Event::CardRefused {
        kind: CardKind::Call,
        id,
    });
    let out = h.ev(Event::DeclineGranted(true));
    assert!(out.iter().any(|e| matches!(
        e,
        Effect::Start {
            link: Link::AutoNo(0x02),
            ..
        }
    )));
}

#[test]
fn c6_places_are_returned_and_refused_places_send_nothing() {
    let mut h = H::new();
    h.in_call();
    for s in [4u8, 5] {
        h.ev(Event::CallNote {
            from: Friend {
                key: vec![s; 91],
                name: "X".into(),
            },
            age_s: 0,
            secret: vec![s; 16],
            ticket: 1,
        });
    }
    let a = H::start_op(&h.ev(Event::DeclineGranted(true)));
    let out = h.ev(Event::DeclineGranted(false));
    assert!(!out.iter().any(|e| matches!(e, Effect::Start { .. })));
    let out = h.ended(a, LinkEnd::Clean);
    assert_eq!(facts(&out, &CallFact::ReturnDecline), 1);
    assert_eq!(facts(&h.out, &CallFact::ReturnDecline), 1);
}

#[test]
fn cal_015_missed_call_when_the_caller_hangs_up() {
    let mut h = H::new();
    let (op, _) = h.ringing_in(1, false);
    let out = h.ended(op, LinkEnd::Clean);
    let card = out
        .iter()
        .find_map(|e| match e {
            Effect::Card(c) => Some(c.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(card.title, "Missed call from Ana");
    assert_eq!(card.hide_ms, Some(10_000));
    assert_eq!(card.buttons, ["OK"]);
    assert_eq!(facts(&out, &CallFact::OfferDeclined(ana().key)), 0);
    // Over at once: a new call rings.
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![2; 16],
        ticket: 2,
    });
    card_id(&out, CardKind::Call);
}

#[test]
fn accept_opens_window_at_accept_sent() {
    let mut h = H::new();
    let (op, id) = h.ringing_in(1, false);
    let out = h.ev(Event::CardAnswered {
        kind: CardKind::Call,
        id,
        button: 1,
    });
    assert_eq!(sends(&out, op), [Send::Answer(None)]);
    assert!(
        !out.iter()
            .any(|e| matches!(e, Effect::CreateCallWindow(_) | Effect::OpenCallDevices(..)))
    );
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::AcceptSent,
    });
    assert!(out.iter().any(|e| matches!(e, Effect::CreateCallWindow(_))));
    // The link lost before AcceptSent would have been "Couldn't reach".
    let mut h = H::new();
    let (op, id) = h.ringing_in(1, false);
    h.ev(Event::CardAnswered {
        kind: CardKind::Call,
        id,
        button: 1,
    });
    assert_eq!(titles(&h.ended(op, LinkEnd::Lost)), ["Couldn't reach Ana"]);
}

#[test]
fn cal_001_cancel_guard_after_accept_click() {
    let mut h = H::new();
    h.ev(Event::Identity {
        key: vec![3; 91],
        held: true,
    });
    // An accept on another card (Beam's) sets the guard too: here, a ringing call accepted first.
    let (op_in, id_in) = h.ringing_in(1, false);
    h.ev(Event::CardAnswered {
        kind: CardKind::Call,
        id: id_in,
        button: 1,
    });
    h.ended(op_in, LinkEnd::Lost);
    let out = h.ev(Event::CallFriend(ana()));
    let id = card_id(&out, CardKind::CallWait);
    // Within 600 ms of the click: nothing.
    assert!(
        h.ev(Event::CardAnswered {
            kind: CardKind::CallWait,
            id,
            button: 1
        })
        .iter()
        .all(|e| !matches!(e, Effect::Card(_)))
    );
    h.wait(600);
    assert_eq!(
        titles(&h.ev(Event::CardAnswered {
            kind: CardKind::CallWait,
            id,
            button: 1
        })),
        ["Call cancelled"]
    );
}

#[test]
fn cal_019_camera_off_and_on_and_state() {
    let mut h = H::new();
    let (op, audio) = h.in_call();
    // No State before microphone and speakers answered.
    assert!(sends(&h.out, op).is_empty());
    h.ev(Event::CallDevice(
        audio,
        Device::Microphone,
        DeviceAnswer::Opened,
    ));
    let out = h.ev(Event::CallDevice(
        audio,
        Device::Speakers,
        DeviceAnswer::Opened,
    ));
    assert_eq!(
        sends(&out, op),
        [Send::State {
            camera: true,
            mic: true
        }]
    );
    let out = h.ev(Event::ToggleCamera);
    assert!(out.contains(&Effect::CloseCallDevices(vec![Device::Camera])));
    assert_eq!(
        sends(&out, op),
        [Send::State {
            camera: false,
            mic: true
        }]
    );
    let out = h.ev(Event::ToggleMic);
    assert_eq!(
        sends(&out, op),
        [Send::State {
            camera: false,
            mic: false
        }]
    );
    let out = h.ev(Event::ToggleCamera);
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::OpenCallDevices(_, d, _) if d == &[Device::Camera]))
    );
}

#[test]
fn s8_state_after_10_s_without_device_answers() {
    let mut h = H::new();
    let (op, _) = h.in_call();
    let out = h.wait(10_000);
    assert_eq!(
        sends(&out, op),
        [Send::State {
            camera: true,
            mic: true
        }]
    );
}

#[test]
fn cal_022_two_missing_devices_are_listed() {
    let mut h = H::new();
    let (_, audio) = h.in_call();
    h.ev(Event::CallDevice(
        audio,
        Device::Microphone,
        DeviceAnswer::Missing,
    ));
    let out = h.ev(Event::CallDevice(
        audio,
        Device::Speakers,
        DeviceAnswer::Blocked,
    ));
    let view = out
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::CallView(v) => Some(v.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        view.lines,
        [
            "Microphone: none found",
            "Speakers: blocked by the system's privacy settings"
        ]
    );
}

#[test]
fn cal_027_call_started_and_ended_once() {
    let mut h = H::new();
    let (op, _) = h.in_call();
    h.wait(65_000);
    let out = h.ended(op, LinkEnd::Clean);
    assert!(titles(&out).contains(&"Ana hung up · 1:05".to_string()));
    assert_eq!(facts(&h.out, &CallFact::CallStarted), 1);
    assert_eq!(facts(&h.out, &CallFact::CallEnded), 1);
    assert!(out.iter().any(|e| matches!(e, Effect::DropCallQueues(_))));
    assert!(
        h.wait(3_000)
            .iter()
            .any(|e| matches!(e, Effect::DestroyWindow(_)))
    );
}

#[test]
fn cal_023_three_tries_then_connection_lost() {
    let mut h = H::new();
    let (mut op, _) = h.in_call();
    // A paired try is a success: State goes first, and the next loss has 3 new tries; `attempt` counts on.
    let out = h.ended(op, LinkEnd::Lost);
    op = H::start_op(&out);
    h.wait(10_000);
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Met,
    });
    assert_eq!(
        sends(&out, op),
        [Send::State {
            camera: true,
            mic: true
        }]
    );
    for n in 1..=3u32 {
        let out = h.ended(op, LinkEnd::Lost);
        assert!(out.iter().any(
            |e| matches!(e, Effect::Start { attempt, wait_ms: 18_000, .. } if *attempt == n + 1)
        ));
        let time = out
            .iter()
            .find_map(|e| match e {
                Effect::CallView(v) => Some(v.time.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(time, format!("Reconnecting ({n}/3)…"));
        op = H::start_op(&out);
    }
    let out = h.ended(
        op,
        LinkEnd::NobodyCame {
            reached_relay: true,
        },
    );
    assert!(titles(&out)[0].starts_with("The connection was lost"));
}

#[test]
fn cal_016_crossing_calls_both_key_orders() {
    // Own key smaller: keep the own call; the held one answers busy once the own is accepted.
    let mut h = H::new();
    let (op, _) = h.ringing_out();
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![8; 16],
        ticket: 3,
    });
    assert!(!out.iter().any(|e| matches!(e, Effect::Card(_))));
    let held = H::start_op(&out);
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Answer(CallAnswer::Accepted),
    });
    assert_eq!(sends(&out, held), [Send::Answer(Some(0x01))]);

    // Own call answered busy (old Holm): the held call is accepted at once, no card.
    let mut h = H::new();
    let (op, _) = h.ringing_out();
    let held = H::start_op(&h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![8; 16],
        ticket: 3,
    }));
    let out = h.ev(Event::LinkPhase {
        op,
        phase: Phase::Answer(CallAnswer::Busy),
    });
    assert_eq!(sends(&out, held), [Send::Answer(None)]);
    assert!(titles(&out).is_empty());

    // Own key larger: give up the own call (End, met) and accept theirs.
    let mut h = H::new();
    h.ev(Event::Identity {
        key: vec![200; 91],
        held: true,
    });
    let (op, _) = h.ringing_out();
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![8; 16],
        ticket: 3,
    });
    let held = H::start_op(&out);
    assert_eq!(sends(&out, op), [Send::End]);
    assert_eq!(sends(&out, held), [Send::Answer(None)]);

    // Busy before their note: 3 s hold, then their note is accepted.
    let mut h = H::new();
    let (op, _) = h.ringing_out();
    h.ev(Event::LinkPhase {
        op,
        phase: Phase::Answer(CallAnswer::Busy),
    });
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![8; 16],
        ticket: 3,
    });
    assert_eq!(sends(&out, H::start_op(&out)), [Send::Answer(None)]);
    // Without their note the hold ends as "is busy".
    let mut h = H::new();
    let (op, _) = h.ringing_out();
    h.ev(Event::LinkPhase {
        op,
        phase: Phase::Answer(CallAnswer::Busy),
    });
    assert_eq!(titles(&h.wait(3_000)), ["Ana is busy"]);
}

#[test]
fn p2_notes_old_short_or_seen_are_dropped_but_heard() {
    let mut h = H::new();
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 31,
        secret: vec![1; 16],
        ticket: 1,
    });
    assert_eq!(facts(&out, &CallFact::CallHeard(ana().key)), 1);
    assert!(!out.iter().any(|e| matches!(e, Effect::Card(_))));
    assert!(
        h.ev(Event::CallNote {
            from: ana(),
            age_s: 0,
            secret: vec![1; 15],
            ticket: 2
        })
        .iter()
        .all(|e| !matches!(e, Effect::Card(_)))
    );
    let (op, _) = h.ringing_in(1, false);
    h.ended(op, LinkEnd::Clean);
    let out = h.ev(Event::CallNote {
        from: ana(),
        age_s: 0,
        secret: vec![1; 16],
        ticket: 3,
    });
    assert!(
        out.iter()
            .all(|e| !matches!(e, Effect::Card(c) if c.kind == CardKind::Call))
    );
}

#[test]
fn p4_friend_removed_or_blocked_ends_the_call() {
    let mut h = H::new();
    let (op, _) = h.in_call();
    let out = h.ev(Event::FriendRemoved(ana().key));
    assert_eq!(sends(&out, op), [Send::End]);
    assert!(titles(&out)[0].starts_with("Call ended"));
    assert_eq!(facts(&out, &CallFact::SaveHolm3), 0);

    let mut h = H::new();
    let (op, _) = h.ringing_in(1, false);
    let out = h.ev(Event::FriendBlocked(ana().key));
    assert!(h.cancelled.contains(&op));
    assert!(!titles(&out).iter().any(|t| t.starts_with("Missed")));
}

#[test]
fn c7_beam_off_while_ringing_declines_02_without_missed_call() {
    let mut h = H::new();
    let (op, _) = h.ringing_in(1, false);
    let out = h.ev(Event::Beam(false));
    assert!(titles(&out).is_empty());
    assert_eq!(
        sends(&h.ev(Event::DeclineGranted(true)), op),
        [Send::Answer(Some(0x02))]
    );
}

#[test]
fn p1_refusals() {
    let mut h = H::new();
    h.in_call();
    assert_eq!(
        titles(&h.ev(Event::CallFriend(ana()))),
        ["You're in a call already"]
    );
    let mut h = H::new();
    h.ev(Event::Beam(false));
    assert_eq!(
        titles(&h.ev(Event::CallFriend(ana()))),
        ["Turn on Beam to call"]
    );
    let mut h = H::new();
    h.ev(Event::Identity {
        key: vec![3; 91],
        held: false,
    });
    assert_eq!(
        facts(&h.ev(Event::CallFriend(ana())), &CallFact::IdentityNeed),
        1
    );
}

#[path = "stream_tests.rs"]
mod stream;

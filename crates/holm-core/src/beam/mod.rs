//! Area `beam` (`transfer.md`): the Desk of `holm-social` wired to the core. Its events go to the Desk, its outputs
//! come back as effects, the question's 60 s is a core timer, and the fact `PermitOpen` opens the gate of R.2.

use crate::common::{Answer, Ctx, Input, OpId};
use crate::facts::Fact;
use crate::scheduler::Due;
use holm_base::msg::Mono;
use holm_social::beam::desk::{self, Desk};
use holm_social::beam::send::{self, Outgoing};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Desk events that name no Session (notes, cards, clipboard, nearby offers, declines).
    Desk(desk::Event),
    /// A worker's answer for the Session or check `op`; the Desk's own number inside is ignored.
    Session(OpId, desk::Event),
    /// S.1: the slot is claimed and the batch is ready; a new `Outgoing` starts under a new op.
    NewSend {
        kind: send::Kind,
        items: u32,
        bytes: u64,
    },
    /// The Session's, pacer's or relay's answer for the send `op`.
    Send(OpId, send::Event),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Desk outputs that name no Session.
    Desk(desk::Out),
    /// A Desk output for the Session or check `op` (its inner number is the Desk's own).
    Session(OpId, desk::Out),
    Send(OpId, send::Out),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    QuestionEnd,
    Pace(OpId),
    OwnRepeat(OpId),
    NoAnswer(OpId),
}

/// The Desk's number inside a Session event, and whether the event is the op's last answer.
fn desk_op(e: &mut desk::Event) -> Option<(&mut u64, bool)> {
    use desk::Event::*;
    match e {
        Met { op }
        | DownloadsFolder { op, .. }
        | FreeSpace { op, .. }
        | PartialSaved { op }
        | Progress { op, .. }
        | Received { op, .. }
        | Asked { op, .. } => Some((op, false)),
        Checked { op, .. } | Ended { op, .. } => Some((op, true)),
        _ => None,
    }
}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match self {
            Event::Session(op, e) => {
                let last = matches!(e, desk::Event::Checked { .. } | desk::Event::Ended { .. });
                Some(Answer { op: *op, last })
            }
            Event::Send(op, _) => Some(Answer {
                op: *op,
                last: false,
            }),
            _ => None,
        }
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match self {
            Effect::Session(op, desk::Out::Start { .. } | desk::Out::Check { .. }) => Some(*op),
            Effect::Send(op, send::Out::Start { .. }) => Some(*op),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub desk: Desk,
    /// Core op → the Desk's own Session number. A Session and its dangerous check are two ops.
    ops: BTreeMap<OpId, u64>,
    /// The Desk's Session number → its Session op.
    sessions: BTreeMap<u64, OpId>,
    pub sends: BTreeMap<OpId, Outgoing>,
}

type C<'a> = Ctx<'a, Effect, TimerKey>;

impl State {
    pub fn handle(&mut self, ctx: &mut Ctx<Effect, TimerKey>, input: Input<'_, Event, TimerKey>) {
        let ev = match input {
            Input::Own(Event::Desk(e)) => e,
            Input::Own(Event::Session(op, mut e)) => {
                let Some(&n) = self.ops.get(&op) else { return };
                let Some((inner, last)) = desk_op(&mut e) else {
                    return;
                };
                *inner = n;
                if last {
                    self.ops.remove(&op);
                    if matches!(e, desk::Event::Ended { .. }) {
                        self.sessions.remove(&n);
                    }
                }
                e
            }
            Input::Own(Event::NewSend { kind, items, bytes }) => {
                let op = ctx.next_op();
                let (o, out) = Outgoing::start(kind, items, bytes);
                self.sends.insert(op, o);
                return self.send_outs(ctx, op, out);
            }
            Input::Own(Event::Send(op, e)) => return self.send(ctx, op, e),
            Input::Timer(TimerKey::Pace(op)) => return self.send(ctx, op, send::Event::Pace),
            Input::Timer(TimerKey::OwnRepeat(op)) => {
                return self.send(ctx, op, send::Event::OwnRepeat);
            }
            Input::Timer(TimerKey::NoAnswer(op)) => {
                return self.send(ctx, op, send::Event::NoAnswer);
            }
            Input::Timer(TimerKey::QuestionEnd) => desk::Event::QuestionEnd,
            Input::Fact(Fact::PermitOpen) => desk::Event::Permit(true),
            _ => return,
        };
        let now = ctx.now.mono.0;
        for o in self.desk.on(now, ev) {
            self.desk_out(ctx, o);
        }
    }

    fn desk_out(&mut self, ctx: &mut C, o: desk::Out) {
        use desk::Out::*;
        let n = match &o {
            ArmQuestion(at) => return ctx.arm(TimerKey::QuestionEnd, Due::mono(Mono(*at), 0)),
            DisarmQuestion => return ctx.disarm(TimerKey::QuestionEnd),
            Start { op, .. } => {
                let id = ctx.next_op();
                self.ops.insert(id, *op);
                self.sessions.insert(*op, id);
                return ctx.emit(Effect::Session(id, o));
            }
            Check { op, .. } => {
                // The check may answer after `Ended`: its own op.
                let id = ctx.next_op();
                self.ops.insert(id, *op);
                return ctx.emit(Effect::Session(id, o));
            }
            Answer { op, .. }
            | Stop(op)
            | Cancel(op)
            | Downloads(op)
            | FreeSpace { op, .. }
            | AddPartial { op, .. } => *op,
            _ => return ctx.emit(Effect::Desk(o)),
        };
        match self.sessions.get(&n) {
            Some(&id) => ctx.emit(Effect::Session(id, o)),
            None => ctx.emit(Effect::Desk(o)), // never met: no worker holds it
        }
    }

    fn send(&mut self, ctx: &mut C, op: OpId, e: send::Event) {
        let Some(o) = self.sends.get_mut(&op) else {
            return;
        };
        let out = o.on(ctx.now.mono.0, e);
        self.send_outs(ctx, op, out);
    }

    fn send_outs(&mut self, ctx: &mut C, op: OpId, out: Vec<send::Out>) {
        let now = ctx.now.mono.0;
        for o in out {
            match o {
                send::Out::ArmPace(at) => ctx.arm(TimerKey::Pace(op), Due::mono(Mono(at), 0)),
                send::Out::ArmOwnRepeat => ctx.arm(
                    TimerKey::OwnRepeat(op),
                    Due::mono(Mono(now + send::OWN_REPEAT), 0),
                ),
                send::Out::ArmNoAnswer => ctx.arm(
                    TimerKey::NoAnswer(op),
                    Due::mono(Mono(now + send::NO_ANSWER), 0),
                ),
                o => ctx.emit(Effect::Send(op, o)),
            }
        }
        if self
            .sends
            .get(&op)
            .is_some_and(|o| o.phase == send::Phase::Ended)
        {
            self.sends.remove(&op);
            ctx.forget(op);
            for k in [
                TimerKey::Pace(op),
                TimerKey::OwnRepeat(op),
                TimerKey::NoAnswer(op),
            ] {
                ctx.disarm(k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{Now, Ops, Seed, Wall};
    use crate::facts::AreaId;
    use desk::{End, From};

    type Made = (
        Vec<crate::common::Out<Effect>>,
        Vec<(TimerKey, Option<Due>)>,
    );

    fn call(s: &mut State, ms: u64, input: Input<'_, Event, TimerKey>) -> Made {
        let mut ops = Ops::default();
        let mut c = Ctx::new(
            AreaId::Beam,
            Now {
                mono: Mono(ms),
                wall: Wall(0),
            },
            Seed([0; 32]),
            &mut ops,
        );
        s.handle(&mut c, input);
        let (e, t, _) = c.into_parts();
        (e, t)
    }

    /// M.7 through the core: a met try shows nothing, the question arms the core timer, its end declines.
    #[test]
    fn question_timer_runs_through_the_core() {
        let mut s = State::default();
        let from = From::Friend {
            key: "K".into(),
            name: "Lena".into(),
        };
        let n = desk::Event::FilesNote {
            from,
            secret: [1; 16],
            sent_at: 0,
            now_wall: 0,
            ticket: 1,
        };
        let (e, _) = call(&mut s, 0, Input::Own(Event::Desk(n)));
        let id = e.iter().find_map(|o| match o {
            crate::common::Out::Own(Effect::Desk(desk::Out::Card(c))) => Some(c.id),
            _ => None,
        });
        let (e, _) = call(
            &mut s,
            0,
            Input::Own(Event::Desk(desk::Event::CardShown {
                id: id.unwrap(),
                sound: false,
            })),
        );
        let op = e
            .iter()
            .find_map(|o| match o {
                crate::common::Out::Own(Effect::Session(op, desk::Out::Start { .. })) => Some(*op),
                _ => None,
            })
            .unwrap();
        let (e, t) = call(
            &mut s,
            1_000,
            Input::Own(Event::Session(op, desk::Event::Met { op: 0 })),
        );
        assert!(e.is_empty() && t.is_empty());
        let offer = holm_wire::transfer::Offer {
            sender: None,
            files: vec![holm_wire::transfer::OfferFile {
                name: Some("a.txt".into()),
                size: 1,
            }],
            text: false,
        };
        let (_, t) = call(
            &mut s,
            2_000,
            Input::Own(Event::Session(op, desk::Event::Asked { op: 0, offer })),
        );
        assert_eq!(
            t,
            vec![(TimerKey::QuestionEnd, Some(Due::mono(Mono(62_000), 0)))]
        );
        let (e, t) = call(&mut s, 62_000, Input::Timer(TimerKey::QuestionEnd));
        assert!(e.contains(&crate::common::Out::Own(Effect::Desk(
            desk::Out::OfferDeclined("K".into())
        ))));
        assert_eq!(t, vec![(TimerKey::QuestionEnd, None)]);
        let (e, _) = call(
            &mut s,
            63_000,
            Input::Own(Event::Session(
                op,
                desk::Event::Ended {
                    op: 0,
                    end: End::Cancelled,
                },
            )),
        );
        assert!(e.is_empty(), "late end after the question closed");
    }

    /// The sender's side through the core: a new op, the 90 s no-Answer timer armed on `Met`, its end forgets the op.
    #[test]
    fn outgoing_runs_on_core_ops() {
        let mut s = State::default();
        let mut ops = Ops::default();
        let go = |s: &mut State, ops: &mut Ops, ms: u64, input| {
            let mut c = Ctx::new(
                AreaId::Beam,
                Now {
                    mono: Mono(ms),
                    wall: Wall(0),
                },
                Seed([0; 32]),
                ops,
            );
            s.handle(&mut c, input);
            let (e, t, _) = c.into_parts();
            (e, t)
        };
        let (e, _) = go(
            &mut s,
            &mut ops,
            0,
            Input::Own(Event::NewSend {
                kind: send::Kind::Code,
                items: 1,
                bytes: 5,
            }),
        );
        let op = e
            .iter()
            .find_map(|o| match o {
                crate::common::Out::Own(Effect::Send(op, _)) => Some(*op),
                _ => None,
            })
            .unwrap();
        assert_eq!(ops.area(op), Some(AreaId::Beam));
        let code = send::Event::Code {
            code: "1-ab-cd".into(),
            copied: true,
        };
        go(&mut s, &mut ops, 0, Input::Own(Event::Send(op, code)));
        let (e, t) = go(
            &mut s,
            &mut ops,
            1_000,
            Input::Own(Event::Send(op, send::Event::Met)),
        );
        assert!(!e.is_empty());
        assert_eq!(
            t,
            vec![(TimerKey::NoAnswer(op), Some(Due::mono(Mono(91_000), 0)))]
        );
        let (e, _) = go(
            &mut s,
            &mut ops,
            91_000,
            Input::Timer(TimerKey::NoAnswer(op)),
        );
        assert!(e.contains(&crate::common::Out::Own(Effect::Send(
            op,
            send::Out::Stop { cancel: false }
        ))));
        assert!(s.sends.is_empty() && ops.area(op).is_none());
    }
}

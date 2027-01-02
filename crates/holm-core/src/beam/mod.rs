//! Area `beam` (`transfer.md`): the Desk of `holm-social` wired to the core. Its events go to the Desk, its outputs
//! come back as effects, the question's 60 s is a core timer, and the fact `PermitOpen` opens the gate of R.2.

use crate::common::{Answer, Ctx, Input, OpId};
use crate::facts::Fact;
use crate::scheduler::Due;
use holm_base::msg::Mono;
use holm_social::beam::desk::{self, Desk};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Desk(desk::Event),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Desk(desk::Out),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {
    QuestionEnd,
}

impl Event {
    // shortcut: the Desk numbers its Sessions itself, not as core `OpId`s; move them to `Ops` when the Session
    // worker is wired to the core's registry.
    pub fn answer(&self) -> Option<Answer> {
        None
    }
    pub fn discard(&self) -> Option<Effect> {
        None
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        None
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub desk: Desk,
}

impl State {
    pub fn handle(&mut self, ctx: &mut Ctx<Effect, TimerKey>, input: Input<'_, Event, TimerKey>) {
        let ev = match input {
            Input::Own(Event::Desk(e)) => e,
            Input::Timer(TimerKey::QuestionEnd) => desk::Event::QuestionEnd,
            Input::Fact(Fact::PermitOpen) => desk::Event::Permit(true),
            _ => return,
        };
        let now = ctx.now.mono.0;
        for o in self.desk.on(now, ev) {
            match o {
                desk::Out::ArmQuestion(at) => {
                    ctx.arm(TimerKey::QuestionEnd, Due::mono(Mono(at), 0))
                }
                desk::Out::DisarmQuestion => ctx.disarm(TimerKey::QuestionEnd),
                o => ctx.emit(Effect::Desk(o)),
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
                crate::common::Out::Own(Effect::Desk(desk::Out::Start { op, .. })) => Some(*op),
                _ => None,
            })
            .unwrap();
        let (e, t) = call(
            &mut s,
            1_000,
            Input::Own(Event::Desk(desk::Event::Met { op })),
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
            Input::Own(Event::Desk(desk::Event::Asked { op, offer })),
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
            Input::Own(Event::Desk(desk::Event::Ended {
                op,
                end: End::Cancelled,
            })),
        );
        assert!(e.is_empty(), "late end after the question closed");
    }
}

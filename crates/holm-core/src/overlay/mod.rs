//! Area `overlay`: its messages are those of its owning document; empty until its package fills them.

use crate::common::{Answer, Ctx, Input, OpId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimerKey {}

impl Event {
    pub fn answer(&self) -> Option<Answer> {
        match *self {}
    }
    pub fn discard(&self) -> Option<Effect> {
        match *self {}
    }
}

impl Effect {
    pub fn starts(&self) -> Option<OpId> {
        match *self {}
    }
}

#[derive(Debug, Default)]
pub struct State;

impl State {
    pub fn handle(&mut self, _ctx: &mut Ctx<Effect, TimerKey>, _input: Input<'_, Event, TimerKey>) {
    }
}

impl State {
    /// Called once after the event and its facts (A.5); `notch-cards.md` and `motion.md` fill it.
    pub fn settle(&mut self, _ctx: &mut Ctx<Effect, TimerKey>) {}
}

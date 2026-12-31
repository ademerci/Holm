//! The two fakes of architecture 6.4 point 1.

use std::collections::VecDeque;
use std::sync::Mutex;

use holm_base::msg::{OpId, WorkerId};

use crate::event::PlatformEvent;
use crate::traits::Platform;
use crate::types::*;

/// Reports every capability as missing and answers every call with `Unsupported`; the app must start and draw with it.
#[derive(Debug, Default)]
pub struct EmptyPlatform;

impl Platform for EmptyPlatform {
    fn capabilities(&self) -> Capabilities {
        Capabilities::all(Capability::Missing("empty platform"))
    }
    fn clear(&self, _: WorkerId) {}
    fn restart(&self, _: WorkerId) {}
    fn cancel(&self, _: OpId) {}
}

/// One call a test reads back: the method name and its arguments as `Debug` text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub name: &'static str,
    pub args: String,
}

/// A backend for tests: it is given capabilities and events, and records every call.
/// A call whose capability is not `Available` answers `Unsupported` (`Limited` still works, A.4).
#[derive(Debug, Default)]
pub struct ScriptedPlatform {
    caps: Mutex<Capabilities>,
    calls: Mutex<Vec<Call>>,
    events: Mutex<VecDeque<PlatformEvent>>,
    worker: Mutex<Option<WorkerId>>,
}

impl ScriptedPlatform {
    pub fn new(caps: Capabilities) -> Self {
        ScriptedPlatform {
            caps: Mutex::new(caps),
            ..Default::default()
        }
    }
    pub fn set_capability(&self, cap: Cap, value: Capability) {
        self.caps.lock().unwrap().set(cap, value);
    }
    /// The thread an accepted call says it went to (none: done at once).
    pub fn answer_with(&self, worker: Option<WorkerId>) {
        *self.worker.lock().unwrap() = worker;
    }
    pub fn push_event(&self, e: PlatformEvent) {
        self.events.lock().unwrap().push_back(e);
    }
    pub fn take_events(&self) -> Vec<PlatformEvent> {
        self.events.lock().unwrap().drain(..).collect()
    }
    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }

    pub(crate) fn record(&self, name: &'static str, args: String, needs: Option<Cap>) -> Done {
        self.calls.lock().unwrap().push(Call { name, args });
        match needs.map(|c| self.caps.lock().unwrap().get(c)) {
            Some(Capability::Missing(_)) => Err(Unsupported),
            _ => Ok(*self.worker.lock().unwrap()),
        }
    }
}

impl Platform for ScriptedPlatform {
    fn capabilities(&self) -> Capabilities {
        self.caps.lock().unwrap().clone()
    }
    fn clear(&self, worker: WorkerId) {
        let _ = self.record("clear", format!("{worker:?}"), None);
    }
    fn restart(&self, worker: WorkerId) {
        let _ = self.record("restart", format!("{worker:?}"), None);
    }
    fn cancel(&self, op: OpId) {
        let _ = self.record("cancel", format!("{op:?}"), None);
    }
}

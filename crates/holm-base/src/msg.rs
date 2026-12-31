//! Shared message types of `docs/design/events-and-effects.md` (*State*, *Not in this document*).

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Milliseconds since the start of the program, from a clock that also counts sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Mono(pub u64);

/// Milliseconds since 1970-01-01 UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Wall(pub i64);

/// The time handed to each call of the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub mono: Mono,
    pub wall: Wall,
}

/// The number of one operation: 64 bits, starts at 1, never reused within one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId(pub u64);

/// 32 random bytes the main thread takes before each call of `handle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed(pub [u8; 32]);

/// The worker threads of part E.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WorkerId {
    SystemEvents,
    Media,
    DBus,
    Keyboard,
    Disk,
    Relay,
    Ntfy,
    Nearby,
    Listener,
    Loopback,
    Job,
    Session,
}

/// The shared wake-up counter: every own worker and the main loop add 1 when a wait ends.
#[derive(Clone, Debug, Default)]
pub struct WakeCounter(Arc<AtomicU64>);

impl WakeCounter {
    pub fn woke(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A queue that keeps at most `cap` items; a push into a full queue drops and returns the oldest.
#[derive(Debug)]
pub struct Bounded<T> {
    cap: usize,
    items: VecDeque<T>,
}

impl<T> Bounded<T> {
    pub fn new(cap: usize) -> Self {
        assert!(cap > 0);
        Self {
            cap,
            items: VecDeque::with_capacity(cap),
        }
    }
    /// Returns the item pushed out, so the pushing worker can release it.
    pub fn push(&mut self, item: T) -> Option<T> {
        let out = if self.items.len() == self.cap {
            self.items.pop_front()
        } else {
            None
        };
        self.items.push_back(item);
        out
    }
    pub fn drain(&mut self) -> impl Iterator<Item = T> + '_ {
        self.items.drain(..)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_bounded_queue_returns_the_oldest() {
        let mut q = Bounded::new(2);
        assert_eq!(q.push(1), None);
        assert_eq!(q.push(2), None);
        assert_eq!(q.push(3), Some(1));
        assert_eq!(q.drain().collect::<Vec<_>>(), vec![2, 3]);
    }

    #[test]
    fn wake_counter_is_shared() {
        let c = WakeCounter::default();
        let d = c.clone();
        d.woke();
        c.woke();
        assert_eq!(c.get(), 2);
    }
}

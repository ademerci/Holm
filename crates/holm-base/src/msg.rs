//! Shared message types of `docs/design/events-and-effects.md` (*State*, *Not in this document*).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

/// What the camera thread calls with each newest frame: top-down BGRA, width, height (`streams-and-calls.md`).
pub type FrameSink = Arc<dyn Fn(&[u8], u32, u32) + Send + Sync>;

/// Microphone blocks: 160 samples, 16 kHz mono 16-bit (10 ms).
pub const MIC_BLOCK: usize = 160;

/// The queues of one call, made by `holm` for a call number and handed to the backend with `OpenCallDevices`
/// (`streams-and-calls.md`, *What the links and threads do by themselves*). The ends share them through `Arc`.
#[derive(Clone)]
pub struct CallQueues {
    pub number: u32,
    /// Filled by the microphone thread with blocks of `MIC_BLOCK` samples.
    pub mic: Arc<Mutex<Bounded<Vec<i16>>>>,
    /// Pieces of the same format for the speakers thread, which applies the 240 ms and 60 ms rules (S.3).
    pub speakers: Arc<Mutex<Bounded<Vec<i16>>>>,
    /// The camera function `holm` puts in; `None` drops the frames.
    pub camera: Option<FrameSink>,
}

impl CallQueues {
    pub fn new(number: u32, camera: Option<FrameSink>) -> Self {
        // shortcut: the sizes are not named by the documents; 8 blocks (80 ms) and 16 pieces (640 ms) hold more than
        // the 240 ms the speakers keep. Change them when `streams-and-calls.md` names sizes.
        Self {
            number,
            mic: Arc::new(Mutex::new(Bounded::new(8))),
            speakers: Arc::new(Mutex::new(Bounded::new(16))),
            camera,
        }
    }
}

impl Default for CallQueues {
    fn default() -> Self {
        Self::new(0, None)
    }
}

impl std::fmt::Debug for CallQueues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CallQueues({})", self.number)
    }
}

impl<T> Bounded<T> {
    pub fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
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
    fn call_queues_share_their_ends() {
        let q = CallQueues::new(7, None);
        let other = q.clone();
        other.mic.lock().unwrap().push(vec![0; MIC_BLOCK]);
        assert_eq!(
            q.mic.lock().unwrap().pop().map(|b| b.len()),
            Some(MIC_BLOCK)
        );
        assert_eq!(format!("{q:?}"), "CallQueues(7)");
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

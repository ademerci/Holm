//! The one scheduler of `events-and-effects.md` part C, generic over the key.

use holm_base::msg::{Mono, Now, Wall};
use std::collections::{BTreeMap, BTreeSet};

/// A due time: monotonic or wall clock. `Every` exists only with `Mono` (rule C.1 to C.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Once {
        at: Time,
        tolerance: u64,
    },
    Every {
        at: Mono,
        period: u64,
        tolerance: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    Mono(Mono),
    Wall(Wall),
}

impl Due {
    pub fn mono(at: Mono, tolerance: u64) -> Self {
        Due::Once {
            at: Time::Mono(at),
            tolerance,
        }
    }
    pub fn wall(at: Wall, tolerance: u64) -> Self {
        Due::Once {
            at: Time::Wall(at),
            tolerance,
        }
    }
    pub fn every(at: Mono, period: u64, tolerance: u64) -> Self {
        assert!(period > 0);
        Due::Every {
            at,
            period,
            tolerance,
        }
    }
    /// `at` as a `Mono` time read with `now` (rule 7; B.3: not below 0).
    fn at(&self, now: Now) -> u64 {
        match *self {
            Due::Once {
                at: Time::Mono(m), ..
            } => m.0,
            Due::Once {
                at: Time::Wall(w), ..
            } => (now.mono.0 as i64).saturating_add(w.0 - now.wall.0).max(0) as u64,
            Due::Every { at, .. } => at.0,
        }
    }
    fn tolerance(&self) -> u64 {
        match *self {
            Due::Once { tolerance, .. } | Due::Every { tolerance, .. } => tolerance,
        }
    }
}

#[derive(Debug)]
pub struct Scheduler<K: Ord + Clone> {
    entries: BTreeMap<K, Due>,
    batch: BTreeSet<K>,
}

impl<K: Ord + Clone> Default for Scheduler<K> {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            batch: BTreeSet::new(),
        }
    }
}

impl<K: Ord + Clone> Scheduler<K> {
    /// Rule 1: replaces any entry with the same key; takes it out of the batch.
    pub fn arm(&mut self, key: K, due: Due) {
        self.batch.remove(&key);
        self.entries.insert(key, due);
    }
    /// Rule 2.
    pub fn disarm(&mut self, key: &K) {
        self.batch.remove(key);
        self.entries.remove(key);
    }
    pub fn disarm_all(&mut self) {
        self.batch.clear();
        self.entries.clear();
    }
    pub fn get(&self, key: &K) -> Option<&Due> {
        self.entries.get(key)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Rule 4: the smallest `at + tolerance`, or none to sleep without a limit.
    pub fn wake(&self, now: Now) -> Option<Mono> {
        self.entries
            .values()
            .map(|d| Mono(d.at(now).saturating_add(d.tolerance())))
            .min()
    }
    /// Rule 5 and 6: every entry with `at <= now`, ordered by `at`, then by key.
    pub fn take_due(&mut self, now: Now) -> Vec<K> {
        let mut due: Vec<(u64, K)> = self
            .entries
            .iter()
            .map(|(k, d)| (d.at(now), k.clone()))
            .filter(|(at, _)| *at <= now.mono.0)
            .collect();
        due.sort();
        for (_, k) in &due {
            let next = match self.entries[k] {
                Due::Every {
                    at,
                    period,
                    tolerance,
                } => {
                    // Missed runs are dropped: step whole periods past now.
                    let n = (now.mono.0 - at.0) / period + 1;
                    Some(Due::every(Mono(at.0 + n * period), period, tolerance))
                }
                Due::Once { .. } => None,
            };
            match next {
                Some(d) => {
                    self.entries.insert(k.clone(), d);
                }
                None => {
                    self.entries.remove(k);
                }
            }
            self.batch.insert(k.clone());
        }
        due.into_iter().map(|(_, k)| k).collect()
    }
    /// Takes a key out of "due in this batch"; false means its `Timer` is dropped.
    pub fn fire(&mut self, key: &K) -> bool {
        self.batch.remove(key)
    }
}

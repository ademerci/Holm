//! The one timer (`tools.md` B1 to B5, TLA-004 to TLA-008). Times are ms: `Mono` while Holm runs, `Wall` on disk.

const MINUTE: i64 = 60_000;

/// The lengths of the menu, in minutes (TLA-004).
pub const LENGTHS: [i64; 8] = [1, 5, 10, 15, 25, 30, 45, 60];

/// The timer state table of B3; `length` and `rest` in ms, `ends` a `Mono` time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Timer {
    #[default]
    None,
    Running {
        length: i64,
        ends: i64,
    },
    Paused {
        length: i64,
        rest: i64,
    },
}

/// `Timer` of `holm3.json` (`storage.md`): `Length` ms, `EndsAt` wall ms, `Rest` ms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    pub length: i64,
    pub ends_at: Option<i64>,
    pub rest: Option<i64>,
}

impl Timer {
    /// `TimerStart(min)` of B1: only a listed length, only in `None`.
    pub fn start(self, minutes: i64, mono: i64) -> Option<Timer> {
        (self == Timer::None && LENGTHS.contains(&minutes)).then_some(Timer::Running {
            length: minutes * MINUTE,
            ends: mono + minutes * MINUTE,
        })
    }

    pub fn pause(self, mono: i64) -> Timer {
        match self {
            Timer::Running { length, ends } => Timer::Paused {
                length,
                rest: ends - mono,
            },
            t => t,
        }
    }

    pub fn resume(self, mono: i64) -> Timer {
        match self {
            Timer::Paused { length, rest } => Timer::Running {
                length,
                ends: mono + rest,
            },
            t => t,
        }
    }

    /// `+N` of B3: raises the length too; in `None` a new timer of N counting from now.
    pub fn add(self, minutes: i64, mono: i64) -> Timer {
        let n = minutes * MINUTE;
        if n <= 0 {
            return self;
        }
        match self {
            Timer::None => Timer::Running {
                length: n,
                ends: mono + n,
            },
            Timer::Running { length, ends } => Timer::Running {
                length: length + n,
                ends: ends + n,
            },
            Timer::Paused { length, rest } => Timer::Paused {
                length: length + n,
                rest: rest + n,
            },
        }
    }

    /// Time left in ms, never below 0 (B2).
    pub fn left(self, mono: i64) -> i64 {
        match self {
            Timer::None => 0,
            Timer::Running { ends, .. } => (ends - mono).max(0),
            Timer::Paused { rest, .. } => rest.max(0),
        }
    }

    /// Whether the end has passed (B4): exactly at the end it goes off.
    pub fn done(self, mono: i64) -> bool {
        matches!(self, Timer::Running { ends, .. } if ends <= mono)
    }

    /// What goes to `holm3.json`; `None` is `Timer = null`.
    pub fn stored(self, mono: i64, wall: i64) -> Option<Stored> {
        match self {
            Timer::None => None,
            Timer::Running { length, ends } => Some(Stored {
                length,
                ends_at: Some(wall + (ends - mono)),
                rest: None,
            }),
            Timer::Paused { length, rest } => Some(Stored {
                length,
                ends_at: None,
                rest: Some(rest),
            }),
        }
    }

    /// `TimerActivity` of B5: the end while running, else nothing.
    pub fn activity(self) -> Option<i64> {
        match self {
            Timer::Running { ends, .. } => Some(ends),
            _ => None,
        }
    }

    /// When `Tools(TimerSecond)` fires: 15 ms after the next change of the shown second; nothing unless running.
    pub fn next_second(self, mono: i64) -> Option<i64> {
        let Timer::Running { ends, .. } = self else {
            return None;
        };
        let left = ends - mono;
        (left > 0).then(|| {
            let shown = (left + 999) / 1000;
            ends - (shown - 1) * 1000 + 15
        })
    }
}

/// What the stored timer gives at the start of Holm (B1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restored {
    Nothing,
    Timer(Timer),
    /// The end passed while Holm was off: it goes off at once (B4).
    GoesOff {
        length: i64,
    },
}

pub fn restore(s: Stored, wall: i64, mono: i64) -> Restored {
    if s.length <= 0 {
        return Restored::Nothing;
    }
    if let Some(rest) = s.rest {
        return Restored::Timer(Timer::Paused {
            length: s.length,
            rest: rest.min(s.length).max(1),
        });
    }
    let Some(ends_at) = s.ends_at else {
        return Restored::Nothing;
    };
    // A clock set back never makes the timer longer than it was.
    let rest = (ends_at - wall).min(s.length);
    if rest > 0 {
        Restored::Timer(Timer::Running {
            length: s.length,
            ends: mono + rest,
        })
    } else {
        Restored::GoesOff { length: s.length }
    }
}

/// `m:ss` below one hour, `h:mm:ss` from one hour on, seconds rounded up (B2).
pub fn clock_text(left_ms: i64) -> String {
    let s = (left_ms.max(0) + 999) / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The length in words, rounded to whole minutes; the core writes the text (B2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    /// "1 minute", "N minutes".
    Minutes(i64),
    /// "1 hour", "N hours".
    Hours(i64),
    /// "H h M min".
    HoursMinutes(i64, i64),
}

impl Length {
    pub fn of(ms: i64) -> Length {
        let m = (ms + MINUTE / 2).div_euclid(MINUTE);
        match (m / 60, m % 60) {
            (0, m) => Length::Minutes(m),
            (h, 0) => Length::Hours(h),
            (h, m) => Length::HoursMinutes(h, m),
        }
    }

    /// The text starts with "1 ", so the done card says "is up" (B4).
    pub fn singular(self) -> bool {
        matches!(
            self,
            Length::Minutes(1) | Length::Hours(1) | Length::HoursMinutes(1, _)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;

    #[test]
    fn start_only_listed_lengths_and_only_once() {
        let t = Timer::None.start(25, 0).unwrap();
        assert_eq!(clock_text(t.left(0)), "25:00");
        assert_eq!(t.start(5, 0), None);
        for bad in [0, -5, 2, 61] {
            assert_eq!(Timer::None.start(bad, 0), None);
        }
        assert_eq!(Timer::None.add(0, 0), Timer::None);
    }

    #[test]
    fn five_minutes_run_down() {
        let t = Timer::None.start(5, 0).unwrap();
        assert_eq!(t.left(210 * S), 90 * S);
        assert!(!t.done(299_900));
        assert!(t.done(300 * S));
        assert_eq!(t.left(400 * S), 0);
    }

    #[test]
    fn restart_keeps_the_rest_and_end_passed_goes_off() {
        // 10 min left at wall 1_000_000; Holm back after 2 min.
        let t = Timer::Running {
            length: 25 * 60 * S,
            ends: 10 * 60 * S,
        };
        let s = t.stored(0, 1_000_000).unwrap();
        let back = restore(s, 1_000_000 + 120 * S, 7);
        assert_eq!(
            back,
            Restored::Timer(Timer::Running {
                length: 25 * 60 * S,
                ends: 7 + 8 * 60 * S
            })
        );
        assert_eq!(
            restore(s, 1_000_000 + 11 * 60 * S, 0),
            Restored::GoesOff {
                length: 25 * 60 * S
            }
        );
        // A clock set back never lengthens it; paused comes back paused.
        assert_eq!(
            restore(s, -10_000_000, 0),
            Restored::Timer(Timer::Running {
                length: 25 * 60 * S,
                ends: 25 * 60 * S
            })
        );
        let p = Stored {
            length: 60 * S,
            ends_at: Some(5),
            rest: Some(0),
        };
        assert_eq!(
            restore(p, 0, 0),
            Restored::Timer(Timer::Paused {
                length: 60 * S,
                rest: 1
            })
        );
        for bad in [
            Stored {
                length: 0,
                ends_at: Some(9),
                rest: None,
            },
            Stored {
                length: 5,
                ends_at: None,
                rest: None,
            },
        ] {
            assert_eq!(restore(bad, 0, 0), Restored::Nothing);
        }
    }

    #[test]
    fn display_table_of_tla_005() {
        for (left, shown) in [
            (300_000, "5:00"),
            (299_200, "5:00"),
            (299_000, "4:59"),
            (59_500, "1:00"),
            (400, "0:01"),
            (0, "0:00"),
            (-3000, "0:00"),
            (1_500_000, "25:00"),
            (3_600_000, "1:00:00"),
            (3_905_000, "1:05:05"),
        ] {
            assert_eq!(clock_text(left), shown);
        }
        let words: Vec<Length> = [1, 25, 60, 90, 120]
            .iter()
            .map(|m| Length::of(m * 60 * S))
            .collect();
        assert_eq!(
            words,
            [
                Length::Minutes(1),
                Length::Minutes(25),
                Length::Hours(1),
                Length::HoursMinutes(1, 30),
                Length::Hours(2)
            ]
        );
        assert!(Length::Hours(1).singular() && Length::HoursMinutes(1, 30).singular());
        assert!(!Length::Minutes(25).singular());
        // Redraw 15 ms after the shown second changes; none while paused.
        let t = Timer::Running {
            length: 0,
            ends: 10_000,
        };
        assert_eq!(t.next_second(700), Some(1_015));
        assert_eq!(t.pause(700).next_second(700), None);
    }

    #[test]
    fn pause_more_time_stop() {
        let t = Timer::Running {
            length: 10 * 60 * S,
            ends: 6 * 60 * S,
        };
        let p = t.pause(0);
        assert_eq!(p.pause(0), p);
        let r = p.resume(9_000_000_000);
        assert_eq!(r.left(9_000_000_000), 6 * 60 * S);
        assert_eq!(r.resume(1), r);
        // 5 min timer after 2 min, +5: 8 min left, "10 minutes".
        let t = Timer::None.start(5, 0).unwrap().add(5, 120 * S);
        assert_eq!(t.left(120 * S), 8 * 60 * S);
        let Timer::Running { length, .. } = t else {
            panic!()
        };
        assert_eq!(Length::of(length), Length::Minutes(10));
        // Paused with 3 min, +5: 8 min, still paused.
        let p = Timer::Paused {
            length: 5 * 60 * S,
            rest: 3 * 60 * S,
        }
        .add(5, 0);
        assert_eq!(
            (p.left(0), matches!(p, Timer::Paused { .. })),
            (8 * 60 * S, true)
        );
        // After the end it counts from now.
        assert_eq!(
            Timer::None.add(5, 77),
            Timer::Running {
                length: 5 * 60 * S,
                ends: 77 + 5 * 60 * S
            }
        );
    }

    #[test]
    fn activity_running_and_paused() {
        let t = Timer::None.start(1, 0).unwrap();
        assert_eq!(t.activity(), Some(60 * S));
        assert_eq!(t.pause(1).activity(), None);
    }
}

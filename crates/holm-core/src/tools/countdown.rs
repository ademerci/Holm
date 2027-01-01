use jiff::{SignedDuration, Timestamp};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CountdownError {
    #[error("countdown length must be positive")]
    NonPositiveLength,
}

/// A kitchen timer: runs down from a length, can pause and get more time.
/// Keeps the end timestamp rather than counting ticks, so sleep or a busy PC
/// never makes it run slow. Times are UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countdown {
    end: Timestamp,
    left: SignedDuration,
    length: SignedDuration,
    paused: bool,
}

impl Countdown {
    pub fn new(length: SignedDuration, now: Timestamp) -> Result<Self, CountdownError> {
        if length <= SignedDuration::ZERO {
            return Err(CountdownError::NonPositiveLength);
        }
        Ok(Self {
            end: now + length,
            left: SignedDuration::ZERO,
            length,
            paused: false,
        })
    }

    /// What it was set to, plus any time added.
    pub fn length(&self) -> SignedDuration {
        self.length
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn remaining(&self, now: Timestamp) -> SignedDuration {
        let left = if self.paused {
            self.left
        } else {
            now.duration_until(self.end)
        };
        if left > SignedDuration::ZERO {
            left
        } else {
            SignedDuration::ZERO
        }
    }

    pub fn is_done(&self, now: Timestamp) -> bool {
        !self.paused && now >= self.end
    }

    pub fn pause(&mut self, now: Timestamp) {
        if self.paused {
            return;
        }
        self.left = self.remaining(now);
        self.paused = true;
    }

    pub fn resume(&mut self, now: Timestamp) {
        if !self.paused {
            return;
        }
        self.end = now + self.left;
        self.paused = false;
    }

    /// Adds more time; after it went off, restarts from `now`.
    pub fn add(&mut self, more: SignedDuration, now: Timestamp) {
        self.length += more;
        if self.paused {
            self.left += more;
        } else {
            self.end = self.end.max(now) + more;
        }
    }

    /// `"4:59"`, `"24:00"`, `"1:05:00"`: whole seconds, rounded up, so it reads `0:00` only at the very end.
    pub fn format(left: SignedDuration) -> String {
        let mut seconds = (left.as_secs_f64() - 1e-9).ceil() as i64;
        if seconds < 0 {
            seconds = 0;
        }
        if seconds >= 3600 {
            format!(
                "{}:{:02}:{:02}",
                seconds / 3600,
                (seconds / 60) % 60,
                seconds % 60
            )
        } else {
            format!("{}:{:02}", seconds / 60, seconds % 60)
        }
    }

    /// `"25 minutes"`, `"1 hour"`, `"1 h 30 min"`.
    pub fn describe(length: SignedDuration) -> String {
        let minutes = (length.as_secs_f64() / 60.0).round_ties_even() as i64;
        if minutes < 60 {
            return if minutes == 1 {
                "1 minute".to_string()
            } else {
                format!("{minutes} minutes")
            };
        }
        let hours = minutes / 60;
        let rest = minutes % 60;
        if rest == 0 {
            if hours == 1 {
                "1 hour".to_string()
            } else {
                format!("{hours} hours")
            }
        } else {
            format!("{hours} h {rest} min")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Timestamp {
        "2026-10-23T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn runs_down_and_goes_off_at_the_end() {
        let t0 = t0();
        let timer = Countdown::new(SignedDuration::from_mins(5), t0).unwrap();
        assert_eq!(timer.remaining(t0), SignedDuration::from_mins(5));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_secs(210)),
            SignedDuration::from_secs(90)
        );
        assert!(!timer.is_done(t0 + SignedDuration::from_millis(299_900)));
        assert!(timer.is_done(t0 + SignedDuration::from_mins(5)));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(7)),
            SignedDuration::ZERO
        );
    }

    #[test]
    fn late_ticks_never_make_it_slow() {
        let t0 = t0();
        let timer = Countdown::new(SignedDuration::from_mins(25), t0).unwrap();
        assert!(timer.is_done(t0 + SignedDuration::from_mins(25)));
    }

    #[test]
    fn pausing_stops_the_clock() {
        let t0 = t0();
        let mut timer = Countdown::new(SignedDuration::from_mins(10), t0).unwrap();
        timer.pause(t0 + SignedDuration::from_mins(4));
        assert!(timer.paused());
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_hours(3)),
            SignedDuration::from_mins(6)
        );
        assert!(!timer.is_done(t0 + SignedDuration::from_hours(3)));

        timer.resume(t0 + SignedDuration::from_hours(3));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_hours(3)),
            SignedDuration::from_mins(6)
        );
        assert!(timer.is_done(t0 + SignedDuration::from_hours(3) + SignedDuration::from_mins(6)));
    }

    #[test]
    fn pausing_or_resuming_twice_changes_nothing() {
        let t0 = t0();
        let mut timer = Countdown::new(SignedDuration::from_mins(10), t0).unwrap();
        timer.pause(t0 + SignedDuration::from_mins(1));
        timer.pause(t0 + SignedDuration::from_mins(5));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(5)),
            SignedDuration::from_mins(9)
        );
        timer.resume(t0 + SignedDuration::from_mins(5));
        timer.resume(t0 + SignedDuration::from_mins(8));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(8)),
            SignedDuration::from_mins(6)
        );
    }

    #[test]
    fn more_time_adds_to_what_is_left() {
        let t0 = t0();
        let mut timer = Countdown::new(SignedDuration::from_mins(5), t0).unwrap();
        timer.add(SignedDuration::from_mins(5), t0 + SignedDuration::from_mins(2));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(2)),
            SignedDuration::from_mins(8)
        );
        assert_eq!(timer.length(), SignedDuration::from_mins(10));

        timer.pause(t0 + SignedDuration::from_mins(3));
        timer.add(SignedDuration::from_mins(1), t0 + SignedDuration::from_mins(4));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(9)),
            SignedDuration::from_mins(8)
        );
    }

    #[test]
    fn more_time_after_it_went_off_counts_from_now() {
        let t0 = t0();
        let mut timer = Countdown::new(SignedDuration::from_mins(1), t0).unwrap();
        timer.add(SignedDuration::from_mins(5), t0 + SignedDuration::from_mins(3));
        assert_eq!(
            timer.remaining(t0 + SignedDuration::from_mins(3)),
            SignedDuration::from_mins(5)
        );
    }

    #[test]
    fn a_timer_needs_a_length() {
        let t0 = t0();
        assert_eq!(
            Countdown::new(SignedDuration::ZERO, t0),
            Err(CountdownError::NonPositiveLength)
        );
        assert_eq!(
            Countdown::new(SignedDuration::from_secs(-5), t0),
            Err(CountdownError::NonPositiveLength)
        );
    }

    #[test]
    fn time_left_reads_like_a_clock() {
        let cases = [
            (300.0, "5:00"),
            (299.2, "5:00"),
            (299.0, "4:59"),
            (59.5, "1:00"),
            (0.4, "0:01"),
            (0.0, "0:00"),
            (-3.0, "0:00"),
            (1500.0, "25:00"),
            (3600.0, "1:00:00"),
            (3905.0, "1:05:05"),
        ];
        for (seconds, expected) in cases {
            let dur = SignedDuration::from_nanos((seconds * 1_000_000_000.0) as i64);
            assert_eq!(Countdown::format(dur), expected);
        }
    }

    #[test]
    fn lengths_are_described_in_words() {
        let cases = [
            (1, "1 minute"),
            (25, "25 minutes"),
            (60, "1 hour"),
            (90, "1 h 30 min"),
            (120, "2 hours"),
        ];
        for (minutes, expected) in cases {
            assert_eq!(
                Countdown::describe(SignedDuration::from_mins(minutes)),
                expected
            );
        }
        // Banker's rounding checks
        assert_eq!(
            Countdown::describe(SignedDuration::from_secs(90)),
            "2 minutes"
        );
        assert_eq!(
            Countdown::describe(SignedDuration::from_secs(150)),
            "2 minutes"
        );
    }
}

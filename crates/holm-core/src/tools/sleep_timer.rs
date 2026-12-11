use jiff::{SignedDuration, Timestamp};

use super::countdown::{Countdown, CountdownError};

/// Pauses the music after 15, 30 or 60 minutes. Backed by a `Countdown`, so sleep or a busy PC
/// never makes it late. Times are UTC.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SleepTimer {
    countdown: Option<Countdown>,
}

impl SleepTimer {
    pub const CHOICES: &'static [u32] = &[15, 30, 60];

    pub fn new() -> Self {
        Self::default()
    }

    pub fn running(&self) -> bool {
        self.countdown.is_some()
    }

    /// What it was set to.
    pub fn length(&self) -> SignedDuration {
        self.countdown
            .as_ref()
            .map_or(SignedDuration::ZERO, Countdown::length)
    }

    pub fn start(&mut self, length: SignedDuration, now: Timestamp) -> Result<(), CountdownError> {
        self.countdown = Some(Countdown::new(length, now)?);
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.countdown = None;
    }

    pub fn remaining(&self, now: Timestamp) -> SignedDuration {
        self.countdown
            .as_ref()
            .map_or(SignedDuration::ZERO, |c| c.remaining(now))
    }

    /// `true` once, at the end: the timer is off afterwards, so the music is paused only once.
    pub fn take_done(&mut self, now: Timestamp) -> bool {
        if self.countdown.as_ref().is_some_and(|c| c.is_done(now)) {
            self.countdown = None;
            true
        } else {
            false
        }
    }

    /// `"29 min"` (whole minutes, rounded up), `"< 1 min"` in the last one.
    pub fn short(left: SignedDuration) -> String {
        if left <= SignedDuration::ZERO {
            return "0 min".to_string();
        }
        if left < SignedDuration::from_mins(1) {
            return "< 1 min".to_string();
        }
        let minutes = ((left.as_secs_f64() / 60.0) - 1e-9).ceil() as i64;
        format!("{minutes} min")
    }

    /// When the shown minute changes next, so the label can be updated exactly then and no more often.
    pub fn until_next_minute(left: SignedDuration) -> SignedDuration {
        const NANOS_PER_MIN: i128 = 60_000_000_000;
        let rest_nanos = left.as_nanos() % NANOS_PER_MIN;
        if rest_nanos > 0 {
            SignedDuration::from_nanos(rest_nanos as i64)
        } else {
            SignedDuration::from_mins(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Timestamp {
        "2026-10-27T22:00:00Z".parse().unwrap()
    }

    #[test]
    fn goes_off_once_at_the_end_and_is_off_afterwards() {
        let t0 = t0();
        let mut sleep = SleepTimer::new();
        sleep.start(SignedDuration::from_mins(30), t0).unwrap();

        assert!(sleep.running());
        assert!(!sleep.take_done(t0 + SignedDuration::from_secs(29 * 60 + 54)));
        assert!(sleep.take_done(t0 + SignedDuration::from_mins(30)));
        assert!(!sleep.running());
        assert!(!sleep.take_done(t0 + SignedDuration::from_mins(31)));
    }

    #[test]
    fn cancelling_stops_it() {
        let t0 = t0();
        let mut sleep = SleepTimer::new();
        sleep.start(SignedDuration::from_mins(15), t0).unwrap();
        sleep.cancel();

        assert!(!sleep.running());
        assert!(!sleep.take_done(t0 + SignedDuration::from_hours(1)));
        assert_eq!(sleep.remaining(t0), SignedDuration::ZERO);
    }

    #[test]
    fn starting_again_replaces_the_old_time() {
        let t0 = t0();
        let mut sleep = SleepTimer::new();
        sleep.start(SignedDuration::from_mins(15), t0).unwrap();
        sleep
            .start(SignedDuration::from_mins(60), t0 + SignedDuration::from_mins(10))
            .unwrap();

        assert!(!sleep.take_done(t0 + SignedDuration::from_mins(15)));
        assert_eq!(sleep.length(), SignedDuration::from_mins(60));
        assert!(sleep.take_done(t0 + SignedDuration::from_mins(70)));
    }

    #[test]
    fn shows_whole_minutes_rounded_up() {
        let cases = [
            (1800, "30 min"),
            (1741, "30 min"),
            (1740, "29 min"),
            (61, "2 min"),
            (60, "1 min"),
            (59, "< 1 min"),
            (0, "0 min"),
            (-5, "0 min"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(
                SleepTimer::short(SignedDuration::from_secs(seconds)),
                expected
            );
        }
    }

    #[test]
    fn the_label_updates_exactly_when_the_minute_changes() {
        let cases = [(1741, 1), (1790, 50), (1800, 60)];
        for (left_secs, expected_secs) in cases {
            assert_eq!(
                SleepTimer::until_next_minute(SignedDuration::from_secs(left_secs)),
                SignedDuration::from_secs(expected_secs)
            );
        }
    }

    #[test]
    fn offers_15_30_and_60_minutes() {
        assert_eq!(SleepTimer::CHOICES, &[15, 30, 60]);
    }

    #[test]
    fn start_rejects_non_positive_duration() {
        let mut sleep = SleepTimer::new();
        assert_eq!(
            sleep.start(SignedDuration::ZERO, t0()),
            Err(CountdownError::NonPositiveLength)
        );
        assert!(!sleep.running());
    }
}

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use jiff::Timestamp;

/// Rate-limits outgoing and incoming friend waves (1/30s per friend, 20/hour total).
pub struct WaveLimit {
    last: HashMap<String, Timestamp>,
    hour: VecDeque<Timestamp>,
    per_hour: usize,
}

impl Default for WaveLimit {
    fn default() -> Self {
        Self::new()
    }
}

impl WaveLimit {
    pub const PER_FRIEND: Duration = Duration::from_secs(30);
    pub const PER_HOUR: usize = 20;
    pub const FRESH_SECONDS: i64 = 120;

    pub fn new() -> Self {
        Self::with_per_hour(Self::PER_HOUR)
    }

    pub fn with_per_hour(per_hour: usize) -> Self {
        Self {
            last: HashMap::new(),
            hour: VecDeque::new(),
            per_hour,
        }
    }

    pub fn allow(&mut self, friend_key: &str, now: Timestamp) -> bool {
        if let Some(&last) = self.last.get(friend_key)
            && now >= last
            && (now.as_second() - last.as_second()) < Self::PER_FRIEND.as_secs() as i64
        {
            return false;
        }
        while let Some(&front) = self.hour.front() {
            if now >= front && (now.as_second() - front.as_second()) >= 3600 {
                self.hour.pop_front();
            } else {
                break;
            }
        }
        if self.hour.len() >= self.per_hour {
            return false;
        }
        self.last.insert(friend_key.to_string(), now);
        self.hour.push_back(now);
        true
    }

    pub fn wait(&self, friend_key: &str, now: Timestamp) -> Duration {
        if let Some(&last) = self.last.get(friend_key)
            && now >= last
        {
            let elapsed = now.as_second() - last.as_second();
            let limit = Self::PER_FRIEND.as_secs() as i64;
            if elapsed < limit {
                return Duration::from_secs((limit - elapsed) as u64);
            }
        }
        Duration::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_limit_per_friend_per_hour_and_clock_rollback() {
        let mut wl = WaveLimit::with_per_hour(20);
        let t0 = Timestamp::from_second(1_700_000_000).unwrap();
        assert!(wl.allow("alice", t0));
        assert!(!wl.allow("alice", t0.checked_add(jiff::Span::new().seconds(29)).unwrap()));
        assert_eq!(
            wl.wait("alice", t0.checked_add(jiff::Span::new().seconds(10)).unwrap()),
            Duration::from_secs(20)
        );
        assert!(wl.allow("alice", t0.checked_add(jiff::Span::new().seconds(30)).unwrap()));

        // Clock jumps backward: allow cleanly
        assert!(wl.allow("alice", t0.checked_sub(jiff::Span::new().seconds(5)).unwrap()));

        // Fill remaining hourly slots with distinct friends
        for i in 0..17 {
            assert!(wl.allow(&format!("f{i}"), t0));
        }
        assert!(!wl.allow("f_over", t0));
        // After 1 hour, slot opens up
        assert!(wl.allow(
            "f_over",
            t0.checked_add(jiff::Span::new().seconds(3600)).unwrap()
        ));
    }
}

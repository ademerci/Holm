use jiff::{SignedDuration, Timestamp};

/// Internet outages with a 2-second grace period and sleep hush window.
#[derive(Debug, Default)]
pub struct Outage {
    lost_at: Option<Timestamp>,
    hushed_until: Option<Timestamp>,
    told: bool,
}

impl Outage {
    pub const GRACE: SignedDuration = SignedDuration::from_secs(2);
    pub const IPV4_INTERNET: i32 = 0x40;
    pub const IPV6_INTERNET: i32 = 0x400;

    pub fn new() -> Self {
        Self::default()
    }

    /// `NLM_CONNECTIVITY` flags: internet over IPv4 or IPv6.
    pub fn has_internet(connectivity: i32) -> bool {
        (connectivity & (Self::IPV4_INTERNET | Self::IPV6_INTERNET)) != 0
    }

    /// Sleep / wake hush: drops until `until` are not outages.
    pub fn hush(&mut self, until: Timestamp) {
        self.hushed_until = Some(until);
        self.lost_at = None;
        self.told = false;
    }

    pub fn lost(&mut self, now: Timestamp) {
        if self.hushed_until.is_some_and(|u| now < u) || self.lost_at.is_some() {
            return;
        }
        self.lost_at = Some(now);
        self.told = false;
    }

    /// After the 2-second grace: returns `true` once to announce the outage.
    pub fn still_lost(&mut self, now: Timestamp) -> bool {
        let Some(since) = self.lost_at else {
            return false;
        };
        if self.told
            || since.duration_until(now) < Self::GRACE
            || self.hushed_until.is_some_and(|u| now < u)
        {
            return false;
        }
        self.told = true;
        true
    }

    /// Internet is back: returns the outage duration if it had been announced, else `None`.
    pub fn back(&mut self, now: Timestamp) -> Option<SignedDuration> {
        let since = self.lost_at.take();
        let told = self.told;
        self.told = false;
        if let Some(start) = since
            && told
        {
            Some(start.duration_until(now))
        } else {
            None
        }
    }

    /// Formats `"40 s"`, `"3 min"`, `"1 h"`, `"1 h 5 min"`.
    pub fn describe(length: SignedDuration) -> String {
        let total_secs = length.as_secs();
        if total_secs < 60 {
            return format!("{} s", total_secs.max(1));
        }
        if total_secs < 3600 {
            return format!("{} min", total_secs / 60);
        }
        let hours = total_secs / 3600;
        let minutes = (total_secs / 60) % 60;
        if minutes == 0 {
            format!("{hours} h")
        } else {
            format!("{hours} h {minutes} min")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Timestamp {
        "2026-10-27T12:00:00Z".parse().unwrap()
    }

    #[test]
    fn has_internet_checks_ipv4_and_ipv6_bits() {
        assert!(Outage::has_internet(0x40));
        assert!(Outage::has_internet(0x400));
        assert!(Outage::has_internet(0x440));
        assert!(!Outage::has_internet(0x20));
        assert!(!Outage::has_internet(0));
    }

    #[test]
    fn outage_grace_hush_and_back_lifecycle() {
        let t = t0();
        let mut o = Outage::new();

        // Short drop < 2s never tells
        o.lost(t);
        assert!(!o.still_lost(t + SignedDuration::from_secs(1)));
        assert_eq!(o.back(t + SignedDuration::from_millis(1500)), None);

        // Long drop tells once at >= 2s
        o.lost(t);
        assert!(!o.still_lost(t + SignedDuration::from_millis(1999)));
        assert!(o.still_lost(t + SignedDuration::from_secs(2)));
        assert!(!o.still_lost(t + SignedDuration::from_secs(3)));
        assert_eq!(
            o.back(t + SignedDuration::from_mins(3)),
            Some(SignedDuration::from_mins(3))
        );

        // Hush ignores drops until deadline
        o.hush(t + SignedDuration::from_secs(30));
        o.lost(t + SignedDuration::from_secs(5));
        assert!(!o.still_lost(t + SignedDuration::from_secs(40)));
    }

    #[test]
    fn describe_formats_durations() {
        assert_eq!(Outage::describe(SignedDuration::from_millis(400)), "1 s");
        assert_eq!(Outage::describe(SignedDuration::from_secs(40)), "40 s");
        assert_eq!(Outage::describe(SignedDuration::from_secs(185)), "3 min");
        assert_eq!(Outage::describe(SignedDuration::from_secs(3600)), "1 h");
        assert_eq!(Outage::describe(SignedDuration::from_secs(3900)), "1 h 5 min");
    }
}

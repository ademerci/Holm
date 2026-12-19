//! Network List Manager connectivity flag decoding and change tracking
//! (`WindowsConnectivityPlatform.cs`, delegating bitmask check to `holm_core::system::outage::Outage`).

pub use holm_core::system::outage::Outage;

pub fn has_internet(nlm_connectivity: i32) -> bool {
    Outage::has_internet(nlm_connectivity)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ConnectivityTracker {
    state: Option<bool>,
}

impl ConnectivityTracker {
    pub const fn new() -> Self {
        Self { state: None }
    }

    pub const fn online(&self) -> Option<bool> {
        self.state
    }

    pub fn init(&mut self, nlm_connectivity: i32) {
        self.state = Some(has_internet(nlm_connectivity));
    }

    /// Updates state from `INetworkListManagerEvents::ConnectivityChanged`, returning `Some(online)`
    /// only after initialization and only when the boolean online state actually flips.
    pub fn update(&mut self, nlm_connectivity: i32) -> Option<bool> {
        let next = has_internet(nlm_connectivity);
        let prev = self.state;
        self.state = Some(next);
        match prev {
            Some(old) if old != next => Some(next),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.state = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_and_outage_delegation() {
        assert!(has_internet(Outage::IPV4_INTERNET));
        assert!(has_internet(Outage::IPV6_INTERNET));
        assert!(!has_internet(0x20));

        let mut tracker = ConnectivityTracker::new();
        assert_eq!(tracker.online(), None);
        // First update before init stores silently (matching _state = -1 in C#)
        assert_eq!(tracker.update(Outage::IPV4_INTERNET), None);
        assert_eq!(tracker.online(), Some(true));
        // Duplicate true ignored
        assert_eq!(tracker.update(Outage::IPV6_INTERNET), None);
        // Flip to offline emits Some(false)
        assert_eq!(tracker.update(0x20), Some(false));
        assert_eq!(tracker.online(), Some(false));
        // Duplicate offline ignored
        assert_eq!(tracker.update(0), None);
        // Recovery emits Some(true)
        assert_eq!(tracker.update(Outage::IPV4_INTERNET), Some(true));

        tracker.reset();
        assert_eq!(tracker.online(), None);
        tracker.init(Outage::IPV4_INTERNET);
        assert_eq!(tracker.online(), Some(true));
    }
}

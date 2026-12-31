//! Internet lost and back (WIN-030, C.15).

use holm_platform::{OnlineState, PlatformEvent};

/// `NLM_CONNECTIVITY`: 0x40 (IPv4 internet) or 0x400 (IPv6 internet) is online; `None` is an error.
pub fn online(connectivity: Option<u32>) -> OnlineState {
    match connectivity {
        Some(c) if c & 0x40 != 0 || c & 0x400 != 0 => OnlineState::Online,
        Some(_) => OnlineState::Offline,
        None => OnlineState::Unknown,
    }
}

/// The same state twice is sent once; `Unknown` is sent (the core ignores it) but not remembered.
#[derive(Debug, Default)]
pub struct LastOnline(Option<OnlineState>);

impl LastOnline {
    pub fn changed(&mut self, s: OnlineState) -> Option<PlatformEvent> {
        if s == OnlineState::Unknown {
            return Some(PlatformEvent::Online(s));
        }
        (self.0 != Some(s)).then(|| {
            self.0 = Some(s);
            PlatformEvent::Online(s)
        })
    }
    /// A new start of the topic sends the state again.
    pub fn reset(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_flags() {
        assert_eq!(online(Some(0x40)), OnlineState::Online);
        assert_eq!(online(Some(0x400)), OnlineState::Online);
        assert_eq!(online(Some(0x441)), OnlineState::Online);
        for f in [0, 1, 0x10, 0x20, 0x100, 0x200] {
            assert_eq!(online(Some(f)), OnlineState::Offline, "{f:#x}");
        }
        assert_eq!(online(None), OnlineState::Unknown);
    }

    #[test]
    fn the_same_state_twice_is_sent_once() {
        let mut l = LastOnline::default();
        assert!(l.changed(OnlineState::Online).is_some());
        assert!(l.changed(OnlineState::Online).is_none());
        assert!(l.changed(OnlineState::Offline).is_some());
        l.reset();
        assert!(l.changed(OnlineState::Offline).is_some());
    }
}

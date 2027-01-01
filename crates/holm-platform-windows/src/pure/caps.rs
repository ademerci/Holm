//! Capabilities (WIN-001, *State*, A.4): what `capabilities()` answers before any check.

use holm_platform::{Cap, Capabilities, Capability};

/// Every name `Available` until its check says otherwise ("a capability that was not checked yet counts as
/// `Available`"); the checks are run when a topic is first wanted or a call first made.
pub fn initial() -> Capabilities {
    Capabilities::default()
}

/// The calls a missing capability still carries out (A.4), by method name.
pub const ALWAYS: &[&str] = &[
    "read_outputs",
    "read_power",
    "read_bluetooth",
    "read_text",
    "find_handy",
    "start_handy",
    "high_res_timer",
    "trim_memory",
];

/// Caps that are always there on Windows 10 2004 and later (no check).
pub const FIXED: &[Cap] = &[
    Cap::Overlay,
    Cap::Screens,
    Cap::HotKey,
    Cap::Clipboard,
    Cap::Shell,
    Cap::Autostart,
    Cap::Instance,
    Cap::Secrets,
    Cap::Sounds,
    Cap::Raise,
    Cap::FileChooser,
    Cap::Volume,
    Cap::Transparency,
    Cap::ClickThrough,
    Cap::CapsLock,
    Cap::FrontWindow,
    Cap::Loudness,
    Cap::Music,
    Cap::Online,
    Cap::Sleep,
    Cap::Sticks,
    Cap::ScreenPicture,
    Cap::Open,
    Cap::ShowInFolder,
    Cap::ProgramThatCopied,
    Cap::MediaKeys,
    Cap::AppVolume,
    Cap::Location,
    Cap::Calls,
    Cap::Notifications,
    Cap::DiskEject,
    Cap::MicMute,
    Cap::ScreenShare,
    Cap::CallSound,
    Cap::Camera,
];

/// Stores capability values and tells which change is news (`CapabilityChanged`).
#[derive(Debug)]
pub struct CapTable(Capabilities);

impl Default for CapTable {
    fn default() -> Self {
        CapTable(initial())
    }
}

impl CapTable {
    pub fn new(c: Capabilities) -> Self {
        CapTable(c)
    }
    pub fn get(&self) -> Capabilities {
        self.0.clone()
    }
    /// A fixed capability never changes; another changes and reports only a different value.
    pub fn set(&mut self, cap: Cap, value: Capability) -> bool {
        if FIXED.contains(&cap) || self.0.get(cap) == value {
            return false;
        }
        self.0.set(cap, value);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchecked_counts_as_available_and_only_changes_are_news() {
        let mut t = CapTable::default();
        assert!(t.get().iter().all(|(_, c)| c == Capability::Available));
        assert!(t.set(Cap::Battery, Capability::Missing("no battery")));
        assert!(!t.set(Cap::Battery, Capability::Missing("no battery")));
        assert!(!t.set(Cap::MediaKeys, Capability::Missing("x")));
        for c in [Cap::MediaKeys, Cap::AppVolume, Cap::Location, Cap::Calls] {
            assert_eq!(t.get().get(c), Capability::Available);
        }
    }
}

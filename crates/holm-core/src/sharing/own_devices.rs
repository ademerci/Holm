use std::collections::HashMap;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use super::crypto::{is_guid_n, new_guid_n};
use super::file_transfer::FileTransfer;

/// Another device of ours that said it is running, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnDevice {
    pub id: String,
    pub name: String,
    pub seen: Timestamp,
}

impl OwnDevice {
    pub const MAX_NAME: usize = 40;

    /// A device id is a GUID in the `"N"` format (32 hex digits).
    pub fn is_id(id: Option<&str>) -> bool {
        id.is_some_and(is_guid_n)
    }

    pub fn new_id() -> String {
        new_guid_n()
    }
}

/// The devices of ours heard from lately.
#[derive(Debug, Default)]
pub struct OwnDevices {
    seen: HashMap<String, OwnDevice>,
}

impl OwnDevices {
    /// How long a device counts as present after it last spoke.
    ///
    /// A PC announces on connect, every 4 minutes, and when another device asks.
    pub const FRESH: Duration = Duration::from_secs(30 * 60);
    pub const MAX_DEVICES: usize = 32;

    pub fn new() -> Self {
        Self::default()
    }

    /// Notes that the device spoke; true when it is new here or has a new name.
    pub fn saw(&mut self, id: &str, name: &str, now: Timestamp) -> bool {
        if !OwnDevice::is_id(Some(id)) {
            return false;
        }
        let cleaned = FileTransfer::clean_display_name(Some(name), OwnDevice::MAX_NAME);
        let clean = if cleaned.is_empty() {
            "Holm".to_string()
        } else {
            cleaned
        };

        let fresh_sd = SignedDuration::from_secs(Self::FRESH.as_secs() as i64);
        // Prune stale devices first so the map stays bounded even under spam.
        self.seen
            .retain(|_, d| now.duration_since(d.seen) < fresh_sd);

        let shown = self
            .seen
            .get(id)
            .is_some_and(|before| before.name == clean && now.duration_since(before.seen) < fresh_sd);

        let stale: Vec<String> = self
            .seen
            .values()
            .filter(|d| d.id != id && d.name.eq_ignore_ascii_case(&clean))
            .map(|d| d.id.clone())
            .collect();
        let had_stale = !stale.is_empty();
        for old in stale {
            self.seen.remove(&old);
        }
        if !self.seen.contains_key(id) && self.seen.len() >= Self::MAX_DEVICES {
            let oldest = self
                .seen
                .values()
                .min_by(|a, b| a.seen.cmp(&b.seen).then_with(|| a.id.cmp(&b.id)))
                .map(|d| d.id.clone());
            if let Some(oldest) = oldest {
                self.seen.remove(&oldest);
            }
        }

        self.seen.insert(
            id.to_string(),
            OwnDevice {
                id: id.to_string(),
                name: clean,
                seen: now,
            },
        );
        !shown || had_stale
    }

    /// The devices that spoke within [`Self::FRESH`], ordered by name then id.
    pub fn recent(&self, now: Timestamp) -> Vec<OwnDevice> {
        let fresh_sd = SignedDuration::from_secs(Self::FRESH.as_secs() as i64);
        let future_skew = SignedDuration::from_secs(60);
        let mut list: Vec<OwnDevice> = self
            .seen
            .values()
            .filter(|d| now.duration_since(d.seen) < fresh_sd && d.seen <= now + future_skew)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn find(&self, id: &str) -> Option<&OwnDevice> {
        self.seen.get(id)
    }

    /// Sending to it just failed: it's gone, whatever it said earlier.
    pub fn forget(&mut self, id: &str) {
        self.seen.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_devices_caps_seen() {
        let mut own = OwnDevices::new();
        let now = Timestamp::now();
        let total = OwnDevices::MAX_DEVICES as i64 + 20;
        for i in 0..total {
            own.saw(&OwnDevice::new_id(), &format!("PC-{i}"), now + SignedDuration::from_secs(i));
        }
        assert_eq!(
            own.recent(now + SignedDuration::from_secs(total)).len(),
            OwnDevices::MAX_DEVICES
        );
    }

    #[test]
    fn own_devices_saw_fresh_stale_name_replacement_and_forget() {
        let t0: Timestamp = "2026-11-24T12:00:00Z".parse().unwrap();
        let pc = OwnDevice::new_id();
        let laptop = OwnDevice::new_id();

        let mut devices = OwnDevices::new();
        assert!(devices.saw(&laptop, "Work Laptop", t0));
        assert!(!devices.saw(
            &laptop,
            "Work Laptop",
            t0 + SignedDuration::from_mins(1)
        ));
        assert!(devices.saw(
            &laptop,
            "Studio Laptop",
            t0 + SignedDuration::from_mins(2)
        ));
        assert_eq!(devices.recent(t0 + SignedDuration::from_mins(5)).len(), 1);
        assert_eq!(devices.recent(t0 + SignedDuration::from_mins(12)).len(), 1);
        assert!(
            devices
                .recent(t0 + SignedDuration::from_mins(2) + SignedDuration::from_secs(OwnDevices::FRESH.as_secs() as i64))
                .is_empty()
        );
        assert!(!devices.saw("nope", "Work Laptop", t0));

        // Reinstall: same name (case-insensitive) under new id replaces old id
        let mut devices2 = OwnDevices::new();
        devices2.saw(&laptop, "Work Laptop", t0);
        devices2.saw(&pc, "Office PC", t0);
        let updated = OwnDevice::new_id();
        assert!(devices2.saw(&updated, "work laptop", t0 + SignedDuration::from_mins(1)));
        let now = devices2.recent(t0 + SignedDuration::from_mins(2));
        assert_eq!(now.len(), 2);
        assert!(now.iter().any(|d| d.id == updated));
        assert!(!now.iter().any(|d| d.id == laptop));

        // Name cleaning (control chars + direction marks), fresh = 30m, and forget
        let mut devices3 = OwnDevices::new();
        devices3.saw(&pc, "  Office\u{0007}\u{202E}PC  ", t0);
        assert_eq!(devices3.find(&pc).unwrap().name, "OfficePC");
        devices3.saw(&laptop, "\u{0001}\u{200F}", t0);
        assert_eq!(devices3.find(&laptop).unwrap().name, "Holm");
        devices3.forget(&pc);
        assert!(devices3.find(&pc).is_none());
        assert_eq!(OwnDevices::FRESH, Duration::from_secs(30 * 60));
    }
}

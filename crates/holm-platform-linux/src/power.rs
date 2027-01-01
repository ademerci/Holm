//! The battery, read from `/sys/class/power_supply`. UPower says when something about it changed
//! (plugged in, unplugged, another percent); nothing is polled here. Without UPower the app's
//! once-a-minute re-read keeps it current. Also watches logind sleep/wake signals.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use holm_platform::{EventHub, PowerPlatform, PowerState, Subscription};
use zbus::MatchRule;
use zbus::message::Type as MessageType;

use crate::bus::{Bus, first_bool};

pub struct LinuxPowerPlatform {
    folder: PathBuf,
    bus: Bus,
    changed: EventHub<()>,
    sleeping: EventHub<bool>,
    state: Mutex<PowerWatchState>,
}

#[derive(Default)]
struct PowerWatchState {
    started: bool,
    upower_sub: Option<Subscription>,
    sleep_sub: Option<Subscription>,
}

impl Default for LinuxPowerPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxPowerPlatform {
    pub fn new() -> Self {
        Self::with_folder("/sys/class/power_supply", Bus::system().clone())
    }

    pub fn with_folder(folder: impl AsRef<Path>, bus: Bus) -> Self {
        Self {
            folder: folder.as_ref().to_path_buf(),
            bus,
            changed: EventHub::new(),
            sleeping: EventHub::new(),
            state: Mutex::new(PowerWatchState::default()),
        }
    }

    fn read_line(folder: &Path, file: &str) -> String {
        fs::read_to_string(folder.join(file))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }
}

impl PowerPlatform for LinuxPowerPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn subscribe_sleeping(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.sleeping.subscribe(Arc::new(move |&v| cb(v)))
    }

    fn start(&self) {
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.started {
                return;
            }
            st.started = true;
        }

        let bus = self.bus.clone();
        let changed = self.changed.clone();
        let sleeping = self.sleeping.clone();
        // Watch signals on tokio runtime; store subscriptions only if still started.
        let (upower_sub, sleep_sub) = crate::block_on(async move {
            let upower_rule = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .path_namespace("/org/freedesktop/UPower")
                .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
                .and_then(|b| b.member("PropertiesChanged"))
                .ok()
                .map(|b| b.build());
            let u = match upower_rule {
                Some(rule) => {
                    let ch = changed.clone();
                    bus.watch_signal(rule, move |_| ch.emit(&())).await
                }
                None => None,
            };

            let sleep_rule = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .path("/org/freedesktop/login1")
                .and_then(|b| b.interface("org.freedesktop.login1.Manager"))
                .and_then(|b| b.member("PrepareForSleep"))
                .ok()
                .map(|b| b.build());
            let s = match sleep_rule {
                Some(rule) => {
                    let sl = sleeping.clone();
                    bus.watch_signal(rule, move |msg| {
                        if let Some(going) = first_bool(&msg) {
                            sl.emit(&going);
                        }
                    })
                    .await
                }
                None => None,
            };
            (u, s)
        });

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.started {
            st.upower_sub = upower_sub;
            st.sleep_sub = sleep_sub;
        }
    }

    fn stop(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.started = false;
        st.upower_sub = None;
        st.sleep_sub = None;
    }

    fn read(&self) -> PowerState {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return PowerState::default();
        };
        let mut batteries = 0i32;
        let mut percent_sum = 0i32;
        let mut charging = false;
        let mut discharging = false;
        let mut mains_seen = false;
        let mut mains_online = false;

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let kind = Self::read_line(&path, "type");
            if kind == "Battery" {
                if Self::read_line(&path, "scope") == "Device" {
                    continue;
                }
                let Ok(pct) = Self::read_line(&path, "capacity").parse::<i32>() else {
                    continue;
                };
                batteries += 1;
                percent_sum += pct.clamp(0, 100);
                let status = Self::read_line(&path, "status");
                charging |= status == "Charging";
                discharging |= status == "Discharging";
            } else if matches!(
                kind.as_str(),
                "Mains" | "USB" | "USB_C" | "USB_PD" | "Wireless"
            ) {
                mains_seen = true;
                mains_online |= Self::read_line(&path, "online") == "1";
            }
        }

        if batteries == 0 {
            return PowerState::default();
        }
        let on_ac = if mains_seen {
            mains_online
        } else {
            !discharging
        };
        let avg = ((percent_sum as f64) / (batteries as f64)).round() as i32;
        PowerState {
            has_battery: true,
            percent: avg,
            on_ac,
            charging,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        for (file, val) in files {
            fs::write(dir.join(file), format!("{val}\n")).unwrap();
        }
    }

    fn power(root: &Path) -> LinuxPowerPlatform {
        LinuxPowerPlatform::with_folder(root, Bus::custom(None))
    }

    #[test]
    fn no_power_supplies_means_no_battery() {
        let dir = TempDir::new().unwrap();
        let non_existent = dir.path().join("missing");
        assert!(!power(&non_existent).read().has_battery);
        assert!(!power(dir.path()).read().has_battery);
    }

    #[test]
    fn desktop_with_only_mains_has_no_battery() {
        let dir = TempDir::new().unwrap();
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "1")]);
        assert!(!power(dir.path()).read().has_battery);
    }

    #[test]
    fn laptop_on_battery() {
        let dir = TempDir::new().unwrap();
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        supply(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "73"),
                ("status", "Discharging"),
            ],
        );
        let st = power(dir.path()).read();
        assert!(st.has_battery);
        assert_eq!(st.percent, 73);
        assert!(!st.on_ac);
        assert!(!st.charging);
    }

    #[test]
    fn laptop_charging() {
        let dir = TempDir::new().unwrap();
        supply(dir.path(), "ADP1", &[("type", "Mains"), ("online", "1")]);
        supply(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "40"),
                ("status", "Charging"),
            ],
        );
        let st = power(dir.path()).read();
        assert!(st.on_ac);
        assert!(st.charging);
    }

    #[test]
    fn plugged_in_and_full_is_on_mains_but_not_charging() {
        let dir = TempDir::new().unwrap();
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "1")]);
        supply(
            dir.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "100"), ("status", "Full")],
        );
        let st = power(dir.path()).read();
        assert!(st.on_ac);
        assert!(!st.charging);
    }

    #[test]
    fn without_mains_entry_battery_says_plugged_in() {
        let dir = TempDir::new().unwrap();
        supply(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("capacity", "55"),
                ("status", "Not charging"),
            ],
        );
        assert!(power(dir.path()).read().on_ac);
    }

    #[test]
    fn mouse_battery_is_not_computers() {
        let dir = TempDir::new().unwrap();
        supply(
            dir.path(),
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("capacity", "12"),
                ("status", "Discharging"),
            ],
        );
        assert!(!power(dir.path()).read().has_battery);

        supply(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("scope", "System"),
                ("capacity", "80"),
                ("status", "Discharging"),
            ],
        );
        assert_eq!(power(dir.path()).read().percent, 80);
    }

    #[test]
    fn two_batteries_show_their_average() {
        let dir = TempDir::new().unwrap();
        supply(
            dir.path(),
            "BAT0",
            &[("type", "Battery"), ("capacity", "100"), ("status", "Full")],
        );
        supply(
            dir.path(),
            "BAT1",
            &[
                ("type", "Battery"),
                ("capacity", "41"),
                ("status", "Discharging"),
            ],
        );
        assert_eq!(power(dir.path()).read().percent, 71);
    }
}

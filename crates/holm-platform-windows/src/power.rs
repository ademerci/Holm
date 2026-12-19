//! Windows `PowerPlatform` adapter (`WindowsPowerPlatform` in `WindowsDevicePlatforms.cs`).

use std::mem::zeroed;
use std::sync::Arc;

use holm_platform::{EventHub, PowerPlatform, PowerState, Subscription};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::logic::power::decode_power_status;
use crate::win32::msg_loop::{MsgRegSlot, register_power, unregister_power};

pub struct WindowsPowerPlatform {
    changed: EventHub<()>,
    sleeping: EventHub<bool>,
    slot: MsgRegSlot,
}

impl Default for WindowsPowerPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsPowerPlatform {
    pub fn new() -> Self {
        Self {
            changed: EventHub::new(),
            sleeping: EventHub::new(),
            slot: MsgRegSlot::default(),
        }
    }
}

impl Drop for WindowsPowerPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl PowerPlatform for WindowsPowerPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn subscribe_sleeping(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.sleeping.subscribe(Arc::new(move |&s| cb(s)))
    }

    fn start(&self) {
        let ch = self.changed.clone();
        let sl = self.sleeping.clone();
        self.slot.start(
            move || {
                register_power(
                    Arc::new(move || ch.emit(&())),
                    Arc::new(move |sleeping| sl.emit(&sleeping)),
                )
            },
            unregister_power,
        );
    }

    fn stop(&self) {
        self.slot.stop(unregister_power);
    }

    fn read(&self) -> PowerState {
        let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return PowerState::default();
        }
        decode_power_status(
            status.ACLineStatus,
            status.BatteryFlag,
            status.BatteryLifePercent,
        )
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn power_platform_reads_system_status() {
        let power = WindowsPowerPlatform::new();
        let st = power.read();
        assert!(st.percent >= 0);
    }
}

//! Windows `BluetoothPlatform` adapter (`WindowsBluetoothPlatform` in `WindowsDevicePlatforms.cs`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use holm_platform::{BluetoothDeviceState, BluetoothPlatform, BoxFuture, PairedDevice};

use crate::logic::bluetooth::BtDevice;
use crate::win32::async_bridge::spawn_mta_future;
use crate::win32::winrt_abi::Radio;
use crate::win32::{bluetooth_battery, bluetooth_control};

pub struct WindowsBluetoothPlatform {
    radio: Arc<Mutex<Option<Radio>>>,
    paired_cache: Mutex<HashMap<String, BtDevice>>,
}

impl Default for WindowsBluetoothPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsBluetoothPlatform {
    pub fn new() -> Self {
        Self {
            radio: Arc::new(Mutex::new(None)),
            paired_cache: Mutex::new(HashMap::new()),
        }
    }
}

impl BluetoothPlatform for WindowsBluetoothPlatform {
    fn scan_batteries(&self) -> Vec<BluetoothDeviceState> {
        bluetooth_battery::scan()
            .into_iter()
            .map(|d| {
                let glyph = d.glyph().to_string();
                let is_connected = d.is_connected();
                BluetoothDeviceState {
                    address: d.address,
                    name: d.name,
                    glyph,
                    battery: d.battery,
                    is_connected,
                }
            })
            .collect()
    }

    fn radio_async(&self) -> BoxFuture<'_, Option<bool>> {
        let radio_slot = Arc::clone(&self.radio);
        spawn_mta_future(move || {
            let mut guard = radio_slot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_none() {
                *guard = bluetooth_control::find_bluetooth_radio();
            }
            guard.as_ref().and_then(bluetooth_control::radio_is_on)
        })
    }

    fn set_radio_async(&self, on: bool) -> BoxFuture<'_, bool> {
        let radio_slot = Arc::clone(&self.radio);
        spawn_mta_future(move || {
            let radio = {
                let mut guard = radio_slot.lock().unwrap_or_else(|e| e.into_inner());
                if guard.is_none() {
                    *guard = bluetooth_control::find_bluetooth_radio();
                }
                guard.clone()
            };
            radio.is_some_and(|r| bluetooth_control::set_radio_state(&r, on))
        })
    }

    fn paired(&self) -> Vec<PairedDevice> {
        let entries = bluetooth_control::paired();
        let mut cache = HashMap::new();
        let mut out = Vec::with_capacity(entries.len());
        for (dev, can_connect) in entries {
            let key = dev.address.to_ascii_uppercase();
            let glyph = dev.glyph().to_string();
            let connected = dev.connected == Some(true);
            let battery = dev.battery;
            let name = dev.name.clone();
            let id = dev.address.clone();
            cache.entry(key).or_insert(dev);
            out.push(PairedDevice {
                id,
                name,
                glyph,
                connected,
                battery,
                can_connect,
            });
        }
        *self.paired_cache.lock().unwrap_or_else(|e| e.into_inner()) = cache;
        out
    }

    fn set_connected(&self, id: &str, connect: bool) -> bool {
        let dev = {
            let guard = self.paired_cache.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(&id.to_ascii_uppercase()).cloned()
        };
        dev.is_some_and(|d| bluetooth_control::set_connected(&d, connect))
    }

    fn settings_link(&self) -> Option<&str> {
        Some("ms-settings:bluetooth")
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn bluetooth_settings_link_and_unknown_connect() {
        let bt = WindowsBluetoothPlatform::new();
        assert_eq!(bt.settings_link(), Some("ms-settings:bluetooth"));
        assert!(!bt.set_connected("000000000000", true));
    }
}

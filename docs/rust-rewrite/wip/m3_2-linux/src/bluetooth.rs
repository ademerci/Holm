//! BlueZ `ObjectManager` Bluetooth device batteries, paired devices, and radio control.

use std::collections::HashMap;

use holm_platform::{
    BluetoothDeviceState, BluetoothPlatform, BoxFuture, DeviceGlyphs, PairedDevice,
};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::bus::{Bus, value_bool, value_text};
use crate::media::number;

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

#[derive(Clone)]
pub struct LinuxBluetoothPlatform {
    bus: Bus,
}

impl Default for LinuxBluetoothPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxBluetoothPlatform {
    pub fn new() -> Self {
        Self::with_bus(Bus::system().clone())
    }

    pub fn with_bus(bus: Bus) -> Self {
        Self { bus }
    }

    async fn get_managed_objects(&self) -> Option<ManagedObjects> {
        self.bus
            .call_body(
                "org.bluez",
                "/",
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
                &(),
            )
            .await
    }

    async fn adapter(&self) -> Option<(String, bool)> {
        let objects = self.get_managed_objects().await?;
        let mut paths: Vec<_> = objects.into_iter().collect();
        paths.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        for (path, interfaces) in paths {
            if let Some(adapter) = interfaces.get("org.bluez.Adapter1") {
                let powered = adapter
                    .get("Powered")
                    .and_then(|v| value_bool(v))
                    .unwrap_or(false);
                return Some((path.to_string(), powered));
            }
        }
        None
    }

    /// Maps a freedesktop icon name from BlueZ `Device1.Icon` to a `HolmIcons.ttf` glyph.
    pub fn glyph_for(icon: &str) -> &'static str {
        match icon {
            "audio-headset" | "audio-headphones" | "audio-card" | "audio-speakers" => {
                DeviceGlyphs::HEADPHONES
            }
            "input-mouse" => DeviceGlyphs::MOUSE,
            "input-keyboard" => DeviceGlyphs::KEYBOARD,
            "input-gaming" => DeviceGlyphs::CONTROLLER,
            "input-tablet" => DeviceGlyphs::PEN,
            "phone" => DeviceGlyphs::PHONE,
            "computer" => DeviceGlyphs::COMPUTER,
            _ => DeviceGlyphs::OTHER,
        }
    }

    fn text(values: &HashMap<String, OwnedValue>, key: &str) -> String {
        values.get(key).map(|v| value_text(v)).unwrap_or_default()
    }

    fn flag(values: &HashMap<String, OwnedValue>, key: &str) -> bool {
        values
            .get(key)
            .and_then(|v| value_bool(v))
            .unwrap_or(false)
    }
}

impl BluetoothPlatform for LinuxBluetoothPlatform {
    fn scan_batteries(&self) -> Vec<BluetoothDeviceState> {
        let mut found = Vec::new();
        let Some(objects) = crate::block_on(self.get_managed_objects()) else {
            return found;
        };
        for interfaces in objects.values() {
            let Some(device) = interfaces.get("org.bluez.Device1") else {
                continue;
            };
            let Some(battery) = interfaces.get("org.bluez.Battery1") else {
                continue;
            };
            let Some(percent) = battery.get("Percentage").and_then(|v| number(v)) else {
                continue;
            };

            let address = Self::text(device, "Address");
            let mut name = Self::text(device, "Alias");
            if name.is_empty() {
                name = Self::text(device, "Name");
            }
            if address.is_empty() || name.is_empty() {
                continue;
            }
            let is_connected = Self::flag(device, "Connected");
            let glyph = Self::glyph_for(&Self::text(device, "Icon")).to_string();
            found.push(BluetoothDeviceState {
                address,
                name,
                glyph,
                battery: (percent as i32).clamp(0, 100),
                is_connected,
            });
        }
        found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        found
    }

    fn radio_async(&self) -> BoxFuture<'_, Option<bool>> {
        Box::pin(async move { self.adapter().await.map(|(_, powered)| powered) })
    }

    fn set_radio_async(&self, on: bool) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let Some((path, _)) = self.adapter().await else {
                return false;
            };
            self.bus
                .set_prop(
                    "org.bluez",
                    &path,
                    "org.bluez.Adapter1",
                    "Powered",
                    Value::Bool(on),
                )
                .await;
            true
        })
    }

    fn paired(&self) -> Vec<PairedDevice> {
        let mut found = Vec::new();
        let Some(objects) = crate::block_on(self.get_managed_objects()) else {
            return found;
        };
        for (path, interfaces) in objects {
            let Some(device) = interfaces.get("org.bluez.Device1") else {
                continue;
            };
            if !Self::flag(device, "Paired") {
                continue;
            }
            let mut name = Self::text(device, "Alias");
            if name.is_empty() {
                name = Self::text(device, "Name");
            }
            let connected = Self::flag(device, "Connected");
            let battery = interfaces
                .get("org.bluez.Battery1")
                .and_then(|b| b.get("Percentage"))
                .and_then(|v| number(v))
                .map(|n| (n as i32).clamp(0, 100))
                .unwrap_or(-1);
            found.push(PairedDevice {
                id: path.to_string(),
                name,
                glyph: Self::glyph_for(&Self::text(device, "Icon")).to_string(),
                connected,
                battery,
                can_connect: true,
            });
        }
        found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        found
    }

    fn set_connected(&self, id: &str, connect: bool) -> bool {
        let method = if connect { "Connect" } else { "Disconnect" };
        crate::block_on(
            self.bus
                .call_no_args("org.bluez", id, "org.bluez.Device1", method),
        )
    }

    fn settings_link(&self) -> Option<&str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bluetooth_device_gets_icon_of_its_kind() {
        let cases = [
            ("audio-headset", DeviceGlyphs::HEADPHONES),
            ("audio-headphones", DeviceGlyphs::HEADPHONES),
            ("input-mouse", DeviceGlyphs::MOUSE),
            ("input-keyboard", DeviceGlyphs::KEYBOARD),
            ("input-gaming", DeviceGlyphs::CONTROLLER),
            ("phone", DeviceGlyphs::PHONE),
            ("", DeviceGlyphs::OTHER),
            ("something-new", DeviceGlyphs::OTHER),
        ];
        for (icon, glyph) in cases {
            assert_eq!(LinuxBluetoothPlatform::glyph_for(icon), glyph);
        }
    }
}

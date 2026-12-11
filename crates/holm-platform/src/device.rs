use std::future::ready;
use std::sync::Arc;

use crate::{BoxFuture, Subscription};

/// The computer's own battery: whether there is one, how full, and whether it is plugged in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerState {
    pub has_battery: bool,
    pub percent: i32,
    pub on_ac: bool,
    pub charging: bool,
}

/// The computer's battery and sleep/wake notifications.
pub trait PowerPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn subscribe_sleeping(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn read(&self) -> PowerState;
}

/// Fallback when no power backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPowerPlatform;

impl PowerPlatform for NoPowerPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn subscribe_sleeping(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn read(&self) -> PowerState {
        PowerState::default()
    }
}

/// A Bluetooth device and the battery level the system knows for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceState {
    pub address: String,
    pub name: String,
    pub glyph: String,
    pub battery: i32,
    pub is_connected: bool,
}

/// A paired Bluetooth device; `can_connect` indicates whether Holm can ask it to connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub connected: bool,
    pub battery: i32,
    pub can_connect: bool,
}

/// Icon codepoints in `HolmIcons.ttf` for Bluetooth device kinds (`tools/icon-font/icons.txt`).
pub struct DeviceGlyphs;

impl DeviceGlyphs {
    pub const HEADPHONES: &'static str = "\u{E7F6}";
    pub const MOUSE: &'static str = "\u{E962}";
    pub const KEYBOARD: &'static str = "\u{E765}";
    pub const CONTROLLER: &'static str = "\u{E7FC}";
    pub const PEN: &'static str = "\u{EDC6}";
    pub const PHONE: &'static str = "\u{E8EA}";
    pub const COMPUTER: &'static str = "\u{E7F8}";
    pub const OTHER: &'static str = "\u{E702}";
}

/// Bluetooth devices, batteries, and radio control.
pub trait BluetoothPlatform: Send + Sync {
    fn scan_batteries(&self) -> Vec<BluetoothDeviceState>;
    fn radio_async(&self) -> BoxFuture<'_, Option<bool>>;
    fn set_radio_async(&self, on: bool) -> BoxFuture<'_, bool>;
    fn paired(&self) -> Vec<PairedDevice>;
    fn set_connected(&self, id: &str, connect: bool) -> bool;
    fn settings_link(&self) -> Option<&str>;
}

/// Fallback when no Bluetooth backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoBluetoothPlatform;

impl BluetoothPlatform for NoBluetoothPlatform {
    fn scan_batteries(&self) -> Vec<BluetoothDeviceState> {
        Vec::new()
    }
    fn radio_async(&self) -> BoxFuture<'_, Option<bool>> {
        Box::pin(ready(None))
    }
    fn set_radio_async(&self, _on: bool) -> BoxFuture<'_, bool> {
        Box::pin(ready(false))
    }
    fn paired(&self) -> Vec<PairedDevice> {
        Vec::new()
    }
    fn set_connected(&self, _id: &str, _connect: bool) -> bool {
        false
    }
    fn settings_link(&self) -> Option<&str> {
        None
    }
}

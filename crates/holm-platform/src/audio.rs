use std::sync::Arc;

use crate::{ScreenImage, Subscription};

/// A place sound can go: its id, the name people know it by, and an icon glyph for its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub glyph: String,
}

impl AudioOutput {
    pub const SPEAKERS: &'static str = "\u{E7F5}";
    pub const HEADPHONES: &'static str = "\u{E7F6}";
    pub const HEADSET: &'static str = "\u{E95B}";
    pub const DISPLAY: &'static str = "\u{E7F4}";
}

/// The system's sound output: volume, mute, output devices, and equalizer level meter.
pub trait AudioPlatform: Send + Sync {
    fn subscribe_volume_changed(&self, cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription;
    fn subscribe_default_device_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn try_get_volume(&self) -> Option<(f32, bool)>;
    fn set_volume(&self, level: f32);
    fn set_mute(&self, mute: bool);
    fn toggle_mute(&self);
    fn start_meter(&self);
    fn stop_meter(&self);
    fn meter_working(&self) -> bool;
    fn meter_bar(&self, bar: usize, bars: usize) -> f32;
    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>);
    fn set_default_output(&self, id: &str) -> bool;
}

/// Fallback when no audio backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAudioPlatform;

impl AudioPlatform for NoAudioPlatform {
    fn subscribe_volume_changed(&self, _cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn subscribe_default_device_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn try_get_volume(&self) -> Option<(f32, bool)> {
        None
    }
    fn set_volume(&self, _level: f32) {}
    fn set_mute(&self, _mute: bool) {}
    fn toggle_mute(&self) {}
    fn start_meter(&self) {}
    fn stop_meter(&self) {}
    fn meter_working(&self) -> bool {
        false
    }
    fn meter_bar(&self, _bar: usize, _bars: usize) -> f32 {
        0.0
    }
    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>) {
        (Vec::new(), None)
    }
    fn set_default_output(&self, _id: &str) -> bool {
        false
    }
}

/// An app in the mixer: all its sound streams under one slider.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolumeEntry {
    pub key: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}

/// An app's icon: a picture file the app can open, or the pixels themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppIcon {
    File(String),
    Pixels(ScreenImage),
}

/// Per-application audio session volumes (Windows: CoreAudio; Linux: PulseAudio/PipeWire sink inputs).
pub trait AppVolumePlatform: Send + Sync {
    fn supported(&self) -> bool;
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn read(&self) -> Vec<AppVolumeEntry>;
    fn set_volume(&self, key: &str, level: f32);
    fn set_mute(&self, key: &str, mute: bool);
    fn icon_of(&self, key: &str) -> Option<AppIcon>;
}

/// Fallback for systems that cannot control per-app volumes.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAppVolumePlatform;

impl AppVolumePlatform for NoAppVolumePlatform {
    fn supported(&self) -> bool {
        false
    }
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn read(&self) -> Vec<AppVolumeEntry> {
        Vec::new()
    }
    fn set_volume(&self, _key: &str, _level: f32) {}
    fn set_mute(&self, _key: &str, _mute: bool) {}
    fn icon_of(&self, _key: &str) -> Option<AppIcon> {
        None
    }
}

//! Windows CoreAudio / WASAPI `AudioPlatform` adapter (`WindowsAudioPlatform.cs`).

use std::sync::Arc;

use holm_platform::{AudioOutput, AudioPlatform, EventHub, Subscription};

use crate::win32::audio_meter::AudioMeter;
use crate::win32::volume_service::VolumeService;

pub struct WindowsAudioPlatform {
    volume: VolumeService,
    meter: AudioMeter,
    volume_changed: EventHub<(f32, bool)>,
    default_device_changed: EventHub<()>,
}

impl Default for WindowsAudioPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAudioPlatform {
    pub fn new() -> Self {
        let volume_changed = EventHub::new();
        let default_device_changed = EventHub::new();

        let vc = volume_changed.clone();
        let dc = default_device_changed.clone();
        let volume = VolumeService::speakers(
            Arc::new(move |level, muted| vc.emit(&(level, muted))),
            Arc::new(move || dc.emit(&())),
        );

        Self {
            volume,
            meter: AudioMeter::new(),
            volume_changed,
            default_device_changed,
        }
    }
}

impl AudioPlatform for WindowsAudioPlatform {
    fn subscribe_volume_changed(&self, cb: Arc<dyn Fn(f32, bool) + Send + Sync>) -> Subscription {
        self.volume_changed
            .subscribe(Arc::new(move |&(level, muted)| cb(level, muted)))
    }

    fn subscribe_default_device_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.default_device_changed
            .subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        self.volume.bind();
    }

    fn stop(&self) {
        self.meter.stop();
        self.volume.shutdown();
    }

    fn try_get_volume(&self) -> Option<(f32, bool)> {
        self.volume.try_get()
    }

    fn set_volume(&self, level: f32) {
        self.volume.set_level(level);
    }

    fn set_mute(&self, mute: bool) {
        self.volume.set_mute(mute);
    }

    fn toggle_mute(&self) {
        self.volume.toggle_mute();
    }

    fn start_meter(&self) {
        self.meter.start();
    }

    fn stop_meter(&self) {
        self.meter.stop();
    }

    fn meter_working(&self) -> bool {
        self.meter.working()
    }

    fn meter_bar(&self, bar: usize, bars: usize) -> f32 {
        self.meter.bar(bar, bars)
    }

    fn outputs(&self) -> (Vec<AudioOutput>, Option<String>) {
        self.volume.outputs()
    }

    fn set_default_output(&self, id: &str) -> bool {
        self.volume.set_default(id)
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn audio_platform_initial_state_and_lifecycle() {
        let audio = WindowsAudioPlatform::new();
        assert!(!audio.meter_working());
        assert_eq!(audio.meter_bar(0, 8), 0.0);
        audio.start();
        audio.stop();
    }
}

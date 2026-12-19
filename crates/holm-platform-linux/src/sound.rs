//! Freedesktop sound-theme alarm playback (`paplay`/`pw-play`) and private temp-file WAV
//! playback with synthesized 22050 Hz 16-bit mono fallback beeps.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use holm_core::security::SecurityGuards;
use holm_platform::SoundPlatform;

use crate::file_checks;
use crate::x11::find_exe;

const PLAYERS: &[&str] = &["paplay", "pw-play", "aplay"];
const ALARM_SOUNDS: &[&str] = &[
    "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga",
    "/usr/share/sounds/freedesktop/stereo/complete.oga",
    "/usr/share/sounds/freedesktop/stereo/bell.oga",
];

static BEEPS: LazyLock<Vec<u8>> = LazyLock::new(|| LinuxSoundPlatform::tone(880.0, 0.12, 0.10, 3));

struct WavCache {
    file: Option<PathBuf>,
    last_bytes: Option<Vec<u8>>,
}

pub struct LinuxSoundPlatform {
    cache: Mutex<WavCache>,
}

impl Default for LinuxSoundPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxSoundPlatform {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(WavCache {
                file: None,
                last_bytes: None,
            }),
        }
    }

    /// Generates a 16-bit mono PCM WAV at 22050 Hz containing `count` sine beeps with short fade-in/out.
    pub fn tone(hz: f64, beep: f64, gap: f64, count: usize) -> Vec<u8> {
        const RATE: usize = 22_050;
        let beep_samples = (RATE as f64 * beep) as usize;
        let gap_samples = (RATE as f64 * gap) as usize;
        let fade = (RATE / 200).max(1) as f64;
        let samples = count * (beep_samples + gap_samples);
        let data_bytes = (samples * 2) as u32;

        let mut out = Vec::with_capacity(44 + samples * 2);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&(RATE as u32).to_le_bytes());
        out.extend_from_slice(&((RATE * 2) as u32).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());

        for _ in 0..count {
            for i in 0..beep_samples {
                let edge = i.min(beep_samples - i) as f64;
                let envelope = (edge / fade).min(1.0);
                let val = (2.0 * std::f64::consts::PI * hz * (i as f64) / (RATE as f64)).sin()
                    * envelope
                    * 0.35
                    * (i16::MAX as f64);
                out.extend_from_slice(&(val as i16).to_le_bytes());
            }
            for _ in 0..gap_samples {
                out.extend_from_slice(&0i16.to_le_bytes());
            }
        }
        out
    }

    fn play_file(file: &Path, ogg_only: bool) -> bool {
        for &player in PLAYERS {
            if ogg_only && player == "aplay" {
                continue;
            }
            let Some(exe) = find_exe(player) else {
                continue;
            };
            let mut cmd = Command::new(exe);
            if player == "aplay" {
                cmd.arg("-q");
            }
            cmd.arg(file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Ok(mut child) = cmd.spawn() {
                // Reap asynchronously so we don't accumulate zombies.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return true;
            }
        }
        false
    }
}

impl Drop for LinuxSoundPlatform {
    fn drop(&mut self) {
        if let Ok(mut cache) = self.cache.lock()
            && let Some(file) = cache.file.take()
        {
            let _ = fs::remove_file(file);
        }
    }
}

impl SoundPlatform for LinuxSoundPlatform {
    fn play_alarm(&self) {
        for sound in ALARM_SOUNDS {
            let p = Path::new(sound);
            if p.exists() && Self::play_file(p, true) {
                return;
            }
        }
        self.play_wav(&BEEPS);
    }

    fn play_wav(&self, wav: &[u8]) {
        if wav.is_empty() {
            return;
        }
        let mut old_file: Option<PathBuf> = None;
        let file = {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            let valid_cached = cache.last_bytes.as_deref() == Some(wav)
                && cache
                    .file
                    .as_deref()
                    .is_some_and(|p| file_checks::is_regular_file(p, 16 * 1024 * 1024));
            if !valid_cached {
                old_file = cache.file.take();
                let Ok(dir) = SecurityGuards::get_private_temp_directory("Sound") else {
                    return;
                };
                let Ok((created, mut f)) =
                    SecurityGuards::create_private_temp_file(&dir, ".wav", Some("sound-"))
                else {
                    return;
                };
                if f.write_all(wav).is_err() {
                    let _ = fs::remove_file(&created);
                    return;
                }
                cache.file = Some(created);
                cache.last_bytes = Some(wav.to_vec());
            }
            match cache.file.clone() {
                Some(p) => p,
                None => return,
            }
        };

        if let Some(old) = old_file
            && old != file
        {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(10));
                let _ = fs::remove_file(old);
            });
        }

        Self::play_file(&file, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_beeps_are_playable_wav() {
        let wav = LinuxSoundPlatform::tone(880.0, 0.12, 0.10, 3);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let riff_size = u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_size, wav.len() - 8);
        let data_size = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_size, wav.len() - 44);
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        assert_eq!(rate, 22_050);
        assert!(wav[44..].iter().any(|&b| b != 0));
    }
}

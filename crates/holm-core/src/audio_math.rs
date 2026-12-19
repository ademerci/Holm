use std::sync::Mutex;

pub use crate::system::app_volume_list::{AppVolume, AppVolumeList, AudioSessionInfo};

#[derive(Debug)]
struct EnvelopeState {
    levels: [f32; LevelEnvelope::HISTORY],
    write: usize,
    peak: f32,
}

impl Default for EnvelopeState {
    fn default() -> Self {
        Self {
            levels: [0.0; LevelEnvelope::HISTORY],
            write: 0,
            peak: LevelEnvelope::MIN_PEAK,
        }
    }
}

/// Pure-arithmetic audio RMS envelope with quick attack, slow release, and automatic gain.
pub struct LevelEnvelope {
    state: Mutex<EnvelopeState>,
}

impl Default for LevelEnvelope {
    fn default() -> Self {
        Self::new()
    }
}

impl LevelEnvelope {
    pub const HISTORY: usize = 64;
    pub const STEP: usize = 4;
    pub const ATTACK: f32 = 0.7;
    pub const RELEASE: f32 = 0.15;
    pub const MIN_PEAK: f32 = 0.02;
    pub const PEAK_FALL: f32 = 0.995;

    pub fn new() -> Self {
        Self {
            state: Mutex::new(EnvelopeState::default()),
        }
    }

    /// Takes the level of one chunk (RMS of its samples, 0 to 1).
    pub fn push(&self, rms: f32) {
        let rms = if rms.is_finite() {
            rms.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let mut st = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.peak = rms.max(st.peak * Self::PEAK_FALL).max(Self::MIN_PEAK);
        let level = if rms < 0.0005 {
            0.0
        } else {
            (rms / st.peak).clamp(0.0, 1.0).powf(0.8)
        };
        let last = st.levels[(st.write + Self::HISTORY - 1) % Self::HISTORY];
        let smoothed = if level > last {
            last + (level - last) * Self::ATTACK
        } else {
            last + (level - last) * Self::RELEASE
        };
        let write = st.write;
        st.levels[write % Self::HISTORY] = smoothed;
        st.write = (write + 1) % Self::HISTORY;
    }

    /// Returns the level shown by `bar` out of `bars` (the last bar is the newest chunk).
    pub fn bar(&self, bar: usize, bars: usize) -> f32 {
        if bars == 0 {
            return 0.0;
        }
        let clamped_bar = bar.min(bars - 1);
        let back = (bars - 1 - clamped_bar) * Self::STEP + 1;
        let st = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.levels[(st.write + Self::HISTORY * 2 - back) % Self::HISTORY]
    }

    pub fn clear(&self) {
        let mut st = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        st.levels.fill(0.0);
        st.peak = Self::MIN_PEAK;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_attack_release_agc_and_clear() {
        let env = LevelEnvelope::new();

        // Non-finite inputs treated as 0
        env.push(f32::NAN);
        assert_eq!(env.bar(3, 4), 0.0);

        // Loud impulse triggers 0.7 attack to full height (normalized by peak=0.5)
        env.push(0.5);
        assert!((env.bar(3, 4) - 0.7).abs() < 1e-6);

        // Silence decays by (1 - 0.15) = 0.85 per step
        env.push(0.0);
        assert!((env.bar(3, 4) - 0.7 * 0.85).abs() < 1e-6);

        // History staggering: 4 bars spaced by STEP = 4
        for _ in 0..4 {
            env.push(0.5);
        }
        let newest = env.bar(3, 4);
        let prev = env.bar(2, 4);
        assert!(newest > 0.8 && prev > 0.4);

        env.clear();
        assert_eq!(env.bar(3, 4), 0.0);
        assert_eq!(env.bar(0, 0), 0.0);
    }
}

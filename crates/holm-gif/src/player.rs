use std::sync::Arc;

use crate::decoder::{GifAnimation, GifFrame};

/// Pure-Rust GIF animation playback state machine with a 25 fps (`>= 40 ms`) cap
/// and attachment/visibility/hover/active-window gating.
#[derive(Debug, Clone)]
pub struct GifPlaybackState {
    animation: Arc<GifAnimation>,
    frame_index: usize,
    attached: bool,
    visible: bool,
    hover_only: bool,
    hovered: bool,
    window_active: bool,
    animate_enabled: bool,
    last_tick_ms: Option<u64>,
}

impl GifPlaybackState {
    /// Minimum per-frame interval (25 fps cap), matching `GifPlayer.MinFrameDelay`.
    pub const MIN_FRAME_DELAY_MS: u32 = 40;

    pub fn new(animation: Arc<GifAnimation>, animate_enabled: bool, hover_only: bool) -> Self {
        Self {
            animation,
            frame_index: 0,
            attached: true,
            visible: true,
            hover_only,
            hovered: false,
            window_active: true,
            animate_enabled,
            last_tick_ms: None,
        }
    }

    pub fn set_attached(&mut self, attached: bool) {
        self.attached = attached;
        if !self.should_tick() {
            self.last_tick_ms = None;
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if !self.should_tick() {
            self.last_tick_ms = None;
        }
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        self.hovered = hovered;
        if !self.should_tick() {
            self.last_tick_ms = None;
        }
    }

    pub fn set_window_active(&mut self, active: bool) {
        self.window_active = active;
        if !self.should_tick() {
            self.last_tick_ms = None;
        }
    }

    pub fn set_animate_enabled(&mut self, enabled: bool) {
        self.animate_enabled = enabled;
        if !self.should_tick() {
            self.last_tick_ms = None;
        }
    }

    pub fn should_tick(&self) -> bool {
        self.attached
            && self.visible
            && self.window_active
            && self.animate_enabled
            && (!self.hover_only || self.hovered)
            && self.animation.frames.len() >= 2
            && self.animation.frames.len() == self.animation.delays_ms.len()
            && self.animation.total_duration_ms > 0
    }

    pub fn current_delay_ms(&self) -> u32 {
        self.animation
            .delays_ms
            .get(self.frame_index)
            .copied()
            .unwrap_or(Self::MIN_FRAME_DELAY_MS)
            .max(Self::MIN_FRAME_DELAY_MS)
    }

    pub fn next_delay_ms(&self) -> Option<u32> {
        self.should_tick().then(|| self.current_delay_ms())
    }

    pub fn next_tick_in_ms(&self, now_ms: u64) -> Option<u64> {
        if !self.should_tick() {
            return None;
        }
        let delay = self.current_delay_ms() as u64;
        Some(match self.last_tick_ms {
            None => delay,
            Some(last) => delay.saturating_sub(now_ms.saturating_sub(last)),
        })
    }

    /// Advances to the next frame if `should_tick()` is true and at least
    /// `current_delay_ms()` has elapsed since `last_tick_ms`.
    ///
    /// On the first call after creation or after resuming from a pause, sets the
    /// baseline `last_tick_ms = Some(now_ms)` and returns `None`.
    pub fn advance_if_due(&mut self, now_ms: u64) -> Option<usize> {
        if !self.should_tick() {
            self.last_tick_ms = None;
            return None;
        }
        let Some(last) = self.last_tick_ms else {
            self.last_tick_ms = Some(now_ms);
            return None;
        };
        let elapsed = now_ms.saturating_sub(last);
        if elapsed < self.current_delay_ms() as u64 {
            return None;
        }
        self.frame_index = (self.frame_index + 1) % self.animation.frames.len();
        self.last_tick_ms = Some(now_ms);
        Some(self.frame_index)
    }

    pub fn frame_index(&self) -> usize {
        self.frame_index
    }

    pub fn current_frame(&self) -> Option<&GifFrame> {
        self.animation.frames.get(self.frame_index)
    }

    pub fn animation(&self) -> &Arc<GifAnimation> {
        &self.animation
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::GifPlaybackState;
    use crate::decoder::{GifAnimation, GifFrame, PixelFormat};

    fn make_anim(delays_ms: Vec<u32>) -> Arc<GifAnimation> {
        let frames: Vec<GifFrame> = (0..delays_ms.len())
            .map(|i| GifFrame {
                width: 1,
                height: 1,
                pixels: vec![i as u8, 0, 0, 255],
            })
            .collect();
        let total_duration_ms = delays_ms.iter().map(|&d| d as u64).sum();
        let bytes = frames.iter().map(|f| f.pixels.len()).sum();
        Arc::new(GifAnimation {
            width: 1,
            height: 1,
            format: PixelFormat::Rgba8Premul,
            frames,
            delays_ms,
            total_duration_ms,
            bytes,
        })
    }

    #[test]
    fn clamps_frame_delays_to_25_fps() {
        let anim = make_anim(vec![10, 20, 40, 80]);
        let mut player = GifPlaybackState::new(anim, true, false);

        assert_eq!(player.current_delay_ms(), 40);
        assert_eq!(player.advance_if_due(1000), None); // sets baseline
        assert_eq!(player.advance_if_due(1039), None);
        assert_eq!(player.advance_if_due(1040), Some(1));
        assert_eq!(player.current_delay_ms(), 40);
        assert_eq!(player.advance_if_due(1079), None);
        assert_eq!(player.advance_if_due(1080), Some(2));
        assert_eq!(player.current_delay_ms(), 40);
        assert_eq!(player.advance_if_due(1120), Some(3));
        assert_eq!(player.current_delay_ms(), 80);
        assert_eq!(player.advance_if_due(1199), None);
        assert_eq!(player.advance_if_due(1200), Some(0));
    }

    #[test]
    fn gating_pauses_and_resets_baseline_on_resume() {
        let anim = make_anim(vec![50, 50]);
        let mut player = GifPlaybackState::new(anim, true, true);

        // hover_only requires hovered
        assert!(!player.should_tick());
        assert_eq!(player.next_delay_ms(), None);
        assert_eq!(player.next_tick_in_ms(100), None);
        assert_eq!(player.advance_if_due(100), None);

        player.set_hovered(true);
        assert!(player.should_tick());
        assert_eq!(player.advance_if_due(100), None); // baseline = 100
        assert_eq!(player.next_tick_in_ms(120), Some(30));

        // Window loses focus -> stops & clears baseline
        player.set_window_active(false);
        assert!(!player.should_tick());
        assert_eq!(player.advance_if_due(5000), None);

        // Resume after 5000ms: must NOT jump immediately
        player.set_window_active(true);
        assert_eq!(player.advance_if_due(5100), None); // fresh baseline = 5100
        assert_eq!(player.advance_if_due(5149), None);
        assert_eq!(player.advance_if_due(5150), Some(1));

        // Attached / visible / animate_enabled gates
        player.set_visible(false);
        assert!(!player.should_tick());
        player.set_visible(true);
        player.set_attached(false);
        assert!(!player.should_tick());
        player.set_attached(true);
        player.set_animate_enabled(false);
        assert!(!player.should_tick());
    }

    #[test]
    fn single_frame_never_ticks() {
        let anim = make_anim(vec![100]);
        let mut player = GifPlaybackState::new(anim, true, false);
        assert!(!player.should_tick());
        assert_eq!(player.advance_if_due(100), None);
        assert_eq!(player.advance_if_due(1000), None);
        assert_eq!(player.frame_index(), 0);
        assert!(player.current_frame().is_some());
    }
}

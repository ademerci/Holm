//! Global hotkey registration, `HideNotch` visibility/opacity lifecycle, and shortcut changes
//! (`Holm.App/NotchWindow.HotKey.cs`).

use holm_core::settings::AppSettings;
use holm_platform::{HotKeyCombo, HotKeyPlatform};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotKeyToggleAction {
    NoOp,
    ShowAndExpandFadeIn,
    EndTypingAndCollapse,
    Expand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutApplyOutcome {
    Unchanged,
    Applied {
        combo: HotKeyCombo,
        peek: Option<(String, String)>,
    },
    Taken {
        attempted: HotKeyCombo,
        kept: HotKeyCombo,
        peek: (String, String),
    },
}

#[derive(Debug, Clone, Copy)]
struct OpacityFade {
    from: f64,
    to: f64,
    started_s: f64,
    duration_s: f64,
    hide_on_complete: bool,
}

/// Manages `HotKeyCombo`, `HideNotch` / `HiddenByChoice`, pop-out clearing, and cubic opacity fades.
#[derive(Debug)]
pub struct HotKeyController {
    pub shown_by_shortcut: bool,
    pub hot_key_failed: bool,
    pub opacity: f64,
    pub window_visible: bool,
    fade: Option<OpacityFade>,
}

impl Default for HotKeyController {
    fn default() -> Self {
        Self {
            shown_by_shortcut: false,
            hot_key_failed: false,
            opacity: 1.0,
            window_visible: true,
            fade: None,
        }
    }
}

impl HotKeyController {
    pub fn shortcut(settings: &AppSettings) -> HotKeyCombo {
        HotKeyCombo::parse(Some(&settings.hot_key_combo))
    }

    /// True when the notch is intentionally hidden right now (not just because of fullscreen).
    pub fn hidden_by_choice(&self, settings: &AppSettings) -> bool {
        settings.hide_notch && !self.shown_by_shortcut && !self.hot_key_failed
    }

    /// Starts global hotkey registration. Returns an optional `(title, subtitle)` peek message if
    /// registration failed while `hide_notch` is active.
    pub fn start(
        &mut self,
        settings: &AppSettings,
        hot_key: &dyn HotKeyPlatform,
    ) -> Option<(String, String)> {
        hot_key.stop();
        self.hot_key_failed = false;
        if !settings.hot_key && !settings.hide_notch {
            return None;
        }
        let combo = Self::shortcut(settings);
        if hot_key.start_with(Some(&combo)) {
            return None;
        }
        self.hot_key_failed = true;
        if settings.hide_notch {
            Some((
                format!("{combo} is taken by another app"),
                "The notch stays visible · choose another shortcut in Settings".to_string(),
            ))
        } else {
            None
        }
    }

    /// Processes a hotkey press (`ToggleFromKeyboard`).
    pub fn toggle_from_keyboard(
        &mut self,
        settings: &AppSettings,
        hovered: bool,
        hidden_for_fullscreen: bool,
        animations: bool,
        now_s: f64,
    ) -> HotKeyToggleAction {
        if settings.hide_notch && !hovered {
            if hidden_for_fullscreen {
                return HotKeyToggleAction::NoOp;
            }
            self.shown_by_shortcut = true;
            self.show_window(true, animations, now_s);
            return HotKeyToggleAction::ShowAndExpandFadeIn;
        }
        if hovered {
            HotKeyToggleAction::EndTypingAndCollapse
        } else {
            HotKeyToggleAction::Expand
        }
    }

    /// Called after the notch closes: hides a `HideNotch` window after fading out over 220 ms.
    pub fn hide_again_after_collapse(
        &mut self,
        settings: &AppSettings,
        animations: bool,
        now_s: f64,
    ) -> bool {
        if !settings.hide_notch || !self.shown_by_shortcut {
            return false;
        }
        self.shown_by_shortcut = false;
        self.start_fade(0.0, 0.220, animations, true, now_s);
        true
    }

    pub fn show_window(&mut self, fade_in: bool, animations: bool, now_s: f64) {
        if self.window_visible {
            if fade_in && self.opacity < 1.0 {
                self.start_fade(1.0, 0.160, animations, false, now_s);
            }
            return;
        }
        if fade_in && animations {
            self.opacity = 0.0;
        }
        self.window_visible = true;
        if fade_in {
            self.start_fade(1.0, 0.160, animations, false, now_s);
        } else {
            self.opacity = 1.0;
            self.fade = None;
        }
    }

    pub fn apply_hide_notch(
        &mut self,
        settings: &AppSettings,
        hidden_for_fullscreen: bool,
        now_s: f64,
    ) -> bool {
        if hidden_for_fullscreen {
            return false;
        }
        if self.hidden_by_choice(settings) {
            self.fade = None;
            self.window_visible = false;
            true
        } else {
            self.fade = None;
            self.opacity = 1.0;
            self.show_window(false, settings.animations, now_s);
            false
        }
    }

    pub fn set_hide_notch(
        &mut self,
        settings: &mut AppSettings,
        on: bool,
        hot_key: &dyn HotKeyPlatform,
        hidden_for_fullscreen: bool,
        now_s: f64,
    ) -> Option<(String, String)> {
        settings.hide_notch = on;
        settings.save();
        self.shown_by_shortcut = false;
        let peek = self.start(settings, hot_key);
        self.apply_hide_notch(settings, hidden_for_fullscreen, now_s);
        peek
    }

    /// Attempts to register `picked`; reverts to previous combo if taken.
    pub fn try_apply_shortcut(
        &mut self,
        settings: &mut AppSettings,
        hot_key: &dyn HotKeyPlatform,
        picked: HotKeyCombo,
    ) -> ShortcutApplyOutcome {
        let old = Self::shortcut(settings);
        if picked == old {
            self.start(settings, hot_key);
            return ShortcutApplyOutcome::Unchanged;
        }
        settings.hot_key_combo = picked.to_string();
        let _ = self.start(settings, hot_key);
        if self.hot_key_failed {
            settings.hot_key_combo = old.to_string();
            let _ = self.start(settings, hot_key);
            return ShortcutApplyOutcome::Taken {
                attempted: picked.clone(),
                kept: old.clone(),
                peek: (
                    format!("{picked} is taken by another app"),
                    format!("The shortcut stays {old}"),
                ),
            };
        }
        settings.save();
        let peek = if self.hidden_by_choice(settings) {
            None
        } else {
            Some((
                format!("Shortcut: {picked}"),
                "Opens and closes the notch from anywhere".to_string(),
            ))
        };
        ShortcutApplyOutcome::Applied {
            combo: picked,
            peek,
        }
    }

    fn start_fade(
        &mut self,
        to: f64,
        duration_s: f64,
        animations: bool,
        hide_on_complete: bool,
        now_s: f64,
    ) {
        if !animations || duration_s <= 0.0 {
            self.opacity = to;
            self.fade = None;
            if hide_on_complete && to <= 0.0 {
                self.window_visible = false;
                self.opacity = 1.0;
            }
            return;
        }
        self.fade = Some(OpacityFade {
            from: self.opacity,
            to,
            started_s: now_s,
            duration_s,
            hide_on_complete,
        });
    }

    pub fn is_fading(&self) -> bool {
        self.fade.is_some()
    }

    /// Steps opacity fade at `now_s`. Returns `true` if fade continues; sets `window_visible`
    /// when a collapse-hide fade finishes.
    pub fn step_fade(
        &mut self,
        settings: &AppSettings,
        hovered: bool,
        now_s: f64,
    ) -> bool {
        let Some(f) = self.fade else {
            return false;
        };
        let t = ((now_s - f.started_s) / f.duration_s).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.opacity = f.from + (f.to - f.from) * eased;
        if t < 1.0 {
            return true;
        }
        self.fade = None;
        if f.hide_on_complete {
            if !self.hidden_by_choice(settings) || hovered {
                self.opacity = 1.0;
            } else {
                self.window_visible = false;
                self.opacity = 1.0;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::{HotKeyModifiers, Subscription};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockHotKey {
        accept: AtomicBool,
    }
    impl HotKeyPlatform for MockHotKey {
        fn subscribe_pressed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
            Subscription::empty()
        }
        fn start(&self) -> bool {
            self.accept.load(Ordering::SeqCst)
        }
        fn start_with(&self, _combo: Option<&HotKeyCombo>) -> bool {
            self.accept.load(Ordering::SeqCst)
        }
        fn stop(&self) {}
    }

    #[test]
    fn hide_notch_shortcut_cycle_and_taken_fallback() {
        let mut settings = AppSettings::default();
        let hk_ok = MockHotKey {
            accept: AtomicBool::new(true),
        };
        let hk_busy = MockHotKey {
            accept: AtomicBool::new(false),
        };
        let mut ctrl = HotKeyController::default();

        // Hide the notch -> window stays hidden unless shown by shortcut
        assert!(ctrl.set_hide_notch(&mut settings, true, &hk_ok, false, 0.0).is_none());
        assert!(ctrl.hidden_by_choice(&settings));
        assert!(!ctrl.window_visible);

        // Press shortcut -> shows window with fade-in and expands
        let act = ctrl.toggle_from_keyboard(&settings, false, false, true, 1.0);
        assert_eq!(act, HotKeyToggleAction::ShowAndExpandFadeIn);
        assert!(ctrl.window_visible);
        assert!(!ctrl.hidden_by_choice(&settings));
        assert!(ctrl.is_fading());
        while ctrl.step_fade(&settings, true, 1.5) {}
        assert_eq!(ctrl.opacity, 1.0);

        // Collapse again -> fades out and hides
        assert!(ctrl.hide_again_after_collapse(&settings, true, 2.0));
        while ctrl.step_fade(&settings, false, 2.5) {}
        assert!(!ctrl.window_visible);
        assert_eq!(ctrl.opacity, 1.0);

        // Taken shortcut reverts to old combo cleanly
        let alt_shift = HotKeyCombo::new(HotKeyModifiers::ALT | HotKeyModifiers::SHIFT, "K");
        match ctrl.try_apply_shortcut(&mut settings, &hk_busy, alt_shift) {
            ShortcutApplyOutcome::Taken { kept, .. } => {
                assert_eq!(kept.to_string(), "Ctrl+H");
                assert_eq!(settings.hot_key_combo, "Ctrl+H");
            }
            other => panic!("expected Taken, got {other:?}"),
        }
    }
}

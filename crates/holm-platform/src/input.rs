use std::sync::Arc;

use crate::Subscription;

/// What the formats on the clipboard say about its content, on each system's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipPrivacy {
    /// Ordinary content.
    Keep,
    /// The app asked clipboard tools to leave it alone: don't keep it.
    Skip,
    /// A password manager marked it secret: don't read it, don't keep it.
    Private,
}

/// Shared clipboard format privacy classifier (`IClipboardPlatform.cs`).
pub struct ClipboardFormats;

impl ClipboardFormats {
    /// Judges the clipboard by the names of its formats and optional Windows `CanIncludeInClipboardHistory`.
    pub fn judge<I>(formats: I, history_allowed: Option<bool>) -> ClipPrivacy
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut skip = history_allowed == Some(false);
        for format in formats {
            match format.as_ref() {
                "ExcludeClipboardContentFromMonitorProcessing" | "x-kde-passwordManagerHint" => {
                    return ClipPrivacy::Private;
                }
                "Clipboard Viewer Ignore" => {
                    skip = true;
                }
                _ => {}
            }
        }
        if skip {
            ClipPrivacy::Skip
        } else {
            ClipPrivacy::Keep
        }
    }
}

/// Clipboard change notifications and optional owner process name.
pub trait ClipboardPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
    fn owner_process(&self) -> Option<String> {
        None
    }
}

/// Fallback when no clipboard backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoClipboardPlatform;

impl ClipboardPlatform for NoClipboardPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
}

/// Caps Lock state change listener.
pub trait CapsLockPlatform: Send + Sync {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start(&self);
    fn stop(&self);
}

/// Fallback when no Caps Lock backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoCapsLockPlatform;

impl CapsLockPlatform for NoCapsLockPlatform {
    fn subscribe_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) {}
    fn stop(&self) {}
}

/// Global `Ctrl+H` hotkey listener.
pub trait HotKeyPlatform: Send + Sync {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    /// Returns `false` when another app already holds the combination.
    fn start(&self) -> bool;
    fn stop(&self);
}

/// Fallback when no global hotkey backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoHotKeyPlatform;

impl HotKeyPlatform for NoHotKeyPlatform {
    fn subscribe_pressed(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(&self) -> bool {
        false
    }
    fn stop(&self) {}
}

/// Reports pointer clicks outside Holm's own windows while watching is active.
pub trait ClickAwayPlatform: Send + Sync {
    fn subscribe_clicked_elsewhere(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    fn watch(&self, on: bool);
}

/// Fallback when no click-away backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoClickAwayPlatform;

impl ClickAwayPlatform for NoClickAwayPlatform {
    fn subscribe_clicked_elsewhere(&self, _cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn watch(&self, _on: bool) {}
}

/// Hardware volume/media keys intercepted when "Volume and media only in the notch" is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    VolumeMute,
    VolumeDown,
    VolumeUp,
    NextTrack,
    PreviousTrack,
    StopMedia,
    PlayPause,
}

/// Shared volume step math (2% steps matching Windows `MathF.Round` round-half-to-even).
pub struct MediaKeysMath;

impl MediaKeysMath {
    pub fn step(level: f32, up: bool) -> f32 {
        let clamped = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let percent = (clamped * 100.0).round_ties_even() as i32;
        let next = if up {
            (percent / 2 + 1) * 2
        } else {
            (percent + 1) / 2 * 2 - 2
        };
        (next.clamp(0, 100) as f32) / 100.0
    }
}

/// Hardware volume and media key interception.
pub trait MediaKeysPlatform: Send + Sync {
    fn is_supported(&self) -> bool;
    fn start(
        &self,
        takes: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
        press: Arc<dyn Fn(MediaKey) + Send + Sync>,
    ) -> bool;
    fn stop(&self);
}

/// Fallback when hardware media key interception is unsupported.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoMediaKeysPlatform;

impl MediaKeysPlatform for NoMediaKeysPlatform {
    fn is_supported(&self) -> bool {
        false
    }
    fn start(
        &self,
        _takes: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
        _press: Arc<dyn Fn(MediaKey) + Send + Sync>,
    ) -> bool {
        false
    }
    fn stop(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_formats_judge_parity() {
        assert_eq!(
            ClipboardFormats::judge(
                ["text/plain", "ExcludeClipboardContentFromMonitorProcessing"],
                None
            ),
            ClipPrivacy::Private
        );
        assert_eq!(
            ClipboardFormats::judge(["text/plain", "x-kde-passwordManagerHint"], None),
            ClipPrivacy::Private
        );
        // Private overrides Skip even if both markers exist
        assert_eq!(
            ClipboardFormats::judge(
                ["Clipboard Viewer Ignore", "x-kde-passwordManagerHint"],
                Some(false)
            ),
            ClipPrivacy::Private
        );
        assert_eq!(
            ClipboardFormats::judge(["Clipboard Viewer Ignore", "UTF8_STRING"], None),
            ClipPrivacy::Skip
        );
        assert_eq!(
            ClipboardFormats::judge(["Text"], Some(false)),
            ClipPrivacy::Skip
        );
        assert_eq!(
            ClipboardFormats::judge(["Text"], Some(true)),
            ClipPrivacy::Keep
        );
        assert_eq!(
            ClipboardFormats::judge(["Text".to_string(), "image/png".to_string()], None),
            ClipPrivacy::Keep
        );
        assert_eq!(
            ClipboardFormats::judge(std::iter::empty::<&str>(), Some(false)),
            ClipPrivacy::Skip
        );
        assert_eq!(
            ClipboardFormats::judge(std::iter::empty::<&str>(), None),
            ClipPrivacy::Keep
        );
    }

    #[test]
    fn media_keys_math_step_parity_and_bankers_rounding() {
        let cases = [
            (0.38f32, true, 0.40f32),
            (0.38f32, false, 0.36f32),
            (0.37f32, true, 0.38f32),
            (0.37f32, false, 0.36f32),
            (0.0f32, false, 0.0f32),
            (0.01f32, false, 0.0f32),
            (1.0f32, true, 1.0f32),
            (0.99f32, true, 1.0f32),
            (0.50f32, true, 0.52f32),
            (0.51f32, true, 0.52f32),
            (0.51f32, false, 0.50f32),
            // Banker's rounding (round-half-to-even) boundaries matching C# MathF.Round:
            // 0.375 * 100 = 37.5 -> 38 (even), so up => 40, down => 36.
            (0.375f32, true, 0.40f32),
            (0.375f32, false, 0.36f32),
            // 0.005 * 100 = 0.5 -> 0 (even), so up => 2, down => 0.
            (0.005f32, true, 0.02f32),
            (0.005f32, false, 0.0f32),
            // 0.015 * 100 = 1.5 -> 2 (even), so up => 4, down => 0.
            (0.015f32, true, 0.04f32),
            (0.015f32, false, 0.0f32),
            // Out-of-range & non-finite guards:
            (-0.5f32, false, 0.0f32),
            (-0.5f32, true, 0.02f32),
            (1.5f32, true, 1.0f32),
            (f32::NAN, false, 0.0f32),
            (f32::NAN, true, 0.02f32),
            (f32::INFINITY, true, 0.02f32),
        ];
        for (level, up, expected) in cases {
            let actual = MediaKeysMath::step(level, up);
            assert!(
                (actual - expected).abs() < 1e-5,
                "step({level}, {up}) = {actual}, expected {expected}"
            );
        }
    }
}

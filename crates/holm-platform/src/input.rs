use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};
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

/// Modifier keys of a [`HotKeyCombo`].
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct HotKeyModifiers(u32);

impl HotKeyModifiers {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1);
    pub const ALT: Self = Self(2);
    pub const SHIFT: Self = Self(4);
    pub const WIN: Self = Self(8);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn from_bits_truncate(bits: u32) -> Self {
        Self(bits & (Self::CTRL.0 | Self::ALT.0 | Self::SHIFT.0 | Self::WIN.0))
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }
}

impl BitOr for HotKeyModifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for HotKeyModifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for HotKeyModifiers {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for HotKeyModifiers {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

/// The key combination that opens and closes the notch from anywhere (`Ctrl+H` by default).
///
/// A letter (`A`–`Z`), digit (`0`–`9`), `F1`–`F12`, or `Space`, with at least `Ctrl`, `Alt`,
/// or `Win` (`Shift` alone would take a letter from typing); F-keys may stand alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HotKeyCombo {
    pub modifiers: HotKeyModifiers,
    pub key: String,
}

impl Default for HotKeyCombo {
    fn default() -> Self {
        Self::default_combo()
    }
}

impl HotKeyCombo {
    pub fn new(modifiers: HotKeyModifiers, key: impl Into<String>) -> Self {
        Self {
            modifiers,
            key: key.into(),
        }
    }

    /// Default shortcut (`Ctrl+H`).
    pub fn default_combo() -> Self {
        Self {
            modifiers: HotKeyModifiers::CTRL,
            key: "H".to_string(),
        }
    }

    /// Whether `key` is one the combination may use: `A`–`Z`, `0`–`9`, `F1`–`F12`, `Space`.
    pub fn is_key(key: &str) -> bool {
        let bytes = key.as_bytes();
        if bytes.len() == 1 {
            return bytes[0].is_ascii_uppercase() || bytes[0].is_ascii_digit();
        }
        if key == "Space" {
            return true;
        }
        if (bytes.len() == 2 || bytes.len() == 3)
            && bytes[0] == b'F'
            && bytes[1..].iter().all(|b| b.is_ascii_digit())
            && let Ok(n) = key[1..].parse::<u32>()
        {
            return (1..=12).contains(&n);
        }
        false
    }

    pub fn is_function_key(&self) -> bool {
        self.key.len() > 1 && self.key.starts_with('F')
    }

    /// A key with `Ctrl`, `Alt` or `Win`, or an F-key on its own.
    pub fn is_valid(&self) -> bool {
        Self::is_key(&self.key)
            && (self.is_function_key()
                || self
                    .modifiers
                    .intersects(HotKeyModifiers::CTRL | HotKeyModifiers::ALT | HotKeyModifiers::WIN))
    }

    /// Parses `"Ctrl+Alt+N"` (any order and case; `"Control"`, `"Super"`, `"Meta"`, `"Cmd"` too);
    /// falls back to [`Self::default_combo()`] for anything invalid.
    pub fn parse(text: Option<&str>) -> Self {
        let Some(text) = text else {
            return Self::default_combo();
        };
        if text.trim().is_empty() {
            return Self::default_combo();
        }
        let mut mods = HotKeyModifiers::NONE;
        let mut key: Option<String> = None;
        for raw in text.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            match raw.to_lowercase().as_str() {
                "ctrl" | "control" => mods |= HotKeyModifiers::CTRL,
                "alt" => mods |= HotKeyModifiers::ALT,
                "shift" => mods |= HotKeyModifiers::SHIFT,
                "win" | "super" | "meta" | "cmd" => mods |= HotKeyModifiers::WIN,
                "space" => key = Some("Space".to_string()),
                _ => key = Some(raw.to_uppercase()),
            }
        }
        match key {
            Some(k) => {
                let combo = Self {
                    modifiers: mods,
                    key: k,
                };
                if combo.is_valid() {
                    combo
                } else {
                    Self::default_combo()
                }
            }
            None => Self::default_combo(),
        }
    }

    /// Windows: the virtual-key code (`RegisterHotKey`).
    pub fn windows_virtual_key(&self) -> u32 {
        if self.key == "Space" {
            return 0x20;
        }
        if self.is_function_key()
            && let Ok(n) = self.key[1..].parse::<u32>()
            && (1..=12).contains(&n)
        {
            return 0x70 + (n - 1);
        }
        u32::from(self.key.as_bytes().first().copied().unwrap_or(b'H'))
    }

    /// Windows: `MOD_ALT` (1), `MOD_CONTROL` (2), `MOD_SHIFT` (4), `MOD_WIN` (8).
    pub fn windows_modifiers(&self) -> u32 {
        (if self.modifiers.contains(HotKeyModifiers::ALT) {
            1
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::CTRL) {
            2
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::SHIFT) {
            4
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::WIN) {
            8
        } else {
            0
        })
    }

    /// X11: the keysym (lowercase letters, digits, `XK_F1`…, `XK_space`).
    pub fn x11_keysym(&self) -> u32 {
        if self.key == "Space" {
            return 0x20;
        }
        if self.is_function_key()
            && let Ok(n) = self.key[1..].parse::<u32>()
            && (1..=12).contains(&n)
        {
            return 0xFFBE + n - 1;
        }
        u32::from(
            self.key
                .as_bytes()
                .first()
                .copied()
                .unwrap_or(b'h')
                .to_ascii_lowercase(),
        )
    }

    /// X11: `ShiftMask` (1), `ControlMask` (4), `Mod1` (Alt, 8), `Mod4` (Super, 64).
    pub fn x11_modifiers(&self) -> u32 {
        (if self.modifiers.contains(HotKeyModifiers::SHIFT) {
            1
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::CTRL) {
            4
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::ALT) {
            8
        } else {
            0
        }) | (if self.modifiers.contains(HotKeyModifiers::WIN) {
            64
        } else {
            0
        })
    }
}

impl fmt::Display for HotKeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (flag, name) in [
            (HotKeyModifiers::CTRL, "Ctrl"),
            (HotKeyModifiers::ALT, "Alt"),
            (HotKeyModifiers::SHIFT, "Shift"),
            (HotKeyModifiers::WIN, "Win"),
        ] {
            if self.modifiers.contains(flag) {
                if !first {
                    f.write_str("+")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        if !first {
            f.write_str("+")?;
        }
        f.write_str(&self.key)
    }
}

/// Global hotkey listener (`Ctrl+H` by default).
pub trait HotKeyPlatform: Send + Sync {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription;
    /// Registers the default combination (`Ctrl+H`). Returns `false` when another app already holds it.
    fn start(&self) -> bool;
    /// Registers `combo` (`None` uses `Ctrl+H`). Returns `false` when another app already holds it.
    fn start_with(&self, combo: Option<&HotKeyCombo>) -> bool {
        let _ = combo;
        self.start()
    }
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
    fn start_with(&self, _combo: Option<&HotKeyCombo>) -> bool {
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

    #[test]
    fn hotkey_combo_reads_and_writes_shortcut() {
        let cases = [
            ("Ctrl+H", "Ctrl+H"),
            ("alt+ctrl+n", "Ctrl+Alt+N"),
            ("Control + Shift + 5", "Ctrl+Shift+5"),
            ("Super+Space", "Win+Space"),
            ("F9", "F9"),
            ("Shift+F12", "Shift+F12"),
        ];
        for (text, written) in cases {
            assert_eq!(HotKeyCombo::parse(Some(text)).to_string(), written);
        }
    }

    #[test]
    fn hotkey_combo_anything_unusable_falls_back_to_ctrl_h() {
        let bad = [
            None,
            Some(""),
            Some("   "),
            Some("H"),           // a letter alone would take it from typing
            Some("Shift+H"),     // Shift alone too
            Some("Ctrl+Escape"), // not a key the shortcut takes
            Some("Ctrl+F13"),
            Some("Ctrl+F0"),
            Some("Ctrl+Alt"), // no key
        ];
        for text in bad {
            assert_eq!(
                HotKeyCombo::parse(text),
                HotKeyCombo::default_combo(),
                "case {text:?}"
            );
        }
    }

    #[test]
    fn hotkey_combo_windows_and_x11_get_their_own_codes() {
        let combo = HotKeyCombo::parse(Some("Ctrl+Alt+N"));
        assert_eq!(combo.windows_virtual_key(), b'N' as u32);
        assert_eq!(combo.windows_modifiers(), 2 | 1); // MOD_CONTROL | MOD_ALT
        assert_eq!(combo.x11_keysym(), b'n' as u32);
        assert_eq!(combo.x11_modifiers(), 4 | 8); // ControlMask | Mod1

        let f5 = HotKeyCombo::parse(Some("Win+F5"));
        assert_eq!(f5.windows_virtual_key(), 0x74);
        assert_eq!(f5.windows_modifiers(), 8);
        assert_eq!(f5.x11_keysym(), 0xFFC2);
        assert_eq!(f5.x11_modifiers(), 64);

        assert_eq!(
            HotKeyCombo::parse(Some("Ctrl+Space")).windows_virtual_key(),
            0x20
        );
        assert_eq!(HotKeyCombo::parse(Some("Ctrl+Space")).x11_keysym(), 0x20);
    }
}

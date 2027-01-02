//! Widget rules that take numbers from the design (step 4): switch knob, battery, equaliser and volume bar,
//! pressed scales, text on accent.

use holm_view::design::fixed;

/// An sRGB colour `0xRRGGBB`.
pub type Rgb = u32;

/// The `0xRRGGBB` part of a colour of `holm_view::design` (S4 step 5: no colour literal in `holm-ui`).
pub const fn rgb(c: holm_view::design::Argb) -> Rgb {
    c << 8 >> 8
}

/// Near-black of the chapter.
pub const NEAR_BLACK: Rgb = rgb(fixed::NEAR_BLACK);
pub const WHITE: Rgb = rgb(fixed::WHITE);
pub const BLACK: Rgb = rgb(fixed::BLACK);

/// Relative luminance of an sRGB colour (WCAG), the formula `look.md` uses.
pub fn luminance(c: Rgb) -> f64 {
    let lin = |v: u32| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c >> 16 & 0xFF) + 0.7152 * lin(c >> 8 & 0xFF) + 0.0722 * lin(c & 0xFF)
}

/// `(L1 + 0.05) / (L2 + 0.05)` with the lighter one on top.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Classic switch knob (DSN-035): white, unless white's contrast against the toggle colour is under 1.3.
pub fn classic_knob(toggle: Rgb) -> Rgb {
    if contrast(WHITE, toggle) < 1.3 {
        NEAR_BLACK
    } else {
        WHITE
    }
}

/// Instrument switch: knob and outline colour, `5C5E63` off, the toggle colour on.
pub fn instrument_knob(toggle: Rgb, on: bool) -> Rgb {
    if on {
        toggle
    } else {
        rgb(fixed::INSTRUMENT_SWITCH_OFF)
    }
}

/// Text on the main button (DSN-041, `look.md`): white if its contrast is at least 3, else `0B0B0C`.
pub fn on_accent(accent: Rgb) -> Rgb {
    if contrast(WHITE, accent) >= 3.0 {
        WHITE
    } else {
        NEAR_BLACK
    }
}

/// Initials on a face: black or white, whichever contrasts more (DSN-041).
pub fn initials_ink(face: Rgb) -> Rgb {
    if contrast(BLACK, face) >= contrast(WHITE, face) {
        BLACK
    } else {
        WHITE
    }
}

/// Pressed scales (DSN-033).
pub const PRESSED_BUTTON: f32 = 0.86;
pub const PRESSED_ROW: f32 = 0.98;
pub const PRESSED_PILL: f32 = 0.94;

/// Ink alphas of notch buttons and rows (DSN-033) by pointer state: (rest, hover, pressed).
pub const BUTTON_INK: (u8, u8, u8) = (0x00, 0x1F, 0x33);
pub const ROW_INK: (u8, u8, u8) = (0x14, 0x24, 0x33);
pub const ROW_INK_INSTRUMENT: (u8, u8, u8) = (0x00, 0x0D, 0x1A);
/// The open tool's button stays lit.
pub const OPEN_TOOL_INK: u8 = 0x29;

/// Battery fill colour (DSN-036).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryFill {
    /// Green `30D158` with the white bolt.
    Charging,
    /// Red `FF453A`.
    Low,
    /// The design's ink.
    Ink,
}

/// Fill colour and length in px of a battery at `p` percent.
pub fn battery(p: f32, charging: bool) -> (BatteryFill, f32) {
    let p = p.clamp(0.0, 100.0);
    let fill = if charging {
        BatteryFill::Charging
    } else if p <= 20.0 {
        BatteryFill::Low
    } else {
        BatteryFill::Ink
    };
    (fill, (18.0 * p / 100.0).max(2.0))
}

/// Speaker symbol of the volume bar (DSN-037) in Holm Icons: muted or under 0.5 %, under 34 %, under 67 %, louder.
pub fn speaker_symbol(level: f32, muted: bool) -> char {
    let pct = level * 100.0;
    if muted || pct < 0.5 {
        '\u{E74F}'
    } else if pct < 34.0 {
        '\u{E993}'
    } else if pct < 67.0 {
        '\u{E994}'
    } else {
        '\u{E995}'
    }
}

/// The volume bar's text: the translation of "Muted", or the percentage for the `"{0}%"` template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeText {
    Muted,
    Percent(u32),
}

pub fn volume_text(level: f32, muted: bool) -> VolumeText {
    if muted {
        VolumeText::Muted
    } else {
        VolumeText::Percent((level.clamp(0.0, 1.0) * 100.0).round() as u32)
    }
}

/// Equaliser bar heights with animations off (DSN-037).
pub const EQ_STILL: [f32; 4] = [0.45, 0.85, 0.60, 0.75];

/// Slider fill length: none when empty, else at least as long as the bar is thick (DSN-034).
pub fn slider_fill(v: f32, width: f32, thick: f32) -> f32 {
    if v <= 0.0 {
        0.0
    } else {
        (v.min(1.0) * width).max(thick)
    }
}

/// Tool bar button spacing at each side (OVL-032): classic 2 px, instrument 4 px, halved to 0 and 2 above 9 buttons.
pub fn toolbar_gap(instrument: bool, buttons: usize) -> f32 {
    match (instrument, buttons > 9) {
        (false, false) => 2.0,
        (false, true) => 0.0,
        (true, false) => 4.0,
        (true, true) => 2.0,
    }
}

/// The even scale of a tool bar that is wider than its room; never above 1.
pub fn toolbar_scale(width: f32, room: f32) -> f32 {
    if width <= room || width <= 0.0 {
        1.0
    } else {
        room / width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t7_knob() {
        assert_eq!(classic_knob(0xFFFFFF), NEAR_BLACK);
        for accent in [
            0x0A84FF, 0x30D158, 0xFF453A, 0xBF5AF2, 0xFF9F0A, 0x64D2FF, 0xFF375F, 0xFFD60A,
        ] {
            assert_eq!(classic_knob(accent), WHITE, "{accent:06X}");
        }
        assert_eq!(instrument_knob(0x0A84FF, false), 0x5C5E63);
        assert_eq!(instrument_knob(0x0A84FF, true), 0x0A84FF);
    }

    #[test]
    fn t8_battery() {
        assert_eq!(battery(20.0, false).0, BatteryFill::Low);
        assert_eq!(battery(21.0, false).0, BatteryFill::Ink);
        assert_eq!(battery(5.0, true).0, BatteryFill::Charging);
        assert_eq!(battery(0.0, false).1, 2.0);
        assert_eq!(battery(150.0, false).1, 18.0);
    }

    #[test]
    fn t9_volume() {
        assert_eq!(speaker_symbol(0.0, false), '\u{E74F}');
        assert_eq!(speaker_symbol(0.5, true), '\u{E74F}');
        assert_eq!(speaker_symbol(0.33, false), '\u{E993}');
        assert_eq!(speaker_symbol(0.66, false), '\u{E994}');
        assert_eq!(speaker_symbol(0.67, false), '\u{E995}');
        assert_eq!(volume_text(0.4, true), VolumeText::Muted);
        assert_eq!(volume_text(0.24, false), VolumeText::Percent(24));
    }

    #[test]
    fn t11_accent_text_and_initials() {
        // Neon's cyan main button takes near-black text; a yellow face takes black initials.
        assert_eq!(on_accent(0x00F0FF), NEAR_BLACK);
        assert_eq!(on_accent(0x2050C0), WHITE);
        assert_eq!(initials_ink(0xFFD60A), 0x000000);
    }

    #[test]
    fn slider_fill_and_toolbar() {
        assert_eq!(slider_fill(0.0, 100.0, 4.0), 0.0);
        assert_eq!(slider_fill(0.01, 100.0, 4.0), 4.0);
        assert_eq!(slider_fill(0.5, 100.0, 4.0), 50.0);
        assert_eq!(toolbar_gap(false, 10), 0.0);
        assert_eq!(toolbar_gap(true, 9), 4.0);
        assert_eq!(toolbar_scale(300.0, 200.0), 200.0 / 300.0);
        assert_eq!(toolbar_scale(100.0, 200.0), 1.0);
    }
}

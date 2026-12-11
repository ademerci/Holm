/// A display's rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// The arithmetic of the color picker: hex codes, pixels, and where the magnifier goes.
pub struct ColorPick;

impl ColorPick {
    /// Pixels on each side of the one under the cursor that the magnifier shows.
    pub const REACH: i32 = 5;
    pub const SPAN: i32 = Self::REACH * 2 + 1;
    pub const DEFAULT_GAP: i32 = 24;

    /// `"#0A84FF"`, the way design tools and CSS want it.
    pub fn hex(r: u8, g: u8, b: u8) -> String {
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// The pixel at `(x, y)` of a 32-bit BGRA buffer, as `(r, g, b)`.
    /// Panics if out of bounds, matching C# `ColorPick.At`.
    pub fn at(bgra: &[u8], stride: usize, x: usize, y: usize) -> (u8, u8, u8) {
        let i = y * stride + x * 4;
        (bgra[i + 2], bgra[i + 1], bgra[i])
    }

    /// Bounds-checked variant of `at`.
    pub fn try_at(bgra: &[u8], stride: usize, x: usize, y: usize) -> Option<(u8, u8, u8)> {
        let row = y.checked_mul(stride)?;
        let col = x.checked_mul(4)?;
        let i = row.checked_add(col)?;
        let b = *bgra.get(i)?;
        let g = *bgra.get(i + 1)?;
        let r = *bgra.get(i + 2)?;
        Some((r, g, b))
    }

    /// How far an arrow key moves the cursor while picking: one pixel, ten with Shift. `(0, 0)` for other keys.
    pub fn step(virtual_key: u32, shift: bool) -> (i32, i32) {
        let n = if shift { 10 } else { 1 };
        match virtual_key {
            0x25 => (-n, 0), // left
            0x26 => (0, -n), // up
            0x27 => (n, 0),  // right
            0x28 => (0, n),  // down
            _ => (0, 0),
        }
    }

    /// Top-left of the magnifier: below and right of the cursor, flipped to the other side where
    /// it would leave the display. All in physical pixels.
    pub fn loupe_at(
        cursor_x: i32,
        cursor_y: i32,
        width: i32,
        height: i32,
        display: Area,
        gap: i32,
    ) -> (i32, i32) {
        let mut x = cursor_x + gap;
        let mut y = cursor_y + gap;
        if x + width > display.right {
            x = cursor_x - gap - width;
        }
        if y + height > display.bottom {
            y = cursor_y - gap - height;
        }
        x = x.min(display.right - width).max(display.left);
        y = y.min(display.bottom - height).max(display.top);
        (x, y)
    }

    pub fn loupe_at_default(
        cursor_x: i32,
        cursor_y: i32,
        width: i32,
        height: i32,
        display: Area,
    ) -> (i32, i32) {
        Self::loupe_at(cursor_x, cursor_y, width, height, display, Self::DEFAULT_GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    const DISPLAY: Area = Area::new(0, 0, 1920, 1080);

    #[test]
    fn hex_codes() {
        assert_eq!(ColorPick::hex(0, 0, 0), "#000000");
        assert_eq!(ColorPick::hex(255, 255, 255), "#FFFFFF");
        assert_eq!(ColorPick::hex(10, 132, 255), "#0A84FF");
    }

    #[test]
    fn reads_a_pixel_from_a_bgra_buffer() {
        let stride = 12;
        let mut bgra = vec![0u8; stride * 2];
        bgra[stride + 4] = 0xFF; // blue
        bgra[stride + 4 + 1] = 0x84; // green
        bgra[stride + 4 + 2] = 0x0A; // red
        assert_eq!(ColorPick::at(&bgra, stride, 1, 1), (0x0A, 0x84, 0xFF));
        assert_eq!(ColorPick::at(&bgra, stride, 0, 1), (0, 0, 0));
        assert_eq!(ColorPick::try_at(&bgra, stride, 1, 1), Some((0x0A, 0x84, 0xFF)));
        assert_eq!(ColorPick::try_at(&bgra, stride, 10, 1), None);
    }

    #[test]
    fn magnifier_sits_below_right_of_the_cursor() {
        assert_eq!(
            ColorPick::loupe_at_default(500, 300, 140, 160, DISPLAY),
            (524, 324)
        );
    }

    #[test]
    fn magnifier_flips_at_the_right_and_bottom_edges() {
        assert_eq!(
            ColorPick::loupe_at_default(1900, 300, 140, 160, DISPLAY),
            (1900 - 24 - 140, 324)
        );
        assert_eq!(
            ColorPick::loupe_at_default(500, 1000, 140, 160, DISPLAY),
            (524, 1000 - 24 - 160)
        );
    }

    #[test]
    fn magnifier_stays_on_a_display_left_of_the_main_one() {
        let left = Area::new(-2560, -200, 0, 1240);
        assert_eq!(
            ColorPick::loupe_at_default(-2560 + 10, -200, 140, 160, left),
            (-2560 + 10 + 24, -200 + 24)
        );
        assert_eq!(
            ColorPick::loupe_at_default(-10, 1240 - 10, 140, 160, left),
            (-10 - 24 - 140, 1240 - 10 - 24 - 160)
        );
    }

    #[test]
    fn settings_from_before_the_color_picker_still_load() {
        let old: AppSettings = serde_json::from_str(r#"{"ClearPasswords":false}"#).unwrap();
        assert!(!old.clear_passwords);
        assert!(old.color_picker);
    }

    #[test]
    fn arrow_keys_move_one_pixel_or_ten_with_shift() {
        let cases = [
            (0x25u32, false, -1, 0),
            (0x26u32, false, 0, -1),
            (0x27u32, false, 1, 0),
            (0x28u32, false, 0, 1),
            (0x25u32, true, -10, 0),
            (0x28u32, true, 0, 10),
            (0x0Du32, false, 0, 0),
        ];
        for (key, shift, dx, dy) in cases {
            assert_eq!(ColorPick::step(key, shift), (dx, dy));
        }
    }

    #[test]
    fn narrow_display_clamps_to_left_and_top_without_panic() {
        let narrow = Area::new(100, 50, 150, 80);
        assert_eq!(ColorPick::loupe_at(110, 60, 200, 200, narrow, 24), (100, 50));
        assert_eq!(ColorPick::REACH, 5);
        assert_eq!(ColorPick::SPAN, 11);
    }
}

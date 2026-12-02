//! Win32 overlay window style constants, rounded region math, and screen-grabber pointer math
//! (`WindowsNotchWindowPlatform.cs`, `WindowsScreenGrabber.cs`).

pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
pub const WDA_NONE: u32 = 0;
pub const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;

/// Toggles `WS_EX_NOACTIVATE` on an extended window style: clears it when `take` is `true`,
/// sets it when `take` is `false`.
pub const fn toggle_noactivate_exstyle(style: isize, take: bool) -> isize {
    if take {
        style & !WS_EX_NOACTIVATE
    } else {
        style | WS_EX_NOACTIVATE
    }
}

/// Computes `CreateRoundRectRgn` ellipse diameter (`Math.Min(radius * 2, Math.Min(width, height))`),
/// clamped to non-negative values.
pub fn round_rect_diameter(width: i32, height: i32, radius: i32) -> i32 {
    if width <= 0 || height <= 0 || radius <= 0 {
        return 0;
    }
    radius.saturating_mul(2).min(width.min(height))
}

/// Computes `(draw_x, draw_y, icon_size)` for `WindowsScreenGrabber::DrawPointer`.
/// When `scale < 1.0`, scales cursor size from 32 px down to at least 12 px; when `scale >= 1.0`,
/// passes `0` so `DrawIconEx` uses the cursor's native size.
pub fn pointer_draw_params(
    cur_x: i32,
    cur_y: i32,
    x: i32,
    y: i32,
    hot_x: i32,
    hot_y: i32,
    scale: f64,
) -> (i32, i32, i32) {
    if !scale.is_finite() || scale <= 0.0 {
        return (0, 0, 12);
    }
    let draw_x = ((cur_x - x - hot_x) as f64 * scale).round_ties_even() as i32;
    let draw_y = ((cur_y - y - hot_y) as f64 * scale).round_ties_even() as i32;
    let size = if scale < 1.0 {
        ((32.0 * scale).round_ties_even() as i32).max(12)
    } else {
        0
    };
    (draw_x, draw_y, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_round_rect_and_pointer_params() {
        assert_eq!(WS_EX_TOOLWINDOW, 0x80);
        assert_eq!(WS_EX_NOACTIVATE, 0x0800_0000);
        assert_eq!(WDA_NONE, 0);
        assert_eq!(WDA_EXCLUDEFROMCAPTURE, 0x11);

        let base = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let taken = toggle_noactivate_exstyle(base, true);
        assert_eq!(taken, WS_EX_TOOLWINDOW);
        assert_eq!(toggle_noactivate_exstyle(taken, false), base);

        assert_eq!(round_rect_diameter(560, 100, 18), 36);
        assert_eq!(round_rect_diameter(40, 20, 18), 20);
        assert_eq!(round_rect_diameter(0, 20, 18), 0);
        assert_eq!(round_rect_diameter(40, 20, -5), 0);

        assert_eq!(pointer_draw_params(110, 220, 100, 200, 2, 4, 1.0), (8, 16, 0));
        assert_eq!(pointer_draw_params(110, 220, 100, 200, 2, 4, 0.5), (4, 8, 16));
        assert_eq!(pointer_draw_params(100, 200, 0, 0, 0, 0, 0.25), (25, 50, 12));
        assert_eq!(pointer_draw_params(100, 200, 0, 0, 0, 0, 2.0), (200, 400, 0));
    }
}

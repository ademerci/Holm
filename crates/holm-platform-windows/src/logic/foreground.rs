//! Foreground notification-state classification, monitor center point, and overlay rect
//! intersection math (`WindowsForegroundPlatform.cs`, `Native.cs:42`).

/// `QUERY_USER_NOTIFICATION_STATE`: `QUNS_BUSY` (2), `QUNS_RUNNING_D3D_FULL_SCREEN` (3),
/// `QUNS_PRESENTATION_MODE` (4) indicate a fullscreen app in front.
pub const fn is_fullscreen_notification_state(state: i32) -> bool {
    matches!(state, 2..=4)
}

pub const fn monitor_center_point(x: i32, y: i32, width: i32, height: i32) -> (i32, i32) {
    (x + width / 2, y + height / 2)
}

/// Returns `true` if two `(left, top, right, bottom)` rectangles have non-empty intersection
/// (exact parity with `Native.IsCovered`).
pub const fn rects_intersect(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    !(a.0 >= b.2 || a.2 <= b.0 || a.1 >= b.3 || a.3 <= b.1)
}

/// Checks whether a reported shell fullscreen state actually represents a non-Explorer foreground
/// window covering the target monitor (`WindowsForegroundPlatform.Read`).
pub fn is_fullscreen_cover(
    notification_state: i32,
    process_name: &str,
    window_rect: Option<(i32, i32, i32, i32)>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> bool {
    if !is_fullscreen_notification_state(notification_state)
        || process_name.eq_ignore_ascii_case("explorer")
    {
        return false;
    }
    let Some((left, top, right, bottom)) = window_rect else {
        return false;
    };
    left <= x && top <= y && right >= x + width && bottom >= y + height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_state_center_and_rect_intersection() {
        for s in [2, 3, 4] {
            assert!(is_fullscreen_notification_state(s));
        }
        for s in [0, 1, 5, 6, -1] {
            assert!(!is_fullscreen_notification_state(s));
        }
        assert_eq!(monitor_center_point(100, 200, 300, 40), (250, 220));

        assert!(rects_intersect((0, 0, 100, 100), (50, 50, 150, 150)));
        // Touching edge -> non-overlapping
        assert!(!rects_intersect((0, 0, 100, 100), (100, 0, 200, 100)));
        assert!(!rects_intersect((0, 0, 100, 100), (0, 100, 100, 200)));
        // Disjoint
        assert!(!rects_intersect((0, 0, 50, 50), (60, 60, 100, 100)));
    }

    #[test]
    fn fullscreen_cover_ignores_explorer_and_tabbed_out_windows() {
        assert!(is_fullscreen_cover(
            3,
            "game",
            Some((0, 0, 1920, 1080)),
            0,
            0,
            1920,
            1080
        ));
        assert!(!is_fullscreen_cover(
            3,
            "Explorer",
            Some((0, 0, 1920, 1080)),
            0,
            0,
            1920,
            1080
        ));
        assert!(!is_fullscreen_cover(
            3,
            "notepad",
            Some((100, 100, 800, 600)),
            0,
            0,
            1920,
            1080
        ));
        assert!(!is_fullscreen_cover(3, "game", None, 0, 0, 1920, 1080));
        assert!(!is_fullscreen_cover(
            5,
            "game",
            Some((0, 0, 1920, 1080)),
            0,
            0,
            1920,
            1080
        ));
    }
}

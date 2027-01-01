//! W.5 and W.7 on numbers: screen scale, refresh, work area, and the front window's verdict.

use holm_platform::Rect;

/// W.7: `Xft.dpi` from the root window's `RESOURCE_MANAGER` text ÷ 96, else 1.0.
pub fn scale(resources: &str) -> f64 {
    resources
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == "Xft.dpi").then(|| v.trim().parse::<f64>().ok())?
        })
        .filter(|d| d.is_finite() && *d > 0.0)
        .map_or(1.0, |d| d / 96.0)
}

/// W.7: `dot_clock ÷ (htotal × vtotal)` in millihertz; none without a mode.
pub fn refresh_mhz(dot_clock: u32, htotal: u16, vtotal: u16) -> Option<u32> {
    let t = u64::from(htotal) * u64::from(vtotal);
    if t == 0 || dot_clock == 0 {
        return None;
    }
    u32::try_from(u64::from(dot_clock) * 1000 / t).ok()
}

/// The part of `a` inside `b`; none when they do not meet.
pub fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let r = (a.x + a.width).min(b.x + b.width);
    let btm = (a.y + a.height).min(b.y + b.height);
    (r > x && btm > y).then_some(Rect {
        x,
        y,
        width: r - x,
        height: btm - y,
    })
}

/// W.7: `_NET_WORKAREA` intersected with the monitor; without it, or outside, the whole monitor.
pub fn work(workarea: Option<Rect>, monitor: Rect) -> Rect {
    workarea
        .and_then(|w| intersect(w, monitor))
        .unwrap_or(monitor)
}

/// The index of the screen holding the centre of `r`.
pub fn screen_of(screens: &[Rect], r: Rect) -> Option<usize> {
    let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
    screens
        .iter()
        .position(|s| cx >= s.x && cx < s.x + s.width && cy >= s.y && cy < s.y + s.height)
}

/// W.5: `(fullscreen, maximized, on_notch_display)` of the front window; all false when it is on another screen than
/// the notch, or either is on none.
pub fn front(
    screens: &[Rect],
    notch: Rect,
    win: Rect,
    fullscreen_state: bool,
) -> (bool, bool, bool) {
    let (Some(a), Some(b)) = (screen_of(screens, win), screen_of(screens, notch)) else {
        return (false, false, false);
    };
    if a != b {
        return (false, false, false);
    }
    let s = screens[a];
    let covers = win.x <= s.x
        && win.y <= s.y
        && win.x + win.width >= s.x + s.width
        && win.y + win.height >= s.y + s.height;
    let max = i64::from(win.width) * 100 >= i64::from(s.width) * 98
        && i64::from(win.height) * 100 >= i64::from(s.height) * 85;
    (fullscreen_state || covers, max, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn scale_reads_xft_dpi() {
        assert_eq!(scale("Xft.antialias:\t1\nXft.dpi:\t144\n"), 1.5);
        assert_eq!(scale("Xft.dpi: 96"), 1.0);
        assert_eq!(scale("Xft.dpi: nope"), 1.0);
        assert_eq!(scale("Xft.dpi: -5"), 1.0);
        assert_eq!(scale(""), 1.0);
    }

    #[test]
    fn refresh_from_mode() {
        // 1920x1080 at 60 Hz: 148.5 MHz over 2200 × 1125.
        assert_eq!(refresh_mhz(148_500_000, 2200, 1125), Some(60_000));
        assert_eq!(refresh_mhz(0, 2200, 1125), None);
        assert_eq!(refresh_mhz(1, 0, 1125), None);
    }

    #[test]
    fn work_is_cut_to_the_monitor() {
        let m = r(1920, 0, 1920, 1080);
        assert_eq!(work(Some(r(0, 30, 3840, 1050)), m), r(1920, 30, 1920, 1050));
        assert_eq!(work(None, m), m);
        assert_eq!(work(Some(r(0, 0, 100, 100)), m), m);
    }

    #[test]
    fn lnx_007_front_rules() {
        let s = [r(0, 0, 1920, 1080), r(1920, 0, 1920, 1080)];
        let notch = r(800, 0, 300, 40);
        // Covers the whole screen: fullscreen (and maximized).
        assert_eq!(
            front(&s, notch, r(0, 0, 1920, 1080), false),
            (true, true, true)
        );
        // The state alone is enough.
        assert_eq!(
            front(&s, notch, r(10, 10, 100, 100), true),
            (true, false, true)
        );
        // 98 % wide and 85 % high: maximized, not fullscreen.
        assert_eq!(
            front(&s, notch, r(0, 30, 1882, 918), false),
            (false, true, true)
        );
        assert_eq!(
            front(&s, notch, r(0, 30, 1881, 918), false),
            (false, false, true)
        );
        assert_eq!(
            front(&s, notch, r(0, 30, 1882, 917), false),
            (false, false, true)
        );
        // On the other screen: nothing in front.
        assert_eq!(
            front(&s, notch, r(1920, 0, 1920, 1080), true),
            (false, false, false)
        );
        // Outside every screen.
        assert_eq!(
            front(&s, notch, r(-5000, 0, 10, 10), false),
            (false, false, false)
        );
    }
}

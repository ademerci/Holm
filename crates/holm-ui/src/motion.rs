//! `motion.md` M10: pressed icon, switch knob, minute roll, cover wash, and the wobble of the Holm window
//! (M7.4). Times are in ms since the animation began; every function is pure.

use holm_view::motion::{Curve, Feel, SNAPPY, Spring, Tolerance, Tune};
use std::f64::consts::PI;

/// Scale of a pressed icon, `t` ms after the click: .90 → 1 in 280 ms, Snappy. 1 with Animations off.
pub fn pressed_scale(t: u64, feel: &Feel) -> f64 {
    if !feel.animations {
        return 1.0;
    }
    0.9 + 0.1 * Curve::timed(SNAPPY, &Tune::from_feel(feel)).at(t as f64 / 280.0)
}

/// Switch knob position 0 .. 1 of the way, `t` ms after the flip: 240 ms of back ease-out.
pub fn knob(t: u64, feel: &Feel) -> f64 {
    if !feel.animations || t >= 240 {
        return 1.0;
    }
    let p = 1.0 - t as f64 / 240.0;
    1.0 - p * p * p + p * (PI * p).sin()
}

/// The new time of a minute roll: `(offset_y, opacity)`, or `None` when it does not roll (Animations off,
/// or the shape changed in the last 100 ms, *proposal*).
pub fn minute_roll(t: u64, feel: &Feel, shape_changed_ms_ago: Option<u64>) -> Option<(f64, f64)> {
    if !feel.animations || shape_changed_ms_ago.is_some_and(|a| a < 100) {
        return None;
    }
    let off = 9.0
        * (1.0
            - Curve::timed(holm_view::motion::BOUNCY, &Tune::from_feel(feel)).at(t as f64 / 420.0));
    let op = 0.2 + 0.8 * Curve::Linear.at(t as f64 / 260.0);
    Some((off, op))
}

/// Opacity of the cover wash: a new wash over the old in 700 ms, sine ease-out; to none in 500 ms, linear.
pub fn wash(t: u64, to_none: bool, feel: &Feel) -> f64 {
    if !feel.animations {
        return if to_none { 0.0 } else { 1.0 };
    }
    if to_none {
        1.0 - (t as f64 / 500.0).min(1.0)
    } else {
        ((t as f64 / 700.0).min(1.0) * PI / 2.0).sin()
    }
}

/// The wobble of the Holm window (M7.4): two springs resting at 0.
#[derive(Clone, Debug)]
pub struct Wobble {
    tilt: Spring,
    squash: Spring,
}

/// The drawing of one wobble frame: shear angle (radians) about the middle, then the two scales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WobbleDraw {
    pub shear: f64,
    pub sx: f64,
    pub sy: f64,
}

impl Default for Wobble {
    fn default() -> Self {
        Self::new()
    }
}

impl Wobble {
    pub fn new() -> Self {
        // The jelly values of M7.1 always: the wobble runs only with jelly on.
        let tune = Tune {
            jelly: true,
            bounce: 1.0,
        };
        let mk = |r: f64, tol: f64| {
            let mut s = Spring::new(
                0.0,
                Tolerance {
                    pos: tol,
                    speed: 0.05,
                },
            );
            s.retarget(0.0, r, 0.65, &tune);
            s
        };
        Self {
            tilt: mk(0.34, 0.01),
            squash: mk(0.29, 0.01),
        }
    }

    pub fn resting(&self) -> bool {
        self.tilt.rest && self.squash.rest
    }

    /// Snap both springs to 0: a question shows, jelly or Animations are off, or the window closes or hides.
    pub fn stop(&mut self) {
        self.tilt.snap();
        self.squash.snap();
    }

    /// One push of strength `(a, b)`; `live` false when pushes do not count (see `stop`).
    pub fn push(&mut self, a: f64, b: f64, live: bool) {
        if !live {
            self.stop();
            return;
        }
        if a == 0.0 && b == 0.0 {
            return;
        }
        self.tilt.velocity = (self.tilt.velocity + 25.0 * a).clamp(-35.0, 35.0);
        self.squash.velocity = (self.squash.velocity + 24.0 * b).clamp(-34.0, 34.0);
        self.tilt.rest = false;
        self.squash.rest = false;
    }

    /// Push of a left button released at `x` of the window width `w`.
    pub fn release(&mut self, x: f64, w: f64, live: bool) {
        self.push((x / w - 0.5).clamp(-0.5, 0.5), 1.0, live);
    }

    /// Push of a window move by `dx`, `dy` (already divided by the window's scaling).
    pub fn moved(&mut self, dx: f64, dy: f64, live: bool) {
        self.push(
            (-dx / 8.0).clamp(-1.0, 1.0),
            ((dy + dx.abs() / 4.0) / 10.0).clamp(-1.0, 1.0),
            live,
        );
    }

    /// Step by `dt_ms`, clamped to 1 .. 50 ms as in M3.
    pub fn step(&mut self, dt_ms: u64) {
        let dt = dt_ms.clamp(1, 50) as f64 / 1000.0;
        self.tilt.step(dt);
        self.squash.step(dt);
    }

    /// The transform of this moment for a window of `w` x `h`.
    pub fn draw(&self, w: f64, h: f64) -> WobbleDraw {
        let shear = 9f64.to_radians() * self.tilt.value.tanh();
        let q = 0.15 * self.squash.value.tanh();
        let sy = 1.0 - q.max(0.0);
        let sx = (1.0 + q.min(0.0)) * w / (w + shear.tan().abs() * h);
        WobbleDraw { shear, sx, sy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> Feel {
        Feel {
            animations: true,
            bounce: 1.0,
            jelly: true,
        }
    }

    #[test]
    fn hub_012_wobbling_window_is_never_cut_off() {
        let (w, h) = (900.0, 640.0);
        let mut wb = Wobble::new();
        for (a, b) in [(0.5, 1.0), (-1.0, -1.0), (1.0, 1.0), (-0.5, 0.6)] {
            for _ in 0..4 {
                wb.push(a, b, true);
            }
            for _ in 0..600 {
                wb.step(16);
                let d = wb.draw(w, h);
                // Shear first about the middle, then the scales on the sheared picture.
                let width = d.sx * (w + d.shear.tan().abs() * h);
                assert!(width <= w + 1e-9 && d.sy * h <= h + 1e-9);
            }
        }
        assert!(wb.resting());
    }

    #[test]
    fn wobble_pushes_do_not_count_when_stopped() {
        let mut wb = Wobble::new();
        wb.release(800.0, 900.0, false);
        assert!(wb.resting());
        wb.moved(0.0, 0.0, true);
        assert!(wb.resting());
        wb.moved(-40.0, 0.0, true);
        wb.step(16);
        assert!(!wb.resting() && wb.draw(900.0, 600.0).shear > 0.0);
    }

    #[test]
    fn ui_animations_are_instant_with_animations_off() {
        let off = Feel {
            animations: false,
            bounce: 1.0,
            jelly: false,
        };
        assert_eq!(pressed_scale(0, &off), 1.0);
        assert_eq!(knob(0, &off), 1.0);
        assert_eq!(minute_roll(0, &off, None), None);
        assert_eq!(wash(0, false, &off), 1.0);
        assert_eq!(pressed_scale(0, &on()), 0.9);
        assert_eq!(pressed_scale(280, &on()), 1.0);
        assert!(knob(0, &on()).abs() < 1e-9);
        assert!(knob(120, &on()) > 0.5);
        assert_eq!(minute_roll(0, &on(), Some(50)), None);
        assert_eq!(minute_roll(0, &on(), None), Some((9.0, 0.2)));
        assert_eq!(wash(500, true, &on()), 0.0);
    }
}

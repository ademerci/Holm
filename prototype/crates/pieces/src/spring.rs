//! One spring, motion.md M2, and the P2 values of M4 (no softening, no jelly).
use std::f64::consts::PI;

pub const TOL: [(f64, f64); 5] = [(0.25, 3.0), (0.25, 3.0), (0.15, 2.0), (0.1, 1.5), (0.0008, 0.015)];
pub const GROW: [(f64, f64); 5] = [(0.34, 0.63), (0.38, 0.60), (0.36, 0.64), (0.34, 0.68), (0.36, 0.63)];
pub const SHRINK: [(f64, f64); 5] = [(0.30, 0.73), (0.33, 0.75), (0.30, 0.75), (0.28, 0.85), (0.30, 0.74)];
/// width, height, radius, ear, scale
pub const CLOSED: [f64; 5] = [150.0, 30.0, 15.0, 10.0, 1.0];
pub const OPEN: [f64; 5] = [520.0, 300.0, 32.0, 10.0, 1.0];

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub response: f64,
    pub damping: f64,
    pub rest: bool,
    pub tol: (f64, f64),
}

impl Spring {
    pub fn new(value: f64, tol: (f64, f64)) -> Self {
        Spring { value, velocity: 0.0, target: value, response: 0.36, damping: 0.64, rest: true, tol }
    }

    pub fn retarget(&mut self, target: f64, (response, damping): (f64, f64)) {
        self.target = target;
        self.response = response.max(0.05);
        self.damping = damping.clamp(0.0, 1.5);
        self.rest = (self.value - target).abs() <= self.tol.0 && self.velocity.abs() <= self.tol.1;
        if self.rest {
            (self.value, self.velocity) = (target, 0.0);
        }
    }

    pub fn step(&mut self, dt: f64) {
        if dt <= 0.0 || self.rest {
            return;
        }
        let (w, d, y0, v0) = (2.0 * PI / self.response, self.damping, self.value - self.target, self.velocity);
        let (y, v) = if d < 0.9999 {
            let wd = w * (1.0 - d * d).sqrt();
            let c = (v0 + d * w * y0) / wd;
            let e = (-d * w * dt).exp();
            let (co, si) = ((wd * dt).cos(), (wd * dt).sin());
            (e * (y0 * co + c * si), e * ((c * wd - y0 * d * w) * co - (y0 * wd + c * d * w) * si))
        } else if d <= 1.0001 {
            let c = v0 + w * y0;
            let e = (-w * dt).exp();
            (e * (y0 + c * dt), e * (c - w * (y0 + c * dt)))
        } else {
            let s = (d * d - 1.0).sqrt();
            let (r1, r2) = (-w * (d - s), -w * (d + s));
            let a = (v0 - r2 * y0) / (r1 - r2);
            let b = y0 - a;
            (a * (r1 * dt).exp() + b * (r2 * dt).exp(), a * r1 * (r1 * dt).exp() + b * r2 * (r2 * dt).exp())
        };
        if y.abs() <= self.tol.0 && v.abs() <= self.tol.1 {
            (self.value, self.velocity, self.rest) = (self.target, 0.0, true);
        } else {
            (self.value, self.velocity) = (self.target + y, v);
        }
    }
}

pub fn springs(at: [f64; 5]) -> [Spring; 5] {
    std::array::from_fn(|i| Spring::new(at[i], TOL[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// prototype.md P2: a fixed 16 ms step gives the spring table within 0.001 (scale 0.00001).
    #[test]
    fn matches_spring_table() {
        let table = include_str!("../../../fixtures/spring-table.txt");
        let runs = [
            ("p2-open", CLOSED, OPEN, GROW),
            ("p2-close", OPEN, CLOSED, SHRINK),
            ("all-open", [150.0, 30.0, 15.0, 10.0, 0.7], [520.0, 300.0, 32.0, 6.0, 1.0], GROW),
            ("all-close", [520.0, 300.0, 32.0, 6.0, 1.0], [150.0, 30.0, 15.0, 10.0, 0.7], SHRINK),
        ];
        for (name, from, to, values) in runs {
            let rows: Vec<Vec<f64>> = table
                .lines()
                .filter(|l| l.split(' ').next() == Some(name))
                .map(|l| l.split(' ').skip(1).map(|v| v.parse().unwrap()).collect())
                .collect();
            assert!(rows.len() > 10, "{name}");
            let mut s = springs(from);
            for (i, sp) in s.iter_mut().enumerate() {
                sp.retarget(to[i], values[i]);
            }
            for (k, row) in rows.iter().enumerate() {
                assert_eq!(row[0], (k * 16) as f64);
                for i in 0..5 {
                    let tol = if i == 4 { 0.00001 } else { 0.001 };
                    assert!((s[i].value - row[i + 1]).abs() <= tol, "{name} {} ms spring {i}: {} vs {}", k * 16, s[i].value, row[i + 1]);
                }
                s.iter_mut().for_each(|sp| sp.step(0.016));
            }
            assert!(s.iter().all(|sp| sp.rest), "{name} rests at the table's end");
        }
    }
}

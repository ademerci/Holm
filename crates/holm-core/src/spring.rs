use std::f64::consts::PI;
use std::sync::{LazyLock, Mutex};

/// Global-equivalent spring configuration (`Bounce` and `Jelly`), also usable as an
/// explicit value type for deterministic, race-free tests and animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub bounce: f64,
    pub jelly: bool,
}

impl Default for SpringConfig {
    fn default() -> Self {
        Self {
            bounce: 1.0,
            jelly: false,
        }
    }
}

impl SpringConfig {
    pub const fn new(bounce: f64, jelly: bool) -> Self {
        Self {
            bounce: bounce.clamp(0.0, Spring::MAX_BOUNCE),
            jelly,
        }
    }

    pub const fn response_scale(self) -> f64 {
        if self.jelly { 1.6 } else { 1.0 }
    }

    pub fn soften(self, damping: f64) -> f64 {
        if damping >= 1.0 {
            damping
        } else if self.jelly {
            Spring::JELLY_DAMPING
        } else {
            1.0 - (1.0 - damping) * self.bounce
        }
    }

    pub const fn min_damping(self) -> f64 {
        if self.jelly {
            Spring::JELLY_DAMPING
        } else {
            0.25
        }
    }
}

static GLOBAL_CONFIG: LazyLock<Mutex<SpringConfig>> =
    LazyLock::new(|| Mutex::new(SpringConfig::default()));

/// A damped spring as an easing curve, worked out so it has come to rest when the animation ends.
/// With `damping` >= 1 it glides in without overshooting; below 1 it swings past the end and
/// settles back with a gentle bounce.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    damping: f64,
    omega: f64,
    damped: f64,
}

impl Spring {
    /// Highest `Bounce`: 1.5x Holm's normal swing.
    pub const MAX_BOUNCE: f64 = 1.5;
    /// Jelly's damping for moving springs and timed curves.
    pub const JELLY_DAMPING: f64 = 0.15;
    pub const JELLY_CURVE_DAMPING: f64 = 0.25;

    pub fn global_config() -> SpringConfig {
        *GLOBAL_CONFIG
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn bounce() -> f64 {
        Self::global_config().bounce
    }

    pub fn set_bounce(value: f64) {
        let mut cfg = GLOBAL_CONFIG
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cfg.bounce = value.clamp(0.0, Self::MAX_BOUNCE);
    }

    pub fn jelly() -> bool {
        Self::global_config().jelly
    }

    pub fn set_jelly(value: bool) {
        let mut cfg = GLOBAL_CONFIG
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cfg.jelly = value;
    }

    pub fn bouncy() -> Self {
        Self::bouncy_with(Self::global_config())
    }

    pub fn snappy() -> Self {
        Self::snappy_with(Self::global_config())
    }

    pub fn smooth() -> Self {
        Self::with_config(1.0, SpringConfig::default())
    }

    pub fn bouncy_with(config: SpringConfig) -> Self {
        Self::with_config(0.64, config)
    }

    pub fn snappy_with(config: SpringConfig) -> Self {
        Self::with_config(0.58, config)
    }

    pub fn response_scale() -> f64 {
        Self::global_config().response_scale()
    }

    pub fn soften(damping: f64) -> f64 {
        Self::global_config().soften(damping)
    }

    pub fn min_damping() -> f64 {
        Self::global_config().min_damping()
    }

    pub fn new(damping: f64) -> Self {
        Self::with_config(damping, Self::global_config())
    }

    pub fn with_config(damping: f64, config: SpringConfig) -> Self {
        let d = if damping < 1.0 && config.jelly {
            Self::JELLY_CURVE_DAMPING
        } else {
            config.soften(damping).clamp(0.3, 1.0)
        };
        let omega = if d >= 1.0 {
            9.23
        } else {
            (1000.0 / (1.0 - d * d).sqrt()).ln() / d
        };
        let damped = if d >= 1.0 {
            0.0
        } else {
            omega * (1.0 - d * d).sqrt()
        };
        Self {
            damping: d,
            omega,
            damped,
        }
    }

    pub fn damping(&self) -> f64 {
        self.damping
    }

    pub fn ease(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        if self.damped == 0.0 {
            return 1.0 - (-self.omega * t).exp() * (1.0 + self.omega * t);
        }
        1.0 - (-self.damping * self.omega * t).exp()
            * ((self.damped * t).cos()
                + self.damping * self.omega / self.damped * (self.damped * t).sin())
    }
}

/// Exact analytical damped harmonic oscillator for a single animated scalar.
/// Stepping preserves momentum across mid-flight target changes and is independent of frame rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringValue {
    position_tolerance: f64,
    velocity_tolerance: f64,
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub response: f64,
    pub damping: f64,
    pub is_settled: bool,
}

impl SpringValue {
    pub fn new(initial: f64) -> Self {
        Self::with_tolerances(initial, 0.25, 3.0)
    }

    pub fn with_tolerances(
        initial: f64,
        position_tolerance: f64,
        velocity_tolerance: f64,
    ) -> Self {
        Self {
            position_tolerance,
            velocity_tolerance,
            value: initial,
            velocity: 0.0,
            target: initial,
            response: 0.36,
            damping: 0.64,
            is_settled: true,
        }
    }

    pub fn snap(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
        self.is_settled = true;
    }

    pub fn retarget(&mut self, target: f64, response: f64, damping: f64) {
        self.retarget_with(target, response, damping, Spring::global_config());
    }

    pub fn retarget_with(
        &mut self,
        target: f64,
        response: f64,
        damping: f64,
        config: SpringConfig,
    ) {
        self.target = target;
        self.response = response.max(0.05) * config.response_scale();
        self.damping = config
            .soften(damping)
            .clamp(config.min_damping(), 1.5);
        self.is_settled = (self.value - self.target).abs() <= self.position_tolerance
            && self.velocity.abs() <= self.velocity_tolerance;
        if self.is_settled {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn kick(
        &mut self,
        delta_velocity: f64,
        response: Option<f64>,
        damping: Option<f64>,
    ) {
        self.kick_with(delta_velocity, response, damping, Spring::global_config());
    }

    pub fn kick_with(
        &mut self,
        delta_velocity: f64,
        response: Option<f64>,
        damping: Option<f64>,
        config: SpringConfig,
    ) {
        if let Some(r) = response {
            self.response = r.max(0.05) * config.response_scale();
        }
        if let Some(d) = damping {
            self.damping = config.soften(d).clamp(config.min_damping(), 1.5);
        }
        self.velocity += delta_velocity;
        self.is_settled = false;
    }

    /// Advances the spring by `dt` seconds; returns `true` once settled.
    pub fn step(&mut self, dt: f64) -> bool {
        if self.is_settled || dt <= 0.0 {
            return self.is_settled;
        }

        let omega = 2.0 * PI / self.response;
        let y0 = self.value - self.target;
        let v0 = self.velocity;
        let (y, v) = if self.damping < 0.9999 {
            let root = (1.0 - self.damping * self.damping).sqrt();
            let damped = omega * root;
            let decay = (-self.damping * omega * dt).exp();
            let c2 = (v0 + self.damping * omega * y0) / damped;
            let cos = (damped * dt).cos();
            let sin = (damped * dt).sin();
            let y = decay * (y0 * cos + c2 * sin);
            let v = decay
                * ((c2 * damped - y0 * self.damping * omega) * cos
                    - (y0 * damped + c2 * self.damping * omega) * sin);
            (y, v)
        } else if self.damping <= 1.0001 {
            let decay = (-omega * dt).exp();
            let c2 = v0 + omega * y0;
            let y = decay * (y0 + c2 * dt);
            let v = decay * (c2 - omega * (y0 + c2 * dt));
            (y, v)
        } else {
            let root = (self.damping * self.damping - 1.0).sqrt();
            let r1 = -omega * (self.damping - root);
            let r2 = -omega * (self.damping + root);
            let a = (v0 - r2 * y0) / (r1 - r2);
            let b = y0 - a;
            let e1 = (r1 * dt).exp();
            let e2 = (r2 * dt).exp();
            let y = a * e1 + b * e2;
            let v = a * r1 * e1 + b * r2 * e2;
            (y, v)
        };

        if y.abs() <= self.position_tolerance && v.abs() <= self.velocity_tolerance {
            self.value = self.target;
            self.velocity = 0.0;
            self.is_settled = true;
            return true;
        }

        self.value = self.target + y;
        self.velocity = v;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_with(config: SpringConfig) -> (f64, f64) {
        let mut s = SpringValue::new(0.0);
        s.retarget_with(100.0, 0.36, 0.64, config);
        let mut peak = 0.0_f64;
        let mut t = 0.0_f64;
        let dt = 1.0 / 60.0;
        while !s.step(dt) && t < 20.0 {
            peak = peak.max(s.value);
            t += dt;
        }
        assert!(s.is_settled);
        assert_eq!(s.value, 100.0);
        assert_eq!(s.velocity, 0.0);
        (peak, t)
    }

    #[test]
    fn jelly_wobbles_far_past_the_target_and_still_comes_to_rest() {
        let (normal_peak, _) = measure_with(SpringConfig::new(1.0, false));
        let (jelly_peak, jelly_seconds) = measure_with(SpringConfig::new(1.0, true));

        assert!(jelly_peak > 150.0, "jelly_peak={jelly_peak}");
        assert!(
            jelly_peak > normal_peak + 30.0,
            "jelly_peak={jelly_peak}, normal_peak={normal_peak}"
        );
        assert!(jelly_seconds < 10.0, "jelly_seconds={jelly_seconds}");
        assert_eq!(Spring::smooth().ease(1.0), 1.0);
        assert_eq!(Spring::smooth().ease(0.0), 0.0);
    }

    #[test]
    fn spring_value_all_three_damping_regimes_settle_accurately() {
        // Underdamped (< 0.9999): overshoots target then settles
        let mut under = SpringValue::new(0.0);
        under.retarget_with(100.0, 0.35, 0.55, SpringConfig::new(1.0, false));
        let mut under_peak = 0.0_f64;
        for _ in 0..600 {
            let done = under.step(1.0 / 60.0);
            under_peak = under_peak.max(under.value);
            if done {
                break;
            }
        }
        assert!(under.is_settled);
        assert!(under_peak > 100.0);

        // Critically damped (~1.0): monotonic approach, no overshoot
        let mut crit = SpringValue::new(0.0);
        crit.retarget_with(100.0, 0.35, 1.0, SpringConfig::new(1.0, false));
        let mut crit_peak = 0.0_f64;
        for _ in 0..600 {
            let done = crit.step(1.0 / 60.0);
            crit_peak = crit_peak.max(crit.value);
            if done {
                break;
            }
        }
        assert!(crit.is_settled);
        assert!(crit_peak <= 100.001, "crit_peak={crit_peak}");

        // Overdamped (> 1.0001): slower monotonic approach, no overshoot
        let mut over = SpringValue::new(0.0);
        over.retarget_with(100.0, 0.35, 1.4, SpringConfig::new(1.0, false));
        assert!(over.damping > 1.0001);
        let mut over_peak = 0.0_f64;
        for _ in 0..1200 {
            let done = over.step(1.0 / 60.0);
            over_peak = over_peak.max(over.value);
            if done {
                break;
            }
        }
        assert!(over.is_settled);
        assert!(over_peak <= 100.001, "over_peak={over_peak}");
    }

    #[test]
    fn spring_kick_preserves_and_adds_velocity_and_snap_resets() {
        let mut s = SpringValue::with_tolerances(10.0, 0.08, 0.5);
        s.kick_with(250.0, Some(0.3), Some(0.8), SpringConfig::default());
        assert!(!s.is_settled);
        assert_eq!(s.velocity, 250.0);
        assert!(!s.step(1.0 / 60.0));
        assert!(s.value > 10.0);

        // Mid-flight retarget preserves momentum
        let vel_before = s.velocity;
        s.retarget_with(50.0, 0.3, 0.8, SpringConfig::default());
        assert!(!s.is_settled);
        assert_eq!(s.velocity, vel_before);

        s.snap(42.0);
        assert!(s.is_settled);
        assert_eq!(s.value, 42.0);
        assert_eq!(s.target, 42.0);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn spring_ease_and_bounce_clamping_match_csharp() {
        let cfg_zero = SpringConfig::new(0.0, false);
        let s0 = Spring::with_config(0.64, cfg_zero);
        assert_eq!(s0.damping(), 1.0);
        assert!(s0.ease(0.5) > 0.0 && s0.ease(0.5) < 1.0);

        let cfg_high = SpringConfig::new(99.0, false);
        assert_eq!(cfg_high.bounce, Spring::MAX_BOUNCE);
        let s_high = Spring::with_config(0.64, cfg_high);
        assert!((s_high.damping() - 0.46).abs() < 1e-12);

        let cfg_jelly = SpringConfig::new(1.0, true);
        let sj = Spring::with_config(0.64, cfg_jelly);
        assert_eq!(sj.damping(), Spring::JELLY_CURVE_DAMPING);
    }
}

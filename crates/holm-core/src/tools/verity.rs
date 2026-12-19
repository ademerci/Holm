use std::f64::consts::PI;

use jiff::SignedDuration;
use jiff::civil::DateTime;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// How Verity is right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerityMood {
    Awake,
    Happy,
    Dancing,
    Asleep,
    Hungry,
}

/// Verity, the little yellow smiley who moves into the notch once switched on in Settings > General.
pub struct Verity;

impl Verity {
    /// How long she beams after a pet (2.5 seconds).
    pub const HAPPY_FOR: SignedDuration = SignedDuration::from_nanos(2_500_000_000);
    /// This long after her last treat she is hungry (8 hours).
    pub const HUNGRY_AFTER: SignedDuration = SignedDuration::from_hours(8);

    /// Between 23:00 and 7:00 she sleeps.
    pub fn night(local_now: DateTime) -> bool {
        local_now.hour() >= 23 || local_now.hour() < 7
    }

    /// The two hours before she sleeps (21:00..23:00): she yawns now and then.
    pub fn sleepy(local_now: DateTime) -> bool {
        matches!(local_now.hour(), 21 | 22)
    }

    /// A pet beats everything, music wakes her up, then the clock decides, and awake she may be hungry.
    pub fn mood(
        local_now: DateTime,
        music: bool,
        petted_at: Option<DateTime>,
        fed_at: Option<DateTime>,
    ) -> VerityMood {
        if let Some(at) = petted_at
            && local_now >= at
            && at.duration_until(local_now) < Self::HAPPY_FOR
        {
            return VerityMood::Happy;
        }
        if music {
            return VerityMood::Dancing;
        }
        if Self::night(local_now) {
            return VerityMood::Asleep;
        }
        if let Some(fed) = fed_at
            && fed.duration_until(local_now) >= Self::HUNGRY_AFTER
        {
            return VerityMood::Hungry;
        }
        VerityMood::Awake
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Rest,
    Hop,
    Leap,
    Held,
    Flying,
    Eating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepOutcome {
    pub ate: bool,
}

/// How Verity gets around on her floor in the open notch, one frame at a time.
#[derive(Debug)]
pub struct VerityRoam<R = StdRng> {
    size: f64,
    headroom: f64,
    rng: R,
    zones: Vec<(f64, f64)>,
    width: f64,
    clock: f64,
    move_state: Move,
    t: f64,
    rest: f64,
    target: f64,
    hop_from: f64,
    since_landing: f64,
    vx: f64,
    vy: f64,
    treat_fall: f64,
    pointer: Option<f64>,

    x: f64,
    lift: f64,
    squash: f64,
    angle: f64,
    facing: i32,
    gaze: f64,
    treat: Option<(f64, f64)>,
}

impl VerityRoam<StdRng> {
    pub fn with_seed(width: f64, size: f64, seed: u64, headroom: Option<f64>) -> Self {
        Self::new(width, size, StdRng::seed_from_u64(seed), headroom)
    }
}

impl<R: rand::Rng> VerityRoam<R> {
    const HOP_SECONDS: f64 = 0.42;
    const HOP_STEP: f64 = 34.0;
    const LEAP_SECONDS: f64 = 0.8;
    const LAND_SECONDS: f64 = 0.16;
    const BEAT: f64 = 0.5;
    const EAT_SECONDS: f64 = 1.6;
    const GRAVITY: f64 = 900.0;
    const CURIOUS: f64 = 0.5;

    pub fn new(width: f64, size: f64, rng: R, headroom: Option<f64>) -> Self {
        let mut roam = Self {
            size,
            headroom: headroom.unwrap_or(size * 1.1),
            rng,
            zones: Vec::new(),
            width: 0.0,
            clock: 0.0,
            move_state: Move::Rest,
            t: 0.0,
            rest: 1.0,
            target: 0.0,
            hop_from: 0.0,
            since_landing: 1.0,
            vx: 0.0,
            vy: 0.0,
            treat_fall: 0.0,
            pointer: None,
            x: 0.0,
            lift: 0.0,
            squash: 0.0,
            angle: 0.0,
            facing: 1,
            gaze: 0.0,
            treat: None,
        };
        roam.resize(width);
        let (min, max) = roam.zone_bounds();
        roam.x = (roam.width - size).clamp(min, max);
        roam
    }

    pub fn x(&self) -> f64 {
        self.x
    }

    pub fn lift(&self) -> f64 {
        self.lift
    }

    pub fn squash(&self) -> f64 {
        self.squash
    }

    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn facing(&self) -> i32 {
        self.facing
    }

    pub fn gaze(&self) -> f64 {
        self.gaze
    }

    pub fn moving(&self) -> bool {
        self.move_state != Move::Rest
    }

    pub fn held(&self) -> bool {
        self.move_state == Move::Held
    }

    pub fn eating(&self) -> bool {
        self.move_state == Move::Eating
    }

    pub fn treat(&self) -> Option<(f64, f64)> {
        self.treat
    }

    pub fn treat_left(&self) -> f64 {
        if self.move_state == Move::Eating {
            (1.0 - self.t / Self::EAT_SECONDS).max(0.0)
        } else {
            1.0
        }
    }

    fn lowest(&self) -> f64 {
        self.size / 2.0
    }

    fn highest(&self) -> f64 {
        self.lowest().max(self.width - self.size / 2.0)
    }

    fn zone(&self) -> (f64, f64) {
        let mut best = self.zones[0];
        let mut best_distance = f64::MAX;
        let half = self.size / 2.0;
        for &zone in &self.zones {
            let distance = if self.x < zone.0 + half {
                zone.0 + half - self.x
            } else if self.x > zone.1 - half {
                self.x - (zone.1 - half)
            } else {
                0.0
            };
            if distance < best_distance {
                best = zone;
                best_distance = distance;
            }
        }
        best
    }

    fn zone_bounds(&self) -> (f64, f64) {
        let z = self.zone();
        let min = z.0 + self.size / 2.0;
        let max = min.max(z.1 - self.size / 2.0);
        (min, max)
    }

    fn placed(&self) -> bool {
        let (min, max) = self.zone_bounds();
        self.x >= min - 0.5 && self.x <= max + 0.5
    }

    pub fn resize(&mut self, width: f64) {
        self.set_floor(width, &[(0.0, width)]);
    }

    pub fn set_floor(&mut self, width: f64, free: &[(f64, f64)]) {
        self.width = width.max(self.size);
        self.zones.clear();
        for &(from, to) in free {
            let inside_from = from.max(0.0);
            let inside_to = to.min(self.width);
            if inside_to - inside_from >= self.size {
                self.zones.push((inside_from, inside_to));
            }
        }
        if self.zones.is_empty() {
            self.zones.push((0.0, self.width));
        }
        self.x = self.x.clamp(self.lowest(), self.highest());

        let (min, max) = self.zone_bounds();
        let needs_snap = !matches!(self.move_state, Move::Held | Move::Flying)
            && if self.move_state == Move::Hop {
                self.target < min || self.target > max
            } else {
                !self.placed()
            };
        if needs_snap {
            self.x = self.x.clamp(min, max);
            self.lift = 0.0;
            self.angle = 0.0;
            self.rest();
        }

        let half = self.size / 2.0;
        if let Some((tx, th)) = self.treat
            && !self
                .zones
                .iter()
                .any(|&(from, to)| tx >= from + half && tx <= to - half)
        {
            self.treat = Some((tx.clamp(min, max), th));
        }
    }

    pub fn notice(&mut self, x: Option<f64>) {
        self.pointer = x;
    }

    pub fn jump(&mut self) {
        if matches!(self.move_state, Move::Held | Move::Flying | Move::Eating) {
            return;
        }
        self.begin(Move::Leap);
        self.target = self.x;
    }

    pub fn feed(&mut self, x: f64) {
        if self.treat.is_some() {
            return;
        }
        let (min, max) = self.zone_bounds();
        self.treat = Some((x.clamp(min, max), self.headroom + self.size));
        self.treat_fall = 0.0;
    }

    pub fn grab(&mut self) {
        self.begin(Move::Held);
        self.lift = self.lift.max(0.0);
    }

    pub fn hold_at(&mut self, x: f64, lift: f64) {
        if self.move_state != Move::Held {
            return;
        }
        self.x = x.clamp(self.lowest(), self.highest());
        self.lift = lift.clamp(0.0, self.headroom);
    }

    pub fn throw(&mut self, vx: f64, vy: f64) {
        if self.move_state != Move::Held {
            return;
        }
        self.vx = vx.clamp(-900.0, 900.0);
        self.vy = vy.clamp(-600.0, 600.0);
        self.begin(Move::Flying);
    }

    pub fn step(&mut self, seconds: f64, mood: VerityMood) -> StepOutcome {
        let seconds = seconds.clamp(0.0, 0.1);
        self.clock += seconds;
        self.t += seconds;
        self.since_landing += seconds;
        let land = (1.0 - self.since_landing / Self::LAND_SECONDS).max(0.0) * 0.2;
        self.step_treat(seconds);

        let gaze = if self.move_state == Move::Hop {
            self.facing as f64
        } else if let (Some(mouse), true) = (
            self.pointer,
            self.move_state == Move::Rest && mood != VerityMood::Asleep,
        ) {
            ((mouse - self.x) / 80.0).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        self.gaze += (gaze - self.gaze) * (seconds * 10.0).min(1.0);

        if mood == VerityMood::Dancing
            && self.move_state == Move::Rest
            && self.treat.is_none()
            && self.placed()
        {
            let p = (self.clock % Self::BEAT) / Self::BEAT;
            self.lift = 4.0 * p * (1.0 - p) * (self.size * 0.3).min(self.headroom);
            self.squash = if p < 0.15 {
                0.14 * (1.0 - p / 0.15)
            } else {
                -0.06
            };
            return StepOutcome { ate: false };
        }

        let mut ate = false;
        match self.move_state {
            Move::Rest => {
                self.lift = 0.0;
                self.squash = land + 0.025 * (self.clock * PI * 2.0 / 2.6).sin();
                self.angle = Self::upright(self.angle, seconds);
                if let Some((tx, th)) = self.treat
                    && th == 0.0
                {
                    if (tx - self.x).abs() < 2.0 {
                        self.begin(Move::Eating);
                    } else {
                        self.hop_to(tx);
                    }
                } else if !self.placed() {
                    let (min, max) = self.zone_bounds();
                    self.hop_to(self.x.clamp(min, max));
                } else if self.t >= self.rest && mood != VerityMood::Asleep {
                    self.pick();
                }
            }
            Move::Hop => {
                let p = (self.t / Self::HOP_SECONDS).min(1.0);
                let step = Self::HOP_STEP.min((self.target - self.hop_from).abs());
                self.x = (self.hop_from + (self.facing as f64) * step * p)
                    .clamp(self.lowest(), self.highest());
                self.lift = 4.0 * p * (1.0 - p) * (self.size * 0.45).min(self.headroom);
                self.squash = if p < 0.12 {
                    0.16 * (1.0 - p / 0.12)
                } else {
                    -0.07
                };
                self.angle = Self::upright(self.angle, seconds);
                if p >= 1.0 {
                    self.land();
                    if (self.target - self.x).abs() < 1.0
                        || (mood == VerityMood::Asleep && self.placed())
                    {
                        self.rest();
                    } else {
                        self.t = 0.0;
                        self.hop_from = self.x;
                    }
                }
            }
            Move::Leap => {
                let p = (self.t / Self::LEAP_SECONDS).min(1.0);
                self.lift = 4.0 * p * (1.0 - p) * self.headroom;
                self.squash = if p < 0.1 {
                    0.2 * (1.0 - p / 0.1)
                } else {
                    -0.08
                };
                self.angle = (self.facing as f64) * 360.0 * p * p * (3.0 - 2.0 * p);
                if p >= 1.0 {
                    self.angle = 0.0;
                    self.land();
                    self.rest();
                }
            }
            Move::Held => {
                self.squash = -0.1;
                self.angle = Self::upright(self.angle, seconds);
            }
            Move::Flying => {
                self.x += self.vx * seconds;
                self.lift += self.vy * seconds;
                self.vy -= Self::GRAVITY * seconds;
                self.angle += self.vx * seconds / (self.size / 2.0) * 180.0 / PI;
                self.squash = -0.06;

                let low = self.lowest();
                let high = self.highest();
                if self.x < low || self.x > high {
                    self.x = self.x.clamp(low, high);
                    self.vx = -self.vx * 0.6;
                }
                if self.lift > self.headroom {
                    self.lift = self.headroom;
                    self.vy = -self.vy.abs() * 0.3;
                }
                if self.lift <= 0.0 {
                    self.lift = 0.0;
                    self.since_landing = 0.0;
                    if self.vy < -150.0 {
                        self.vy = -self.vy * 0.45;
                        self.vx *= 0.7;
                        self.squash = 0.2;
                    } else if self.placed() {
                        self.rest();
                    } else {
                        let (min, max) = self.zone_bounds();
                        self.hop_to(self.x.clamp(min, max));
                    }
                }
            }
            Move::Eating => {
                self.lift = 0.0;
                self.squash = 0.05 * (self.t * PI * 6.0).sin().abs();
                self.angle = Self::upright(self.angle, seconds);
                if self.t >= Self::EAT_SECONDS {
                    self.treat = None;
                    self.rest();
                    ate = true;
                }
            }
        }
        StepOutcome { ate }
    }

    fn step_treat(&mut self, seconds: f64) {
        if let Some((tx, th)) = self.treat
            && th > 0.0
        {
            self.treat_fall += Self::GRAVITY * 0.6 * seconds;
            self.treat = Some((tx, (th - self.treat_fall * seconds).max(0.0)));
        }
    }

    fn upright(angle: f64, seconds: f64) -> f64 {
        let mut off = angle - (angle / 360.0).round_ties_even() * 360.0;
        off -= off * (seconds * 12.0).min(1.0);
        if off.abs() < 0.5 { 0.0 } else { off }
    }

    fn pick(&mut self) {
        let roll: f64 = self.rng.random();
        if roll < 0.15 {
            self.begin(Move::Leap);
            self.target = self.x;
            return;
        }
        let (min, max) = self.zone_bounds();
        if let Some(p) = self.pointer
            && self.rng.random::<f64>() < Self::CURIOUS
        {
            let clamped = p.clamp(min, max);
            if (clamped - self.x).abs() >= Self::HOP_STEP / 2.0 {
                self.hop_to(clamped);
                return;
            }
        }
        let mut target = self.x;
        for _ in 0..8 {
            if (target - self.x).abs() >= Self::HOP_STEP {
                break;
            }
            target = min + self.rng.random::<f64>() * (max - min);
        }
        if (target - self.x).abs() < Self::HOP_STEP {
            self.rest();
            return;
        }
        self.hop_to(target);
    }

    fn hop_to(&mut self, target: f64) {
        self.target = target;
        self.facing = if target > self.x { 1 } else { -1 };
        self.begin(Move::Hop);
        self.hop_from = self.x;
    }

    fn begin(&mut self, move_state: Move) {
        self.move_state = move_state;
        self.t = 0.0;
    }

    fn rest(&mut self) {
        self.begin(Move::Rest);
        self.rest = 1.2 + self.rng.random::<f64>() * 2.8;
    }

    fn land(&mut self) {
        self.lift = 0.0;
        self.since_landing = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;
    use jiff::Span;

    fn noon() -> DateTime {
        "2026-11-19T12:00:00".parse().unwrap()
    }

    fn midnight() -> DateTime {
        "2026-11-19T23:30:00".parse().unwrap()
    }

    #[test]
    fn she_is_awake_by_day_and_asleep_at_night() {
        assert_eq!(Verity::mood(noon(), false, None, None), VerityMood::Awake);
        assert_eq!(
            Verity::mood(midnight(), false, None, None),
            VerityMood::Asleep
        );
        assert_eq!(
            Verity::mood("2026-11-19T06:59:00".parse().unwrap(), false, None, None),
            VerityMood::Asleep
        );
        assert_eq!(
            Verity::mood("2026-11-19T07:00:00".parse().unwrap(), false, None, None),
            VerityMood::Awake
        );
    }

    #[test]
    fn music_wakes_her_to_dance_and_a_pet_beats_everything_for_a_moment() {
        let mid = midnight();
        let noon = noon();
        assert_eq!(Verity::mood(mid, true, None, None), VerityMood::Dancing);
        assert_eq!(
            Verity::mood(
                mid,
                true,
                Some(mid.checked_sub(Span::new().seconds(1)).unwrap()),
                None
            ),
            VerityMood::Happy
        );
        // Exactly HappyFor (2.5s) ago -> no longer Happy -> Asleep
        assert_eq!(
            Verity::mood(
                mid,
                false,
                Some(
                    mid.checked_sub(Span::new().seconds(2).milliseconds(500))
                        .unwrap()
                ),
                None
            ),
            VerityMood::Asleep
        );
        // Clock set back
        assert_eq!(
            Verity::mood(
                noon,
                false,
                Some(noon.checked_add(Span::new().seconds(5)).unwrap()),
                None
            ),
            VerityMood::Awake
        );
    }

    #[test]
    fn she_waits_until_switched_on_even_with_the_old_setting_saved() {
        let def = AppSettings::default();
        assert!(!def.show_verity);
        assert!(!def.verity_in_closed_notch);
        let old: AppSettings = serde_json::from_str(r#"{"Verity":true}"#).unwrap();
        assert!(!old.show_verity);
    }

    #[test]
    fn roaming_she_gets_around_but_never_leaves_her_floor() {
        for seed in [1u64, 2, 3] {
            let mut roam = VerityRoam::with_seed(480.0, 30.0, seed, None);
            let mut left = f64::MAX;
            let mut right = f64::MIN;
            let mut highest = 0.0f64;
            for _ in 0..(30 * 120) {
                roam.step(1.0 / 30.0, VerityMood::Awake);
                assert!(
                    (15.0..=465.0).contains(&roam.x()),
                    "x={} out of range",
                    roam.x()
                );
                assert!(
                    (0.0..=34.0).contains(&roam.lift()),
                    "lift={} out of range",
                    roam.lift()
                );
                assert!(
                    (-0.2..=0.25).contains(&roam.squash()),
                    "squash={} out of range",
                    roam.squash()
                );
                left = left.min(roam.x());
                right = right.max(roam.x());
                highest = highest.max(roam.lift());
            }
            assert!(
                right - left > 150.0,
                "seed={seed}: she only went from {left:.0} to {right:.0}"
            );
            assert!(highest > 10.0);
        }
    }

    #[test]
    fn asleep_she_stays_put_and_a_pet_makes_her_leap() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, None);
        let x = roam.x();
        for _ in 0..300 {
            roam.step(1.0 / 30.0, VerityMood::Asleep);
        }
        assert_eq!(roam.x(), x);
        assert_eq!(roam.lift(), 0.0);

        roam.jump();
        let mut highest = 0.0f64;
        for _ in 0..30 {
            roam.step(1.0 / 30.0, VerityMood::Happy);
            highest = highest.max(roam.lift());
        }
        assert!(highest > 25.0);
        assert_eq!(roam.x(), x);
    }

    #[test]
    fn to_music_she_bounces_on_the_spot() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, None);
        let x = roam.x();
        let mut highest = 0.0f64;
        for _ in 0..90 {
            roam.step(1.0 / 30.0, VerityMood::Dancing);
            highest = highest.max(roam.lift());
        }
        assert_eq!(roam.x(), x);
        assert!(highest > 5.0);
    }

    #[test]
    fn without_a_treat_for_hours_she_is_hungry_but_sleep_and_music_come_first() {
        let noon = noon();
        let mid = midnight();
        let fed = noon.checked_sub(Span::new().hours(8)).unwrap();
        assert_eq!(Verity::mood(noon, false, None, Some(fed)), VerityMood::Hungry);
        assert_eq!(
            Verity::mood(
                noon,
                false,
                None,
                Some(fed.checked_add(Span::new().minutes(1)).unwrap())
            ),
            VerityMood::Awake
        );
        assert_eq!(Verity::mood(noon, false, None, None), VerityMood::Awake);
        assert_eq!(
            Verity::mood(noon, true, None, Some(fed)),
            VerityMood::Dancing
        );
        assert_eq!(
            Verity::mood(mid, false, None, Some(fed)),
            VerityMood::Asleep
        );
        assert!(Verity::sleepy("2026-11-19T21:30:00".parse().unwrap()));
        assert!(!Verity::sleepy(noon));
    }

    #[test]
    fn beside_buttons_she_keeps_to_her_free_stretch() {
        let free = [(0.0, 100.0), (380.0, 480.0)];
        for seed in [1u64, 2] {
            let mut roam = VerityRoam::with_seed(480.0, 30.0, seed, Some(16.0));
            roam.set_floor(480.0, &free);
            roam.notice(Some(250.0));
            for frame in 0..(30 * 60) {
                roam.step(1.0 / 30.0, VerityMood::Awake);
                if frame > 60 {
                    assert!(
                        roam.x() <= 85.0 || roam.x() >= 395.0,
                        "she stood on a button at {}",
                        roam.x()
                    );
                }
                assert!((0.0..=16.0).contains(&roam.lift()));
            }
        }
    }

    #[test]
    fn a_new_toolbar_layout_places_her_on_the_free_stretch_immediately() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, None);
        roam.set_floor(480.0, &[(0.0, 83.0)]);
        assert!((15.0..=68.0).contains(&roam.x()));
        for _ in 0..120 {
            roam.step(1.0 / 30.0, VerityMood::Awake);
        }
        roam.set_floor(480.0, &[(380.0, 480.0)]);
        roam.step(1.0 / 30.0, VerityMood::Awake);
        assert!((395.0..=465.0).contains(&roam.x()));
    }

    #[test]
    fn put_down_on_the_buttons_she_hops_off_them() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, Some(16.0));
        roam.set_floor(480.0, &[(0.0, 100.0), (380.0, 480.0)]);
        roam.grab();
        roam.hold_at(200.0, 10.0);
        roam.throw(0.0, 0.0);
        for _ in 0..(30 * 5) {
            roam.step(1.0 / 30.0, VerityMood::Asleep);
        }
        assert!((15.0..=85.0).contains(&roam.x()));
        assert_eq!(roam.lift(), 0.0);
        assert_eq!(roam.angle(), 0.0);
    }

    #[test]
    fn on_a_seat_too_short_to_hop_she_stays_put_instead_of_twitching() {
        for seed in [1u64, 2, 3] {
            let mut roam = VerityRoam::with_seed(480.0, 30.0, seed, Some(16.0));
            roam.set_floor(44.0, &[(4.0, 44.0)]);
            let x = roam.x();
            for frame in 0..(30 * 60) {
                roam.set_floor(44.0, &[(4.0, 44.0)]);
                roam.notice(Some((frame % 90) as f64 * 0.5));
                roam.step(1.0 / 30.0, VerityMood::Awake);
                assert_eq!(roam.x(), x);
            }
        }
    }

    #[test]
    fn thrown_onto_the_buttons_she_hops_off_them_instead_of_jumping_there() {
        let free = [(0.0, 100.0), (380.0, 480.0)];
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, Some(16.0));
        roam.set_floor(480.0, &free);
        roam.grab();
        roam.hold_at(200.0, 10.0);
        roam.throw(0.0, 0.0);
        let mut last = roam.x();
        for _ in 0..(30 * 5) {
            roam.set_floor(480.0, &free);
            roam.step(1.0 / 30.0, VerityMood::Asleep);
            assert!((roam.x() - last).abs() <= 6.0);
            last = roam.x();
        }
        assert!((15.0..=85.0).contains(&roam.x()));
        assert_eq!(roam.lift(), 0.0);
    }

    #[test]
    fn thrown_she_flies_bounces_stays_on_her_floor_and_lands_upright() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, Some(16.0));
        roam.grab();
        roam.hold_at(240.0, 16.0);
        roam.throw(900.0, 300.0);
        let mut flew = false;
        for _ in 0..(30 * 4) {
            roam.step(1.0 / 30.0, VerityMood::Awake);
            assert!((15.0..=465.0).contains(&roam.x()));
            assert!((0.0..=16.0).contains(&roam.lift()));
            flew |= roam.angle() != 0.0;
        }
        assert!(flew);
        for _ in 0..60 {
            roam.step(1.0 / 30.0, VerityMood::Asleep);
        }
        assert!(!roam.moving());
        assert_eq!(roam.angle(), 0.0);
    }

    #[test]
    fn a_treat_falls_she_hops_over_and_eats_it() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, None);
        let mut ate = 0;
        roam.feed(roam.x() - 60.0);
        let at = roam.treat().unwrap().0;
        let mut chewed = false;
        for _ in 0..(30 * 8) {
            if ate > 0 {
                break;
            }
            let out = roam.step(1.0 / 30.0, VerityMood::Dancing);
            if out.ate {
                ate += 1;
            }
            chewed |= roam.eating();
        }
        assert_eq!(ate, 1);
        assert!(chewed);
        assert!(roam.treat().is_none());
        assert!((roam.x() - at).abs() <= 2.0);
    }

    #[test]
    fn a_narrower_notch_keeps_her_inside() {
        let mut roam = VerityRoam::with_seed(480.0, 30.0, 1, None);
        roam.resize(100.0);
        assert!((15.0..=85.0).contains(&roam.x()));
    }
}

//! `motion.md`: the outline (M1), springs (M2), timed curves (M5), the motion tables (M4, M6, M7, M8)
//! and `Motion`, the pure engine the core's area `Overlay` drives (M3 to M9). Nothing here reads a clock
//! or a platform: every call gets `now` in milliseconds, and what the core must do comes back as `Out`.

use std::collections::BTreeMap;
use std::f64::consts::PI;

// ---------------------------------------------------------------- M1 outline

/// One command of an outline, in device-independent px of the unscaled notch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Move(f64, f64),
    Line(f64, f64),
    /// An arc of radius `r` to the point; `cw` clockwise (y downwards).
    Arc {
        r: f64,
        x: f64,
        y: f64,
        cw: bool,
    },
}

pub type Path = Vec<Cmd>;

/// The content clip of M1 step 4: the rectangle `(x, 0, w, h)` with its two bottom corners rounded by `r`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

/// M1: the notch outline and its content clip. `box_w` is the real window box; the outline is centred on
/// `notch_x`, which equals `box_w / 2` except near a screen edge.
pub fn outline(
    w: f64,
    h: f64,
    radius: f64,
    ear: f64,
    box_w: f64,
    notch_x: f64,
    scaling: f64,
) -> (Path, Clip) {
    let _ = box_w; // the caller passes it so the signature matches M1; `notch_x` already lies inside it
    let s = if scaling > 0.0 { scaling } else { 1.0 };
    // Step 1: w * scaling an even number of device px. The small tolerance keeps exact values exact.
    let dev = (w * s - 1e-9).ceil();
    let dev = if dev as i64 % 2 == 0 { dev } else { dev + 1.0 };
    let w = dev / s;
    let r = radius.clamp(0.0, h.min(w / 2.0).max(0.0));
    let e = ear.clamp(0.0, 10f64.min(h - r).max(0.0));
    let l = notch_x - w / 2.0;
    let rr = l + w;
    let p = vec![
        Cmd::Move(l - e, 0.0),
        Cmd::Line(rr + e, 0.0),
        Cmd::Arc {
            r: e,
            x: rr,
            y: e,
            cw: false,
        },
        Cmd::Line(rr, h - r),
        Cmd::Arc {
            r,
            x: rr - r,
            y: h,
            cw: true,
        },
        Cmd::Line(l + r, h),
        Cmd::Arc {
            r,
            x: l,
            y: h - r,
            cw: true,
        },
        Cmd::Line(l, e),
        Cmd::Arc {
            r: e,
            x: l - e,
            y: 0.0,
            cw: false,
        },
    ];
    (p, Clip { x: l, w, h, r })
}

// ---------------------------------------------------------------- M8 tuning

/// The motion settings of `settings.json` (M8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSettings {
    pub animations: bool,
    pub bounce: bool,
    pub level: f64,
    pub jelly: bool,
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            animations: true,
            bounce: true,
            level: 1.0,
            jelly: false,
        }
    }
}

/// The values in force for the UI's own animations (M10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    pub animations: bool,
    pub bounce: f64,
    pub jelly: bool,
}

/// `Feel` from the value of `Animations` in force and the settings.
pub fn feel(animations_in_force: bool, s: &MotionSettings) -> Feel {
    Feel {
        animations: animations_in_force,
        bounce: Tune::of(s).bounce,
        jelly: s.jelly,
    }
}

/// `jelly_scale`, `soften` and `min_damping` of M2, M7 and M8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    pub jelly: bool,
    pub bounce: f64,
}

impl Tune {
    pub fn of(s: &MotionSettings) -> Self {
        let level = if s.level.is_finite() {
            s.level.clamp(0.0, 1.5)
        } else {
            1.0
        };
        Self {
            jelly: s.jelly,
            bounce: if s.bounce { level } else { 0.0 },
        }
    }
    pub fn from_feel(f: &Feel) -> Self {
        Self {
            jelly: f.jelly,
            bounce: f.bounce,
        }
    }
    pub fn jelly_scale(&self) -> f64 {
        if self.jelly { 1.6 } else { 1.0 }
    }
    pub fn min_damping(&self) -> f64 {
        if self.jelly { 0.15 } else { 0.25 }
    }
    pub fn soften(&self, d: f64) -> f64 {
        if d >= 1.0 {
            d
        } else if self.jelly {
            0.15
        } else {
            (1.0 - (1.0 - d) * self.bounce).max(0.25)
        }
    }
    /// The damping a timed curve uses (M5 *Timed curves*).
    pub fn curve_damping(&self, d: f64) -> f64 {
        if self.jelly && d < 1.0 {
            0.25
        } else {
            self.soften(d).clamp(0.3, 1.0)
        }
    }
}

// ---------------------------------------------------------------- M2 spring

/// Rest tolerance, position and speed (*Limits*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    pub pos: f64,
    pub speed: f64,
}

/// The six springs in their order: width, height, radius, ear, scale, lean.
pub const TOLERANCES: [Tolerance; 6] = [
    Tolerance {
        pos: 0.25,
        speed: 3.0,
    },
    Tolerance {
        pos: 0.25,
        speed: 3.0,
    },
    Tolerance {
        pos: 0.15,
        speed: 2.0,
    },
    Tolerance {
        pos: 0.1,
        speed: 1.5,
    },
    Tolerance {
        pos: 0.0008,
        speed: 0.015,
    },
    Tolerance {
        pos: 0.08,
        speed: 0.5,
    },
];

/// The exact step of M2 on the offset `y0 = value - target`: returns `(y, v)` after `dt` seconds.
pub fn advance(y0: f64, v0: f64, response: f64, d: f64, dt: f64) -> (f64, f64) {
    let om = 2.0 * PI / response;
    if d < 0.9999 {
        let k = (1.0 - d * d).sqrt();
        let wd = om * k;
        let c = (v0 + d * om * y0) / wd;
        let ex = (-d * om * dt).exp();
        let (s, co) = (wd * dt).sin_cos();
        (
            ex * (y0 * co + c * s),
            ex * ((c * wd - y0 * d * om) * co - (y0 * wd + c * d * om) * s),
        )
    } else if d <= 1.0001 {
        let c = v0 + om * y0;
        let ex = (-om * dt).exp();
        (ex * (y0 + c * dt), ex * (c - om * (y0 + c * dt)))
    } else {
        let s = (d * d - 1.0).sqrt();
        let r1 = -om * (d - s);
        let r2 = -om * (d + s);
        let a = (v0 - r2 * y0) / (r1 - r2);
        let b = y0 - a;
        let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
        (a * e1 + b * e2, a * r1 * e1 + b * r2 * e2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub response: f64,
    pub damping: f64,
    pub rest: bool,
    pub tol: Tolerance,
}

impl Spring {
    pub fn new(value: f64, tol: Tolerance) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            response: 0.36,
            damping: 0.64,
            rest: true,
            tol,
        }
    }

    fn settle(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
        self.rest = true;
    }

    /// One step of `dt` seconds. Returns false when the result is not a number (the caller snaps and logs).
    pub fn step(&mut self, dt: f64) -> bool {
        if dt <= 0.0 || self.rest {
            return true;
        }
        let (y, v) = advance(
            self.value - self.target,
            self.velocity,
            self.response,
            self.damping,
            dt,
        );
        if !y.is_finite() || !v.is_finite() {
            self.settle();
            return false;
        }
        if y.abs() <= self.tol.pos && v.abs() <= self.tol.speed {
            self.settle();
        } else {
            self.value = self.target + y;
            self.velocity = v;
        }
        true
    }

    pub fn retarget(&mut self, target: f64, response: f64, damping: f64, tune: &Tune) {
        self.target = target;
        self.response = response.max(0.05) * tune.jelly_scale();
        self.damping = tune.soften(damping).clamp(tune.min_damping(), 1.5);
        if (self.value - target).abs() <= self.tol.pos && self.velocity.abs() <= self.tol.speed {
            self.settle();
        } else {
            self.rest = false;
        }
    }

    pub fn kick(&mut self, dv: f64, rd: Option<(f64, f64)>, tune: &Tune) {
        if let Some((r, d)) = rd {
            self.response = r.max(0.05) * tune.jelly_scale();
            self.damping = tune.soften(d).clamp(tune.min_damping(), 1.5);
        }
        self.velocity += dv;
        self.rest = false;
    }

    pub fn snap(&mut self) {
        self.settle();
    }
}

// ---------------------------------------------------------------- M5 curves

/// The curve of a timed change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    EaseIn,
    EaseOut,
    /// A unit-time spring with this damping, already softened (`Tune::curve_damping`).
    Spring(f64),
}

pub const BOUNCY: f64 = 0.64;
pub const SNAPPY: f64 = 0.58;
pub const SMOOTH: f64 = 1.0;

impl Curve {
    pub fn timed(base: f64, tune: &Tune) -> Self {
        Curve::Spring(tune.curve_damping(base))
    }
    pub fn at(&self, t: f64) -> f64 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match *self {
            Curve::Linear => t,
            Curve::EaseIn => t * t,
            Curve::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Curve::Spring(d) => {
                if d >= 1.0 {
                    let om = 9.23;
                    1.0 - (-om * t).exp() * (1.0 + om * t)
                } else {
                    let k = (1.0 - d * d).sqrt();
                    let om = (1000.0 / k).ln() / d;
                    let wd = om * k;
                    1.0 - (-d * om * t).exp() * ((wd * t).cos() + d * om / wd * (wd * t).sin())
                }
            }
        }
    }
}

/// The views a tween moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViewId {
    State(NotchState),
    Page,
    Main,
    Row(u8),
    Dot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prop {
    Opacity,
    Scale,
    OffsetY,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    pub from: f64,
    pub to: f64,
    pub start: u64,
    pub delay_ms: u64,
    pub ms: u64,
    pub curve: Curve,
}

impl Tween {
    pub fn value(&self, now: u64) -> f64 {
        let begin = self.start + self.delay_ms;
        if now < begin {
            return self.from;
        }
        let t = if self.ms == 0 {
            1.0
        } else {
            ((now - begin) as f64 / self.ms as f64).min(1.0)
        };
        self.from + (self.to - self.from) * self.curve.at(t)
    }
    pub fn ended(&self, now: u64) -> bool {
        now >= self.start + self.delay_ms + self.ms
    }
}

// ---------------------------------------------------------------- the engine

/// The states of `notch-cards.md` *Which view wins*; `Expanded` is the open notch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NotchState {
    Expanded,
    Share,
    Peek,
    Task,
    Phone,
    Volume,
    Message,
    Dictation,
    Call,
    Download,
    Media,
    Timer,
    Focumon,
    Badge,
    Idle,
}

/// The page of the open notch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpenPage {
    Home,
    Tool(u16),
    LargeClock,
}

/// What `Motion` reads from a `NotchView` (M5): the shown state, page, what main holds and the slot number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFacts {
    pub state: NotchState,
    pub page: OpenPage,
    /// Main holds the player (else the clock or the weather place field, which count alike).
    pub main_is_player: bool,
    pub slot_number: u32,
    pub rings: bool,
}

/// The `ShapeTarget` fact of `notch-cards.md`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeTarget {
    pub w: f64,
    pub h: f64,
    pub r: f64,
    pub ears: f64,
    pub scale: f64,
    pub animate: bool,
    pub hover: bool,
}

/// A shape; in `ShapeMoving` and `ShapeAtRest` `lean` is always 0.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Shape {
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub ear: f64,
    pub scale: f64,
    pub lean: f64,
}

/// What the core must do after a call into `Motion`.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Arm `Overlay(Frame)` at `now + period`, tolerance 0, `Every(period)`.
    ArmFrame {
        period_ms: u64,
    },
    DisarmFrame,
    /// Arm `Overlay(AiRing)` every 33 ms.
    ArmRing,
    DisarmRing,
    ShapeMoving {
        from: Shape,
        to: Shape,
    },
    ShapeAtRest(Shape),
    /// Make one `NotchView` update with `Motion::drawn`.
    View,
    AnimationsInForce(bool),
    /// `Disk::Save(Holm3, MotionChosen true, due 0)`.
    SaveChosen,
    /// `Log::Diag("overlay", "motion-bad-value", spring)`, at most once per run.
    BadValue(u8),
}

/// One drawn view entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewDraw {
    pub view: ViewId,
    pub opacity: f64,
    pub scale: f64,
    pub offset_y: f64,
}

/// What `holm-ui` draws at this moment (the motion part of `NotchView`).
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub shape: Shape,
    pub views: Vec<ViewDraw>,
    pub ring_turn: f64,
    pub feel: Feel,
}

/// Spring values of M4 step 4 table: (response, damping) for width, height, radius, ear, scale.
type Row5 = [(f64, f64); 5];
const GROW: Row5 = [
    (0.34, 0.63),
    (0.38, 0.60),
    (0.36, 0.64),
    (0.34, 0.68),
    (0.36, 0.63),
];
const SHRINK: Row5 = [
    (0.30, 0.73),
    (0.33, 0.75),
    (0.30, 0.75),
    (0.28, 0.85),
    (0.30, 0.74),
];
const TO_SLIM: Row5 = [
    (0.30, 0.78),
    (0.27, 1.0),
    (0.30, 1.0),
    (0.28, 1.0),
    (0.30, 0.82),
];
const HOVER: Row5 = [
    (0.28, 0.62),
    (0.30, 0.62),
    (0.28, 0.65),
    (0.0, 0.0),
    (0.28, 0.62),
];
const KICK: [(f64, f64); 3] = [(0.30, 0.58), (0.32, 0.58), (0.30, 0.58)];
const LEAN: (f64, f64) = (0.18, 0.65);
const W: usize = 0;
const H: usize = 1;
const SC: usize = 4;
const LN: usize = 5;

/// The ring arc runs only in these states (M9).
fn ring_state(s: NotchState) -> bool {
    use NotchState::*;
    matches!(s, Idle | Media | Badge | Timer | Focumon | Call | Dictation)
}

/// The motion of the notch (M3 to M9). The core's area `Overlay` owns one and calls it from its handlers.
#[derive(Debug)]
pub struct Motion {
    springs: [Spring; 6],
    tweens: BTreeMap<(ViewId, Prop), Tween>,
    settings: MotionSettings,
    reduced: bool,
    chosen: bool,
    in_force: bool,
    period_ms: u64,
    frame: bool,
    last_frame: u64,
    owed: bool,
    first_target: bool,
    target: Option<ShapeTarget>,
    pending: Option<ShapeTarget>,
    volume: bool,
    last_view: Option<ViewFacts>,
    shown_prev: bool,
    shown: bool,
    drag: bool,
    ai: bool,
    ring_start: Option<u64>,
    dot_start: Option<u64>,
    bad_logged: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Self::new()
    }
}

impl Motion {
    /// A new `Motion` holds the idle resting shape with scale 1 and lean 0 (M4 step 1).
    pub fn new() -> Self {
        let v = [150.0, 30.0, 15.0, 10.0, 1.0, 0.0];
        Self {
            springs: std::array::from_fn(|i| Spring::new(v[i], TOLERANCES[i])),
            tweens: BTreeMap::new(),
            settings: MotionSettings::default(),
            reduced: false,
            chosen: false,
            in_force: true,
            period_ms: 16,
            frame: false,
            last_frame: 0,
            owed: false,
            first_target: true,
            target: None,
            pending: None,
            volume: false,
            last_view: None,
            shown_prev: true,
            shown: true,
            drag: false,
            ai: false,
            ring_start: None,
            dot_start: None,
            bad_logged: false,
        }
    }

    pub fn animations_in_force(&self) -> bool {
        self.in_force
    }
    pub fn frame_armed(&self) -> bool {
        self.frame
    }
    pub fn ring_armed(&self) -> bool {
        self.ring_start.is_some()
    }
    pub fn spring(&self, i: usize) -> &Spring {
        &self.springs[i]
    }
    pub fn tween(&self, view: ViewId, prop: Prop) -> Option<&Tween> {
        self.tweens.get(&(view, prop))
    }
    pub fn settings(&self) -> &MotionSettings {
        &self.settings
    }
    fn tune(&self) -> Tune {
        Tune::of(&self.settings)
    }
    pub fn feel(&self) -> Feel {
        feel(self.in_force, &self.settings)
    }

    fn moving(&self) -> bool {
        self.springs.iter().any(|s| !s.rest) || !self.tweens.is_empty()
    }

    fn bad(&mut self, spring: u8, out: &mut Vec<Out>) {
        if !self.bad_logged {
            self.bad_logged = true;
            out.push(Out::BadValue(spring));
        }
    }

    fn fact_shape(&self, targets: bool) -> Shape {
        let v = |i: usize| {
            if targets {
                self.springs[i].target
            } else {
                self.springs[i].value
            }
        };
        let slim = self.springs[H].target < 12.0;
        Shape {
            w: v(0).max(1.0),
            h: v(1).max(if slim { 1.0 } else { 12.0 }),
            radius: v(2).max(0.0),
            ear: v(3).max(0.0),
            scale: v(4).max(0.1),
            lean: 0.0,
        }
    }

    /// The drawn values of this moment (M3 step 3, M7.3), with `notch_x` and `box_w` of the frame in force.
    pub fn drawn(&self, now: u64, notch_x: f64, box_w: f64) -> Drawn {
        let mut shape = self.fact_shape(false);
        let lv = self.springs[LN].value;
        let limit = ((notch_x.min(box_w - notch_x)) - shape.w / 2.0 - 10.0).clamp(0.0, 18.0);
        shape.lean = lv.clamp(-limit, limit);
        let least = if self.springs[H].target < 12.0 {
            1.0
        } else {
            12.0
        };
        shape.h = (shape.h * (1.0 - (lv.abs() / 225.0).min(0.08))).max(least);
        let mut views: Vec<ViewDraw> = Vec::new();
        for (&(view, prop), tw) in &self.tweens {
            let v = tw.value(now);
            let e = match views.iter_mut().find(|d| d.view == view) {
                Some(e) => e,
                None => {
                    views.push(ViewDraw {
                        view,
                        opacity: self.rest_opacity(view),
                        scale: 1.0,
                        offset_y: 0.0,
                    });
                    views.last_mut().unwrap()
                }
            };
            match prop {
                Prop::Opacity => e.opacity = v,
                Prop::Scale => e.scale = v,
                Prop::OffsetY => e.offset_y = v,
            }
        }
        if let Some(start) = self.dot_start {
            views.push(ViewDraw {
                view: ViewId::Dot,
                opacity: dot_opacity(now.saturating_sub(start)),
                scale: 1.0,
                offset_y: 0.0,
            });
        }
        let ring_turn = match self.ring_start {
            Some(s) => (360.0 * now.saturating_sub(s) as f64 / 1400.0) % 360.0,
            None => 0.0,
        };
        Drawn {
            shape,
            views,
            ring_turn,
            feel: self.feel(),
        }
    }

    /// Opacity of a view without a running opacity tween.
    fn rest_opacity(&self, view: ViewId) -> f64 {
        match view {
            ViewId::State(s) => match self.last_view {
                Some(v) if v.state == s => 1.0,
                _ => 0.0,
            },
            _ => 1.0,
        }
    }

    fn current(&self, view: ViewId, prop: Prop, now: u64) -> f64 {
        match self.tweens.get(&(view, prop)) {
            Some(t) => t.value(now),
            None => match prop {
                Prop::Opacity => self.rest_opacity(view),
                Prop::Scale => 1.0,
                Prop::OffsetY => 0.0,
            },
        }
    }

    fn ensure_frame(&mut self, now: u64, out: &mut Vec<Out>) {
        if !self.frame && (self.moving() || self.dot_start.is_some()) {
            self.frame = true;
            self.last_frame = now;
            out.push(Out::ArmFrame {
                period_ms: self.period_ms,
            });
        }
    }

    fn settle_frame(&mut self, out: &mut Vec<Out>) {
        if self.frame && !self.moving() && self.dot_start.is_none() {
            self.frame = false;
            out.push(Out::DisarmFrame);
        }
    }

    /// Send `ShapeAtRest` if one is owed and nothing moves, unless the lean target holds it back (M3 step 4).
    fn pay_rest(&mut self, out: &mut Vec<Out>) {
        if self.owed && !self.moving() && self.springs[LN].target == 0.0 {
            self.owed = false;
            out.push(Out::ShapeAtRest(self.fact_shape(false)));
        }
    }

    /// M3 step 5. `all` also ends every tween (Resumed, Animations off); `lean` zeroes the lean spring.
    fn snap(&mut self, all: bool, lean: bool, now: u64, out: &mut Vec<Out>) {
        let before = self.fact_shape(false);
        if lean {
            self.springs[LN].target = 0.0;
        }
        for s in &mut self.springs {
            s.snap();
        }
        let had = !self.tweens.is_empty();
        if all {
            self.tweens.clear();
        }
        let _ = now;
        if before != self.fact_shape(false) || self.owed {
            // Sent once now, also while a tween still runs; held back only by the lean (M3 steps 4 and 5).
            self.owed = self.springs[LN].target != 0.0;
            if !self.owed {
                out.push(Out::ShapeAtRest(self.fact_shape(false)));
            }
            out.push(Out::View);
        } else if had && all {
            out.push(Out::View);
        }
        self.settle_frame(out);
    }

    // ------------------------------------------------------------ events

    /// `System(Started)`: the settings (defaults after a failed read).
    pub fn started(&mut self, settings: Option<MotionSettings>, out: &mut Vec<Out>) {
        self.settings = settings.unwrap_or_default();
        self.in_force = self.value_in_force();
        out.push(Out::AnimationsInForce(self.in_force));
    }

    fn value_in_force(&self) -> bool {
        self.settings.animations && !(self.reduced && !self.chosen)
    }

    fn refresh_force(&mut self, now: u64, out: &mut Vec<Out>) {
        let v = self.value_in_force();
        if v == self.in_force {
            return;
        }
        self.in_force = v;
        out.push(Out::AnimationsInForce(v));
        if !v {
            self.dot_start = None;
            self.snap(true, true, now, out);
        }
        self.conditions(now, out);
        self.settle_frame(out);
    }

    /// `SettingsChanged` (and `Loaded(Settings)` after a failed read). `user_animations`: origin `User` and
    /// `Animations` among the names (M8.4).
    pub fn settings_changed(
        &mut self,
        s: MotionSettings,
        user_animations: bool,
        now: u64,
        out: &mut Vec<Out>,
    ) {
        let jelly_off = self.settings.jelly && !s.jelly;
        self.settings = s;
        if user_animations && !self.chosen {
            self.chosen = true;
            out.push(Out::SaveChosen);
        }
        if jelly_off {
            let l = &mut self.springs[LN];
            l.target = 0.0;
            l.snap();
            self.pay_rest(out);
            self.settle_frame(out);
        }
        self.refresh_force(now, out);
    }

    /// `DiskEvent::Loaded(Holm3, ..)`.
    pub fn holm3_loaded(&mut self, chosen: bool, now: u64, out: &mut Vec<Out>) {
        self.chosen = self.chosen || chosen;
        self.refresh_force(now, out);
    }

    /// `ReducedMotion(bool)` of the `Screens` trait.
    pub fn reduced_motion(&mut self, on: bool, now: u64, out: &mut Vec<Out>) {
        self.reduced = on;
        self.refresh_force(now, out);
    }

    /// Fact `NotchScreen { period, jump }`.
    pub fn screen(&mut self, period_ms: Option<u64>, jump: bool, now: u64, out: &mut Vec<Out>) {
        let p = period_ms.unwrap_or(16).max(1);
        if p != self.period_ms {
            self.period_ms = p;
            if self.frame {
                out.push(Out::ArmFrame { period_ms: p });
            }
        }
        if jump {
            self.snap(false, false, now, out);
        }
    }

    /// Fact `Lean { target_px }` (M7.3).
    pub fn lean(&mut self, target_px: f64, now: u64, out: &mut Vec<Out>) {
        if !target_px.is_finite() {
            self.bad(5, out);
            return;
        }
        if !self.in_force {
            return;
        }
        let tune = self.tune();
        self.springs[LN].retarget(target_px.clamp(-18.0, 18.0), LEAN.0, LEAN.1, &tune);
        if !self.springs[LN].rest {
            self.owed = true;
        }
        self.ensure_frame(now, out);
        self.pay_rest(out);
    }

    /// Fact `DragStarted`.
    pub fn drag_started(&mut self) {
        self.drag = true;
    }

    /// `Notch::Pressed`.
    pub fn pressed(&mut self) {
        self.drag = false;
    }

    /// `Notch::Clicked { left, target none }` (M7.2).
    pub fn clicked_empty(&mut self, now: u64, out: &mut Vec<Out>) {
        let open = matches!(self.last_view, Some(v) if v.state == NotchState::Expanded);
        if self.drag || !open || !self.in_force || !self.settings.jelly {
            return;
        }
        self.kicks([500.0, -300.0, 0.5], now, out);
    }

    fn kicks(&mut self, dv: [f64; 3], now: u64, out: &mut Vec<Out>) {
        let tune = self.tune();
        for (k, i) in [W, H, SC].into_iter().enumerate() {
            self.springs[i].kick(dv[k], Some(KICK[k]), &tune);
        }
        self.owed = true;
        self.ensure_frame(now, out);
    }

    /// Fact `VolumeChanged`: only noted until the end step.
    pub fn volume_changed(&mut self) {
        self.volume = true;
    }

    /// Fact `NotchVisibility`: `shown` is true for `Shown`.
    pub fn visibility(&mut self, shown: bool, now: u64, out: &mut Vec<Out>) {
        self.shown = shown;
        self.conditions(now, out);
    }

    /// Fact `ShapeTarget`: handled in the end step. A non-finite value makes the core ignore the message.
    pub fn shape_target(&mut self, t: ShapeTarget, out: &mut Vec<Out>) {
        let vals = [t.w, t.h, t.r, t.ears, t.scale];
        if let Some(i) = vals.iter().position(|v| !v.is_finite()) {
            self.bad(i as u8, out);
            return;
        }
        self.pending = Some(t);
    }

    /// Fact `AiWorking(bool)`.
    pub fn ai_working(&mut self, on: bool, now: u64, out: &mut Vec<Out>) {
        self.ai = on;
        self.conditions(now, out);
    }

    /// Ring and dot (M9): start what holds, stop what no longer holds.
    fn conditions(&mut self, now: u64, out: &mut Vec<Out>) {
        let v = self.last_view;
        let slim = self.target.map(|t| t.ears == 0.0).unwrap_or(false);
        let ring = self.in_force
            && self.ai
            && self.shown
            && matches!(v, Some(v) if v.rings && ring_state(v.state))
            && !slim;
        match (ring, self.ring_start.is_some()) {
            (true, false) => {
                self.ring_start = Some(now);
                out.push(Out::ArmRing);
            }
            (false, true) => {
                self.ring_start = None;
                out.push(Out::DisarmRing);
            }
            _ => {}
        }
        let dot =
            self.in_force && self.shown && matches!(v, Some(v) if v.state == NotchState::Dictation);
        match (dot, self.dot_start.is_some()) {
            (true, false) => {
                self.dot_start = Some(now);
                self.ensure_frame(now, out);
            }
            (false, true) => {
                self.dot_start = None;
                out.push(Out::View);
                self.settle_frame(out);
            }
            _ => {}
        }
    }

    /// The end step of a `core.handle` call, right after `Pick`, with the new `NotchView`'s facts.
    pub fn end_step(&mut self, view: ViewFacts, now: u64, out: &mut Vec<Out>) {
        let hidden = !self.shown_prev && !self.shown;
        let still = !self.in_force || hidden;
        let mut update = false;
        // 1. the shape target
        if let Some(t) = self.pending.take() {
            update |= self.apply_target(t, &view, still, now, out);
        }
        // 2. tweens
        if let Some(last) = self.last_view {
            update |= self.view_tweens(&last, &view, still, now);
        }
        // 3. the pulse
        if self.in_force
            && view.state != NotchState::Expanded
            && let Some(last) = self.last_view
        {
            if last.state == NotchState::Peek
                && view.state == NotchState::Peek
                && last.slot_number != view.slot_number
            {
                self.kicks([28.0, 16.0, 0.08], now, out);
            } else if self.volume && last.state == NotchState::Volume {
                self.kicks([16.0, 10.0, 0.04], now, out);
            }
        }
        self.volume = false;
        // 4. the new view becomes the last one
        if self.last_view != Some(view) {
            update = true;
        }
        self.last_view = Some(view);
        self.shown_prev = self.shown;
        self.conditions(now, out);
        self.ensure_frame(now, out);
        if update && !out.contains(&Out::View) {
            out.push(Out::View);
        }
        self.pay_rest(out);
        self.settle_frame(out);
    }

    /// M4 steps 1 to 4. Returns true when the shape changed at once (snap).
    fn apply_target(
        &mut self,
        t: ShapeTarget,
        view: &ViewFacts,
        still: bool,
        now: u64,
        out: &mut Vec<Out>,
    ) -> bool {
        let vals = [t.w, t.h, t.r, t.ears, t.scale];
        let same = (0..5).all(|i| self.springs[i].target == vals[i]);
        let first = std::mem::take(&mut self.first_target);
        self.target = Some(t);
        if !first && t.animate && same {
            return false;
        }
        if first || !t.animate || still {
            for (i, v) in vals.iter().enumerate() {
                self.springs[i].target = *v;
            }
            self.owed = first || self.owed;
            self.snap(false, true, now, out);
            return true;
        }
        let open_both = matches!(self.last_view, Some(l) if l.state == NotchState::Expanded)
            && view.state == NotchState::Expanded;
        let row: Row5 = if t.hover {
            HOVER
        } else if t.ears == 0.0 {
            TO_SLIM
        } else {
            let s = &self.springs;
            let grow =
                t.w * t.h * t.scale * t.scale > s[0].value * s[1].value * s[4].value * s[4].value;
            let mut r = if grow { GROW } else { SHRINK };
            if open_both && t.w == s[0].target && t.r == s[2].target && t.scale == s[4].target {
                r[H].1 = 1.0;
            }
            r
        };
        let from = self.fact_shape(false);
        let tune = self.tune();
        for i in 0..5 {
            if t.hover && i == 3 {
                continue;
            }
            self.springs[i].retarget(vals[i], row[i].0, row[i].1, &tune);
        }
        self.owed = true;
        out.push(Out::ShapeMoving {
            from,
            to: self.fact_shape(true),
        });
        self.ensure_frame(now, out);
        false
    }

    fn put(&mut self, view: ViewId, prop: Prop, tw: Tween) {
        self.tweens.insert((view, prop), tw);
    }

    /// M5 and M6 from the difference of two views. Returns true when something changed.
    fn view_tweens(&mut self, last: &ViewFacts, new: &ViewFacts, still: bool, now: u64) -> bool {
        let tune = self.tune();
        let bouncy = Curve::timed(BOUNCY, &tune);
        let tw = |from: f64, to: f64, delay_ms: u64, ms: u64, curve: Curve| Tween {
            from,
            to,
            start: now,
            delay_ms,
            ms,
            curve,
        };
        let mut changed = false;
        if last.state != new.state {
            changed = true;
            // Hide on the old state.
            let old = ViewId::State(last.state);
            let op = self.current(old, Prop::Opacity, now);
            let sc = self.current(old, Prop::Scale, now);
            self.tweens.retain(|k, _| k.0 != old);
            let open_old = last.state == NotchState::Expanded;
            if op > 0.0 {
                self.put(
                    old,
                    Prop::Opacity,
                    tw(op, 0.0, 0, if open_old { 110 } else { 100 }, Curve::EaseIn),
                );
                self.put(
                    old,
                    Prop::Scale,
                    tw(
                        sc,
                        if open_old { 0.95 } else { 0.9 },
                        0,
                        if open_old { 190 } else { 150 },
                        Curve::EaseIn,
                    ),
                );
            }
            // Show on the new state. Without a tween a state not shown has opacity 0.
            let nv = ViewId::State(new.state);
            let op = self
                .tweens
                .get(&(nv, Prop::Opacity))
                .map(|t| t.value(now))
                .unwrap_or(0.0);
            let sc = self
                .tweens
                .get(&(nv, Prop::Scale))
                .map(|t| t.value(now))
                .unwrap_or(1.0);
            let open = new.state == NotchState::Expanded;
            let rev = op > 0.0;
            let (d_op, d_sc) = if rev {
                (0, 0)
            } else if open {
                (35, 0)
            } else {
                (95, 95)
            };
            self.put(
                nv,
                Prop::Opacity,
                tw(op, 1.0, d_op, if open { 220 } else { 180 }, Curve::EaseOut),
            );
            let s0 = if rev {
                sc
            } else if open {
                0.91
            } else {
                0.84
            };
            self.put(
                nv,
                Prop::Scale,
                tw(s0, 1.0, d_sc, if open { 480 } else { 420 }, bouncy),
            );
            // M6: rows unfold when the open notch appears from nothing.
            if open && !rev {
                for i in 0..7u8 {
                    let off = -((8.0 + 5.0 * i as f64).min(34.0));
                    self.put(
                        ViewId::Row(i),
                        Prop::OffsetY,
                        tw(off, 0.0, 14 * i as u64, 480, bouncy),
                    );
                }
            }
        } else if new.state == NotchState::Expanded {
            if last.page != new.page {
                changed = true;
                self.put(
                    ViewId::Page,
                    Prop::Opacity,
                    tw(0.15, 1.0, 0, 180, Curve::EaseOut),
                );
                self.put(ViewId::Page, Prop::OffsetY, tw(12.0, 0.0, 0, 340, bouncy));
            } else if new.page == OpenPage::Home && last.main_is_player != new.main_is_player {
                changed = true;
                self.put(
                    ViewId::Main,
                    Prop::Opacity,
                    tw(0.0, 1.0, 0, 220, Curve::EaseOut),
                );
                self.put(ViewId::Main, Prop::OffsetY, tw(10.0, 0.0, 0, 360, bouncy));
            }
        }
        if still {
            changed |= !self.tweens.is_empty();
            self.tweens.clear();
        } else {
            self.drop_faded(now);
        }
        changed
    }

    /// A view whose opacity reached 0 takes no room: its scale tween ends and its scale is 1 (M5).
    fn drop_faded(&mut self, now: u64) {
        let gone: Vec<ViewId> = self
            .tweens
            .iter()
            .filter(|(k, t)| k.1 == Prop::Opacity && t.to == 0.0 && t.ended(now))
            .map(|(k, _)| k.0)
            .collect();
        self.tweens.retain(|k, _| !gone.contains(&k.0));
        self.tweens.retain(|_, t| !t.ended(now));
    }

    /// `Timer(Overlay(Frame))` (M3 step 2). A late timer after disarm is ignored.
    pub fn frame(&mut self, now: u64, out: &mut Vec<Out>) {
        if !self.frame {
            return;
        }
        let dt = now.saturating_sub(self.last_frame).clamp(1, 50) as f64 / 1000.0;
        self.last_frame = now;
        for i in 0..6 {
            if !self.springs[i].step(dt) {
                self.bad(i as u8, out);
            }
        }
        self.drop_faded(now);
        out.push(Out::View);
        self.pay_rest(out);
        self.settle_frame(out);
    }

    /// `Timer(Overlay(AiRing))`: one view update with the new `ring_turn`.
    pub fn ring_tick(&mut self, out: &mut Vec<Out>) {
        if self.ring_start.is_some() {
            out.push(Out::View);
        }
    }

    /// `System(Resumed)`: every spring jumps to its target, every tween to its end.
    pub fn resumed(&mut self, now: u64, out: &mut Vec<Out>) {
        self.snap(true, false, now, out);
    }

    /// `System(Ending)`.
    pub fn ending(&mut self, out: &mut Vec<Out>) {
        self.frame = false;
        self.ring_start = None;
        out.push(Out::DisarmFrame);
        out.push(Out::DisarmRing);
    }
}

/// The dictation dot: 1 → .35 → 1, 550 ms each way (M9).
pub fn dot_opacity(elapsed_ms: u64) -> f64 {
    let p = (elapsed_ms % 1100) as f64 / 550.0;
    let t = if p <= 1.0 { p } else { 2.0 - p };
    1.0 - 0.65 * (1.0 - (PI * t).cos()) / 2.0
}

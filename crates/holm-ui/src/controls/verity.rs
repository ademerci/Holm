//! `VerityFace`, `VerityLane`, and `TreatView` wired directly to
//! `holm_core::tools::verity::{Verity, VerityMood, VerityRoam}`
//! (`Holm.App/Controls/VerityFace.cs` & `VerityLane.cs`).

use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

use holm_core::design::Designs;
use holm_core::tools::verity::{VerityMood, VerityRoam};
use taffy::AvailableSpace;

use crate::controls::verity_winter::VerityWinter;
use crate::controls::winter_art::{SantaHat, WinterArt};
use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, GradientStop, LineCap, LineJoin,
    PositionedGlyph, Rect, VectorPath, VectorPathBuilder,
};
use crate::scene::{CustomControl, NodeId, Scene};
use crate::text::{TextEngine, TextStyle};
use crate::theme::Look;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VerityCue {
    #[default]
    None,
    Surprised,
    Cheer,
    Yawn,
}

const FACE_INK: Color32 = Color32(0xFF15_120A);
const HEART_COLOR: Color32 = Color32(0xFFFF_375F);
const COOKIE_COLOR: Color32 = Color32(0xFFD0_8A3E);
const CHIP_COLOR: Color32 = Color32(0xFF5A_3418);

struct VerityFaceInner {
    mood: VerityMood,
    cue: VerityCue,
    active: bool,
    animate: bool,
    blinking: bool,
    posed: bool,
    chewing: bool,
    sleepy: bool,
    squash: f64,
    angle: f64,
    look: f64,
    wears_santa_hat: bool,
    ink_z: Color32,
    started_s: f64,
    petted_at_s: f64,
    hop_at_s: f64,
    cue_at_s: f64,
    next_blink_s: f64,
    next_hop_s: f64,
    next_yawn_s: f64,
    rng_state: u64,
    last_now_s: f64,
}

impl VerityFaceInner {
    const CUE_FOR_S: f64 = 1.6;
    const HEARTS_FOR_S: f64 = 1.4;
    const HOP_FOR_S: f64 = 0.5;

    fn next_rand(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x as f64) / (u64::MAX as f64)
    }

    fn hearts_showing(&self, now_s: f64) -> bool {
        self.petted_at_s >= 0.0 && (now_s - self.petted_at_s) < Self::HEARTS_FOR_S
    }

    fn hopping(&self, now_s: f64) -> bool {
        self.hop_at_s >= 0.0 && (now_s - self.hop_at_s) < Self::HOP_FOR_S
    }

    fn active_cue(&self, now_s: f64) -> VerityCue {
        if self.cue_at_s >= 0.0 && (now_s - self.cue_at_s) < Self::CUE_FOR_S {
            self.cue
        } else {
            VerityCue::None
        }
    }

    fn needs_frames(&self, now_s: f64) -> bool {
        self.active
            && self.animate
            && ((!self.posed && (self.mood == VerityMood::Dancing || self.hopping(now_s)))
                || self.hearts_showing(now_s)
                || self.active_cue(now_s) != VerityCue::None
                || self.chewing)
    }

    fn schedule_timers(&mut self, now_s: f64) {
        let blinks = self.active && matches!(self.mood, VerityMood::Awake | VerityMood::Dancing);
        if blinks && self.next_blink_s.is_infinite() {
            self.blinking = false;
            let r = self.next_rand();
            self.next_blink_s = now_s + 1.5 + r * 3.0;
        } else if !blinks {
            self.blinking = false;
            self.next_blink_s = f64::INFINITY;
        }

        let hops = self.active && self.animate && !self.posed && self.mood == VerityMood::Awake;
        if hops && self.next_hop_s.is_infinite() {
            let r = self.next_rand();
            self.next_hop_s = now_s + 3.0 + r * 6.0;
        } else if !hops {
            self.next_hop_s = f64::INFINITY;
        }

        let yawns =
            self.active && self.sleepy && matches!(self.mood, VerityMood::Awake | VerityMood::Hungry);
        if yawns && self.next_yawn_s.is_infinite() {
            let r = self.next_rand();
            self.next_yawn_s = now_s + 8.0 + r * 20.0;
        } else if !yawns {
            self.next_yawn_s = f64::INFINITY;
        }
    }

    fn step(&mut self, now_s: f64) -> bool {
        self.last_now_s = now_s;
        if !self.active {
            return false;
        }
        self.schedule_timers(now_s);

        if now_s >= self.next_blink_s {
            self.blinking = !self.blinking;
            let r = self.next_rand();
            self.next_blink_s = now_s + if self.blinking { 0.140 } else { 2.5 + r * 4.0 };
        }
        if now_s >= self.next_hop_s {
            self.hop_at_s = now_s;
            let r = self.next_rand();
            self.next_hop_s = now_s + 5.0 + r * 8.0;
        }
        if now_s >= self.next_yawn_s {
            let r = self.next_rand();
            self.next_yawn_s = now_s + 25.0 + r * 30.0;
            if !matches!(self.mood, VerityMood::Asleep | VerityMood::Happy) {
                self.cue = VerityCue::Yawn;
                self.cue_at_s = now_s;
            }
        }
        self.needs_frames(now_s)
    }
}

/// Animated yellow Verity mascot (`VerityFace.cs`).
#[derive(Clone)]
pub struct VerityFace {
    inner: Arc<Mutex<VerityFaceInner>>,
}

impl VerityFace {
    pub fn new(ink_z: Color32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VerityFaceInner {
                mood: VerityMood::Awake,
                cue: VerityCue::None,
                active: false,
                animate: true,
                blinking: false,
                posed: false,
                chewing: false,
                sleepy: false,
                squash: 0.0,
                angle: 0.0,
                look: 0.0,
                wears_santa_hat: false,
                ink_z,
                started_s: 0.0,
                petted_at_s: -10.0,
                hop_at_s: -10.0,
                cue_at_s: -10.0,
                next_blink_s: f64::INFINITY,
                next_hop_s: f64::INFINITY,
                next_yawn_s: f64::INFINITY,
                rng_state: 0x9E37_79B9_7F4A_7C15,
                last_now_s: 0.0,
            })),
        }
    }

    pub fn pose(&self, squash: f64, angle: f64, look: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.posed = true;
        g.squash = squash;
        g.angle = angle;
        g.look = look;
    }

    pub fn set_mood(&self, mood: VerityMood, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.mood = mood;
        g.schedule_timers(now_s);
    }

    pub fn set_active(&self, active: bool, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active = active;
        if active {
            g.started_s = now_s;
        }
        g.schedule_timers(now_s);
    }

    pub fn set_animate(&self, animate: bool, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.animate = animate;
        g.schedule_timers(now_s);
    }

    pub fn set_chewing(&self, chewing: bool) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).chewing = chewing;
    }

    pub fn set_sleepy(&self, sleepy: bool, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.sleepy = sleepy;
        g.schedule_timers(now_s);
    }

    pub fn set_wears_santa_hat(&self, wears: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .wears_santa_hat = wears;
    }

    pub fn wears_santa_hat(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .wears_santa_hat
    }

    pub fn with_santa_hat(self, wears: bool) -> Self {
        self.set_wears_santa_hat(wears);
        self
    }

    pub fn pet(&self, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.petted_at_s = now_s;
        g.last_now_s = now_s;
        g.schedule_timers(now_s);
    }

    pub fn express(&self, cue: VerityCue, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if cue == VerityCue::Yawn && matches!(g.mood, VerityMood::Asleep | VerityMood::Happy) {
            return;
        }
        g.cue = cue;
        g.cue_at_s = now_s;
        g.last_now_s = now_s;
        if cue == VerityCue::Cheer {
            g.petted_at_s = now_s;
        }
        g.schedule_timers(now_s);
    }

    pub fn hop(&self, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.hop_at_s = now_s;
        g.last_now_s = now_s;
    }

    pub fn step(&self, now_s: f64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .step(now_s)
    }

    pub fn is_active(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).active
    }

    /// When the face next changes on its own (a blink, hop or yawn); infinite when never.
    pub fn next_event_s(&self) -> f64 {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.next_blink_s.min(g.next_hop_s).min(g.next_yawn_s)
    }

    pub fn needs_frames_at(&self, now_s: f64) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .needs_frames(now_s)
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now_s = g.last_now_s;
        let size = bounds.width.min(bounds.height);
        if size <= 0.0 {
            return;
        }
        let big = size >= 24.0;
        let ball = if big || g.wears_santa_hat {
            size * 0.82
        } else {
            size
        };
        let x = bounds.x + (bounds.width - ball) * 0.5;
        let mut y = bounds.y + bounds.height - ball;
        let seconds = (now_s - g.started_s).max(0.0);

        let (squash, angle, look) = if g.posed {
            (g.squash, g.angle, g.look)
        } else if g.mood == VerityMood::Dancing && g.active && g.animate {
            let hop = (seconds * PI * 2.0).sin().abs();
            y -= (hop * ball as f64 * if big { 0.12 } else { 0.08 }) as f32;
            ((1.0 - hop) * 0.06, 0.0, 0.0)
        } else if g.hopping(now_s) && g.active && g.animate {
            let p = ((now_s - g.hop_at_s) / VerityFaceInner::HOP_FOR_S).clamp(0.0, 1.0);
            y -= (4.0 * p * (1.0 - p) * ball as f64 * 0.22) as f32;
            let sq = if p < 0.15 {
                0.14 * (1.0 - p / 0.15)
            } else if p > 0.85 {
                0.14 * (p - 0.85) / 0.15
            } else {
                -0.07
            };
            (sq, 0.0, 0.0)
        } else {
            (0.0, 0.0, 0.0)
        };

        let sq = squash as f32;
        let body = Rect::new(
            x - ball * sq * 0.5,
            y + ball * sq,
            ball * (1.0 + sq),
            ball * (1.0 - sq),
        );
        let r = body.width * 0.5;
        let ry = body.height * 0.5;
        let cx = body.x + r;
        let cy = body.y + ry;

        if angle.abs() > 1e-4 {
            list.push(DisplayCommand::PushLayer {
                opacity: 1.0,
                transform: Affine2D::translate(cx, cy)
                    * Affine2D::rotate_deg(angle as f32)
                    * Affine2D::translate(-cx, -cy),
            });
        }

        // Body ellipse
        let body_brush = Brush::RadialGradient {
            center: [0.45, 0.4],
            origin: [0.4, 0.3],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32(0xFFF7_E35A),
                },
                GradientStop {
                    offset: 0.62,
                    color: Color32(0xFFF0_D52E),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32(0xFFD4_A915),
                },
            ],
        };
        list.push(DisplayCommand::FillEllipse {
            center: [cx, cy],
            rx: r,
            ry,
            brush: body_brush,
        });

        // Soft upper-left sheen
        let sheen = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32(0x55FF_FAD0),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32(0x00FF_FAD0),
                },
            ],
        };
        list.push(DisplayCommand::FillEllipse {
            center: [cx - r * 0.3, cy - ry * 0.42],
            rx: r * 0.42,
            ry: ry * 0.3,
            brush: sheen,
        });

        let stroke = (ball * 0.026).max(1.0);
        let cue = g.active_cue(now_s);
        let cue_time = ((now_s - g.cue_at_s) / VerityFaceInner::CUE_FOR_S).clamp(0.0, 1.0);
        let closed = g.mood == VerityMood::Asleep || g.blinking || cue == VerityCue::Yawn;
        let gaze = (look as f32) * r * 0.1;

        for side in [-1.0_f32, 1.0_f32] {
            let ex = cx + side * r * 0.24 + gaze;
            let ey = cy - ry * 0.2;
            if cue == VerityCue::Cheer {
                let path = quad_arc(ex - r * 0.1, ey + ry * 0.06, ex + r * 0.1, ey + ry * 0.06, ey - ry * 0.1);
                list.push(DisplayCommand::StrokePath {
                    path,
                    brush: Brush::Solid(FACE_INK),
                    width: stroke,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            } else if closed {
                let path = quad_arc(ex - r * 0.09, ey + ry * 0.04, ex + r * 0.09, ey + ry * 0.04, ey + ry * 0.1);
                list.push(DisplayCommand::StrokePath {
                    path,
                    brush: Brush::Solid(FACE_INK),
                    width: stroke,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            } else if cue == VerityCue::Surprised {
                list.push(DisplayCommand::FillEllipse {
                    center: [ex, ey],
                    rx: (r * 0.11).max(1.2),
                    ry: (ry * 0.17).max(1.8),
                    brush: Brush::Solid(FACE_INK),
                });
            } else {
                list.push(DisplayCommand::FillEllipse {
                    center: [ex, ey],
                    rx: (r * 0.075).max(0.9),
                    ry: (ry * 0.145).max(1.6),
                    brush: Brush::Solid(FACE_INK),
                });
            }
        }

        let corner_y = cy + ry * 0.24;
        let mx = cx + gaze * 0.6;
        if matches!(cue, VerityCue::Surprised | VerityCue::Yawn) {
            let open = if cue == VerityCue::Yawn {
                (cue_time.min(1.0) * PI).sin() as f32
            } else {
                1.0
            };
            let wide = if cue == VerityCue::Yawn {
                r * 0.17
            } else {
                r * 0.13
            };
            let tall = if cue == VerityCue::Yawn {
                ry * (0.06 + 0.22 * open)
            } else {
                ry * 0.14
            };
            list.push(DisplayCommand::FillEllipse {
                center: [mx, corner_y + ry * 0.12],
                rx: wide,
                ry: tall,
                brush: Brush::Solid(FACE_INK),
            });
        } else if g.chewing {
            let chew = (seconds * PI * 3.0).sin().abs() as f32;
            list.push(DisplayCommand::FillEllipse {
                center: [mx, corner_y + ry * 0.1],
                rx: r * (0.2 - 0.06 * chew),
                ry: ry * (0.03 + 0.1 * chew),
                brush: Brush::Solid(FACE_INK),
            });
        } else {
            let hungry = g.mood == VerityMood::Hungry && cue == VerityCue::None;
            let half = if hungry { r * 0.36 } else { r * 0.7 };
            let dip = if hungry { -ry * 0.12 } else { ry * 0.42 };
            let lift = if hungry { ry * 0.08 } else { -ry * 0.1 };
            let mut pb = VectorPathBuilder::new();
            pb.move_to([mx - half, corner_y + lift]).cubic_to(
                [mx - half * 0.74, corner_y + dip],
                [mx + half * 0.74, corner_y + dip],
                [mx + half, corner_y + lift],
            );
            if cue == VerityCue::Cheer {
                pb.close();
            }
            let smile = pb.build();
            if cue == VerityCue::Cheer {
                list.push(DisplayCommand::FillPath {
                    path: smile.clone(),
                    brush: Brush::Solid(FACE_INK),
                    even_odd: false,
                });
            }
            list.push(DisplayCommand::StrokePath {
                path: smile,
                brush: Brush::Solid(FACE_INK),
                width: stroke,
                cap: LineCap::Round,
                join: LineJoin::Round,
                glow: None,
            });
        }

        if g.wears_santa_hat {
            let hat_height = body.height * 0.44;
            let hat = Rect::new(
                cx - body.width * 0.41,
                body.y - hat_height * 0.43,
                body.width * 1.02,
                hat_height,
            );
            SantaHat::draw(hat, list);
        }

        if angle.abs() > 1e-4 {
            list.push(DisplayCommand::PopLayer);
        }

        if !big {
            return;
        }
        if g.mood == VerityMood::Asleep {
            let style = TextStyle {
                font_family: "sans".to_string(),
                font_size: size * 0.2,
                color: g.ink_z,
                ..TextStyle::default()
            };
            let laid = text.layout_text("z", &style, None);
            for batch in &laid.runs {
                let glyphs = batch
                    .glyphs
                    .iter()
                    .map(|gl| PositionedGlyph {
                        glyph_key: gl.glyph_key,
                        x: cx + r * 0.75 + gl.x,
                        y: bounds.y + size * 0.02 + gl.y,
                    })
                    .collect();
                list.push(DisplayCommand::DrawGlyphRun {
                    color: batch.color,
                    glyphs,
                });
            }
        }
        if g.hearts_showing(now_s) {
            let t = ((now_s - g.petted_at_s) / VerityFaceInner::HEARTS_FOR_S) as f32;
            for i in 0..3 {
                let k = (t * 1.4 - (i as f32) * 0.2).clamp(0.0, 1.0);
                if k <= 0.0 || k >= 1.0 {
                    continue;
                }
                let hx = cx + ((i - 1) as f32) * r * 0.75;
                let hy = y + ball * 0.2 - k * size * 0.45;
                list.push(DisplayCommand::PushLayer {
                    opacity: 1.0 - k,
                    transform: Affine2D::IDENTITY,
                });
                list.push(DisplayCommand::FillPath {
                    path: heart_at(hx, hy, size * 0.14),
                    brush: Brush::Solid(HEART_COLOR),
                    even_odd: false,
                });
                list.push(DisplayCommand::PopLayer);
            }
        }
    }
}

impl CustomControl for VerityFace {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(30.0),
            height: known.height.unwrap_or(30.0),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        VerityFace::paint(self, bounds, list, text);
    }

    fn needs_frames(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.needs_frames(g.last_now_s)
    }
}

fn quad_arc(x1: f32, y1: f32, x2: f32, y2: f32, through_y: f32) -> VectorPath {
    let mut pb = VectorPathBuilder::new();
    pb.move_to([x1, y1])
        .quad_to([(x1 + x2) * 0.5, 2.0 * through_y - (y1 + y2) * 0.5], [x2, y2]);
    pb.build()
}

fn heart_at(x: f32, y: f32, s: f32) -> VectorPath {
    let mut pb = VectorPathBuilder::new();
    pb.move_to([x, y + s * 0.9])
        .cubic_to([x - s * 1.1, y + s * 0.2], [x - s * 0.5, y - s * 0.6], [x, y])
        .cubic_to([x + s * 0.5, y - s * 0.6], [x + s * 1.1, y + s * 0.2], [x, y + s * 0.9])
        .close();
    pb.build()
}

/// Cookie treat visual (`TreatView` in `VerityLane.cs:158-171`).
#[derive(Clone, Copy, Debug)]
pub struct TreatView {
    pub left: f64,
}

impl Default for TreatView {
    fn default() -> Self {
        Self { left: 1.0 }
    }
}

impl TreatView {
    pub const SIZE: f32 = 9.0;

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let r = (Self::SIZE * 0.5 * self.left.max(0.15) as f32).max(0.5);
        let cx = bounds.x + Self::SIZE * 0.5;
        let cy = bounds.y + Self::SIZE - r;
        list.push(DisplayCommand::FillEllipse {
            center: [cx, cy],
            rx: r,
            ry: r,
            brush: Brush::Solid(COOKIE_COLOR),
        });
        for (dx, dy) in [(-0.4_f32, -0.3_f32), (0.35, -0.1), (-0.05, 0.4)] {
            list.push(DisplayCommand::FillEllipse {
                center: [cx + dx * r, cy + dy * r],
                rx: r * 0.2,
                ry: r * 0.2,
                brush: Brush::Solid(CHIP_COLOR),
            });
        }
    }
}

struct VerityLaneInner {
    roam: VerityRoam,
    mood: VerityMood,
    active: bool,
    animate: bool,
    press_at: Option<[f64; 2]>,
    drag_last_at: [f64; 2],
    drag_last_s: f64,
    drag_speed: [f64; 2],
    on_petted: Option<Arc<dyn Fn() + Send + Sync>>,
    on_ate: Option<Arc<dyn Fn() + Send + Sync>>,
    rng_state: u64,
    winter: Option<VerityWinter>,
    paw_prints: bool,
    snowball: bool,
    last_width: f64,
    last_height: f64,
    winter_ice: Color32,
    winter_glow: Color32,
}

impl VerityLaneInner {
    fn next_rand(&mut self) -> f64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        (x as f64) / (u64::MAX as f64)
    }
}

/// Interactive roaming lane over a toolbar row (`VerityLane.cs`).
#[derive(Clone)]
pub struct VerityLane {
    pub face: VerityFace,
    inner: Arc<Mutex<VerityLaneInner>>,
}

impl VerityLane {
    pub const SIZE: f64 = 30.0;
    pub const FLOOR: f64 = 2.0;
    pub const GAP: f64 = 4.0;
    pub const HEADROOM: f64 = 16.0;
    pub const FRAME_INTERVAL_S: f64 = 0.033;

    pub fn new(ink_z: Color32, seed: u64) -> Self {
        let face = VerityFace::new(ink_z);
        let roam = VerityRoam::with_seed(480.0, Self::SIZE, seed, Some(Self::HEADROOM));
        let is_dark = Designs::luminance(ink_z.argb()) > 0.5;
        face.pose(roam.squash(), roam.angle(), roam.gaze());
        Self {
            face,
            inner: Arc::new(Mutex::new(VerityLaneInner {
                roam,
                mood: VerityMood::Awake,
                active: false,
                animate: true,
                press_at: None,
                drag_last_at: [0.0, 0.0],
                drag_last_s: 0.0,
                drag_speed: [0.0, 0.0],
                on_petted: None,
                on_ate: None,
                rng_state: seed.max(1),
                winter: None,
                paw_prints: false,
                snowball: false,
                last_width: 0.0,
                last_height: Self::SIZE + Self::FLOOR,
                winter_ice: WinterArt::ice_for_dark(is_dark),
                winter_glow: WinterArt::glow_for_dark(is_dark),
            })),
        }
    }

    pub fn set_winter_look(&self, look: &Look) {
        let ice = WinterArt::ice(look);
        let glow = WinterArt::glow(look);
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.winter_ice = ice;
        g.winter_glow = glow;
        if let Some(ref w) = g.winter {
            w.set_colors(ice, glow);
        }
    }

    pub fn dress_for_winter(&self, paw_prints: bool, snowball: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if (g.paw_prints, g.snowball) == (paw_prints, snowball) {
            return;
        }
        g.paw_prints = paw_prints;
        g.snowball = snowball;
        if paw_prints || snowball {
            let ice = g.winter_ice;
            let glow = g.winter_glow;
            let floor_y = g.last_height.max(Self::SIZE + Self::FLOOR) - Self::FLOOR;
            let x = g.roam.x();
            let winter = g
                .winter
                .get_or_insert_with(|| VerityWinter::with_colors(ice, glow));
            winter.advance(0.0, x, floor_y, false, paw_prints, snowball);
        } else if let Some(ref w) = g.winter {
            w.clear();
        }
    }

    pub fn toss_snowball(&self) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.active && g.animate && g.snowball && g.last_width > 0.0
            && let Some(ref w) = g.winter
        {
            let floor_y = g.last_height.max(Self::SIZE + Self::FLOOR) - Self::FLOOR;
            w.toss(g.roam.x(), floor_y - Self::SIZE * 0.55, g.last_width);
        }
    }

    pub fn winter(&self) -> Option<VerityWinter> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .winter
            .clone()
    }

    pub fn set_on_petted(&self, cb: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_petted = cb;
    }

    pub fn set_on_ate(&self, cb: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).on_ate = cb;
    }

    pub fn set_mood(&self, mood: VerityMood, now_s: f64) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).mood = mood;
        self.face.set_mood(mood, now_s);
    }

    pub fn set_active(&self, active: bool, now_s: f64) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.active = active;
            if (!g.active || !g.animate)
                && let Some(ref w) = g.winter
            {
                w.clear();
            }
        }
        self.face.set_active(active, now_s);
    }

    pub fn set_animate(&self, animate: bool, now_s: f64) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.animate = animate;
            if (!g.active || !g.animate)
                && let Some(ref w) = g.winter
            {
                w.clear();
            }
        }
        self.face.set_animate(animate, now_s);
    }

    pub fn is_timer_active(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active && g.animate
    }

    pub fn react(&self, cue: VerityCue, now_s: f64) {
        self.face.express(cue, now_s);
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.active && g.animate {
            g.roam.jump();
        }
    }

    pub fn feed(&self, width: f64) {
        let ate_cb = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.active || !g.animate {
                g.on_ate.clone()
            } else {
                let dir = if g.roam.x() > width * 0.5 { -1.0 } else { 1.0 };
                let offset = 20.0 + g.next_rand() * 30.0;
                let x = g.roam.x() + dir * offset;
                g.roam.feed(x);
                None
            }
        };
        if let Some(cb) = ate_cb {
            cb();
        }
    }

    pub fn notice(&self, x: Option<f64>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .roam
            .notice(x);
    }

    /// Computes free floor spans in `lane_bounds` coordinates around overlapping sibling rects.
    pub fn free_stretches(lane_bounds: Rect, sibling_rects: &[Rect]) -> Vec<(f64, f64)> {
        let mut taken: Vec<(f64, f64)> = sibling_rects
            .iter()
            .filter(|r| {
                r.width > 0.0
                    && r.bottom() > lane_bounds.y + 1.0
                    && r.y < lane_bounds.bottom() - 1.0
            })
            .map(|r| {
                (
                    (r.x - lane_bounds.x) as f64 - Self::GAP,
                    (r.right() - lane_bounds.x) as f64 + Self::GAP,
                )
            })
            .collect();
        taken.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut free = Vec::new();
        let mut from = 0.0_f64;
        let width = lane_bounds.width as f64;
        for (s_from, s_to) in taken {
            if s_from > from {
                free.push((from, s_from));
            }
            from = from.max(s_to);
        }
        if from < width {
            free.push((from, width));
        }
        free
    }

    /// Collects visible sibling rects from `scene` for `lane_node` and computes free stretches.
    pub fn free_stretches_in_scene(scene: &Scene, lane_node: NodeId) -> Vec<(f64, f64)> {
        let Some(lane) = scene.nodes.get(lane_node) else {
            return Vec::new();
        };
        let Some(parent_id) = lane.parent else {
            return vec![(0.0, lane.window_rect.width as f64)];
        };
        let Some(parent) = scene.nodes.get(parent_id) else {
            return vec![(0.0, lane.window_rect.width as f64)];
        };
        let siblings: Vec<Rect> = parent
            .children
            .iter()
            .filter(|&&cid| cid != lane_node)
            .filter_map(|&cid| scene.nodes.get(cid))
            .filter(|n| n.visible)
            .map(|n| n.window_rect)
            .collect();
        Self::free_stretches(lane.window_rect, &siblings)
    }

    pub fn tick(&self, dt_s: f64, now_s: f64, lane_bounds: Rect, sibling_rects: &[Rect]) {
        let (outcome, eating, squash, angle, gaze, ate_cb, winter_step) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if lane_bounds.width > 0.0 {
                g.last_width = lane_bounds.width as f64;
                let free = Self::free_stretches(lane_bounds, sibling_rects);
                g.roam.set_floor(lane_bounds.width as f64, &free);
            }
            if lane_bounds.height > 0.0 {
                g.last_height = lane_bounds.height as f64;
            }
            let mood = g.mood;
            let outcome = g.roam.step(dt_s, mood);
            let ate_cb = if outcome.ate { g.on_ate.clone() } else { None };
            let winter_step = if g.paw_prints || g.snowball {
                g.winter.clone().map(|w| {
                    let floor_y = g.last_height.max(Self::SIZE + Self::FLOOR) - Self::FLOOR;
                    let grounded = g.roam.lift() < 1.0 && !g.roam.held();
                    (w, g.roam.x(), floor_y, grounded, g.paw_prints, g.snowball)
                })
            } else {
                None
            };
            (
                outcome,
                g.roam.eating(),
                g.roam.squash(),
                g.roam.angle(),
                g.roam.gaze(),
                ate_cb,
                winter_step,
            )
        };
        let _ = outcome;
        if let Some((w, x, floor_y, grounded, prints, snowball)) = winter_step {
            w.advance(dt_s.max(0.0), x, floor_y, grounded, prints, snowball);
        }
        self.face.set_chewing(eating);
        self.face.pose(squash, angle, gaze);
        self.face.step(now_s);
        if let Some(cb) = ate_cb {
            cb();
        }
    }

    pub fn pointer_down(&self, local_x: f64, local_y: f64, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.press_at = Some([local_x, local_y]);
        g.drag_last_at = [local_x, local_y];
        g.drag_last_s = now_s;
        g.drag_speed = [0.0, 0.0];
    }

    pub fn pointer_move(&self, local_x: f64, local_y: f64, lane_height: f64, now_s: f64) {
        let (squash, angle, gaze) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(start) = g.press_at else {
                return;
            };
            if !g.roam.held() {
                if (local_x - start[0]).abs() < 4.0 && (local_y - start[1]).abs() < 4.0 {
                    return;
                }
                g.roam.grab();
            }
            let dt = now_s - g.drag_last_s;
            if dt > 0.005 {
                let vx = (local_x - g.drag_last_at[0]) / dt;
                let vy = (local_y - g.drag_last_at[1]) / dt;
                g.drag_speed[0] = g.drag_speed[0] * 0.5 + vx * 0.5;
                g.drag_speed[1] = g.drag_speed[1] * 0.5 + vy * 0.5;
            }
            g.drag_last_at = [local_x, local_y];
            g.drag_last_s = now_s;
            let floor_y = lane_height.max(Self::SIZE + Self::FLOOR) - Self::FLOOR;
            g.roam
                .hold_at(local_x, floor_y - local_y - Self::SIZE * 0.41);
            (g.roam.squash(), g.roam.angle(), g.roam.gaze())
        };
        self.face.pose(squash, angle, gaze);
    }

    pub fn pointer_up(&self, now_s: f64) {
        let pet_cb = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.press_at.is_none() {
                return;
            }
            g.press_at = None;
            if g.roam.held() {
                let stale = (now_s - g.drag_last_s) > 0.08;
                let vx = if stale { 0.0 } else { g.drag_speed[0] };
                let vy = if stale { 0.0 } else { -g.drag_speed[1] };
                g.roam.throw(vx, vy);
                None
            } else {
                g.roam.jump();
                g.on_petted.clone()
            }
        };
        if let Some(cb) = pet_cb {
            cb();
        }
    }

    pub fn position(&self) -> (f64, f64, bool, bool) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.roam.x(),
            g.roam.lift(),
            g.roam.held(),
            g.roam.treat().is_some(),
        )
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        let (x, lift, treat_opt, treat_left, winter) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if bounds.width > 0.0 {
                g.last_width = bounds.width as f64;
            }
            if bounds.height > 0.0 {
                g.last_height = bounds.height as f64;
            }
            (
                g.roam.x() as f32,
                g.roam.lift() as f32,
                g.roam.treat(),
                g.roam.treat_left(),
                g.winter.clone(),
            )
        };
        let lane_h = if bounds.height > 0.0 {
            bounds.height
        } else {
            (Self::SIZE + Self::FLOOR) as f32
        };
        let floor_y = bounds.y + lane_h - Self::FLOOR as f32;

        if let Some(w) = winter {
            w.paint(bounds, list);
        }

        if let Some((tx, th)) = treat_opt {
            let treat_rect = Rect::new(
                bounds.x + tx as f32 - TreatView::SIZE * 0.5,
                floor_y - TreatView::SIZE - th as f32,
                TreatView::SIZE,
                TreatView::SIZE,
            );
            TreatView { left: treat_left }.paint(treat_rect, list);
        }

        let face_rect = Rect::new(
            bounds.x + x - (Self::SIZE * 0.5) as f32,
            floor_y - Self::SIZE as f32 - lift,
            Self::SIZE as f32,
            Self::SIZE as f32,
        );
        self.face.paint(face_rect, list, text);
    }
}

impl CustomControl for VerityLane {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => w,
                _ => 480.0,
            }),
            height: known
                .height
                .unwrap_or((Self::SIZE + Self::FLOOR) as f32),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        VerityLane::paint(self, bounds, list, text);
    }

    fn needs_frames(&self) -> bool {
        self.is_timer_active()
    }
}

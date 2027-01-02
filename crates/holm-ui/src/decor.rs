//! Drawing `DecorView` (`winter-and-verity.md`, `designs.md` *Drawing measures* DSN-018, DSN-021, DSN-026 to
//! DSN-031): Verity, her cookie, prints and snowball, the hats, snow, snow edge, lights, village, sparkle, sleigh,
//! candle, ribbon and frost. Snow moves by redrawing only the old and new box of each flake over a cached picture of
//! the surface (W12, the box redraw that brought the prototype's snow under the step 4 limit).

use crate::paint::Canvas;
use holm_view::decor::{Eyes, Flakes, Mouth, SceneView, Sleigh, Sparkle, VerityView, colours as k};
use holm_view::design::{Argb, alpha, with_alpha};
use std::f64::consts::PI;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{
    Affine, BezPath, Circle, Ellipse, Line, Point, Rect, RoundedRect, Shape, Stroke, Vec2,
};
use vello_cpu::peniko::{ColorStop, Gradient};

fn col(c: Argb) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, alpha(c))
}

fn stops(c: &[Argb], at: &[f32]) -> Vec<ColorStop> {
    c.iter()
        .zip(at)
        .map(|(&c, &p)| ColorStop::from((p, col(c))))
        .collect()
}

fn svg(d: &str) -> BezPath {
    BezPath::from_svg(d).expect("outline of Drawing measures")
}

const HAT_CROWN: &str = "M3,16 C5,12 8,7 14,4 C20,1 27,-0.5 32,3.6 C36,7 35,14 37,20 L32,21 C30,17 30,12 27,11 C26,14 27,16 27,18 C19,16 11,16 3,16Z";
const HAT_FOLD: &str = "M32,20 C30,17 29,13 27,11 C24,8 21,9 19,10 C23,10 25,12 25,16 L27,18 C27,15 26,13 27,11 C30,12 30,18 32,20Z";
const HAT_SHEEN: &str = "M7,12 C12,6 19,2.7 25,2.8 C19,3.5 13,7 10,12Z";
const HAT_BRIM: &str = "M3.4,13.6 C10,12.3 21,12.6 26.7,14.1 C28.8,14.7 29.7,16.1 29.4,18.2 C29.1,20.1 28,21 26,21 C20,20.7 10,20.5 3,21 C0.7,21 0.1,19.6 0.6,17.5 C0.9,15.7 1.7,14.2 3.4,13.6Z";
const EDGE: &str = "M0,0 L0,-3 C5,-3 7,-5 12,-4 C16,-3 18,-2 22,-3 C28,-5 32,-5 38,-3 C44,-1 47,-2 52,-3 C58,-5 61,-4 67,-3 C73,-2 75,-5 81,-5 C86,-5 89,-2 93,-3 C96,-4 98,-4 100,-3 L100,0Z";
const SLEIGH_BODY: &str =
    "M4,7 C7,10 16,12 24,11 L27,5 L31,5 L29,13 C28,16 25,16 20,16 L10,16 C6,16 4,13 4,7Z";
const SLEIGH_RUNNER: &str =
    "M5,17 C5,20 8,21 12,21 L29,21 C32,21 34,19 34,17 M12,16 L12,21 M24,16 L24,21";
const FLAME: &str = "M7,0 C7,3 10,4 10,6 C10,10 4,10 4,6 C4,4 6,3 7,0Z";

/// The colours a decoration takes from the running design.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub ink: Argb,
    pub dark: bool,
    pub instrument: bool,
}

impl Tone {
    fn ink(&self, a: u8) -> Argb {
        with_alpha(self.ink, a)
    }
    fn warm(&self) -> Argb {
        k::pick(
            if self.instrument {
                k::WARM_INSTRUMENT
            } else {
                k::WARM
            },
            self.dark,
        )
    }
    fn ice(&self) -> Argb {
        k::pick(k::ICE, self.dark)
    }
}

impl Canvas {
    fn paint(&mut self, s: &impl Shape, c: Argb) {
        self.ctx.set_paint(col(c));
        self.ctx.fill_path(&s.to_path(0.05));
    }
    fn stroke(&mut self, s: &impl Shape, c: Argb, w: f64) {
        self.ctx.set_paint(col(c));
        self.ctx.set_stroke(Stroke::new(w));
        self.ctx.stroke_path(&s.to_path(0.05));
    }
    fn vertical(&mut self, p: &BezPath, c: &[Argb], at: &[f32]) {
        let b = p.bounding_box();
        let g = Gradient::new_linear((b.x0, b.y0), (b.x0, b.y1)).with_stops(&stops(c, at)[..]);
        self.ctx.set_paint(g);
        self.ctx.fill_path(p);
    }

    /// DSN-030: the hat in its 38×25 box, placed by `to`.
    pub fn hat(&mut self, to: Affine) {
        let old = *self.ctx.transform();
        self.ctx.set_transform(old * to);
        self.vertical(&svg(HAT_CROWN), &k::HAT_CROWN, &[0.0, 0.58, 1.0]);
        self.paint(&svg(HAT_FOLD), k::HAT_FOLD);
        self.paint(&svg(HAT_SHEEN), k::HAT_SHEEN);
        self.vertical(&svg(HAT_BRIM), &k::HAT_FUR, &[0.0, 0.55, 1.0]);
        let ball = Ellipse::new((34.2, 21.0), (3.8, 3.25), 0.0).to_path(0.05);
        self.vertical(&ball, &k::HAT_FUR, &[0.0, 0.55, 1.0]);
        self.ctx.set_transform(old);
    }

    /// DSN-030: the hat on the 30 px logo at `(x, y)`: mirrored, 8 px to its left and 15 px above.
    pub fn logo_hat(&mut self, x: f64, y: f64) {
        self.hat(Affine::translate((x - 8.0 + 38.0, y - 15.0)) * Affine::FLIP_X);
    }

    /// Verity (V2, V4, V5, DSN-018) with her box's bottom middle at `(x, floor)` in a box of `size` px.
    pub fn verity(&mut self, v: &VerityView, x: f64, floor: f64, size: f64, tone: &Tone) {
        let ball = if size >= 24.0 || v.hat {
            size * 0.82
        } else {
            size
        };
        let r = ball / 2.0;
        let bottom = floor - v.lift as f64;
        let (sw, sh) = (1.0 + v.squash as f64, 1.0 - v.squash as f64);
        let centre = Point::new(x, bottom - r);
        let old = *self.ctx.transform();
        // Squash keeps her bottom in place; the somersault turns her about her middle.
        let body = Affine::translate((x, bottom))
            * Affine::scale_non_uniform(sw, sh)
            * Affine::translate((0.0, -r))
            * Affine::rotate((v.angle as f64).to_radians())
            * Affine::translate((-x, -(bottom - r)));
        self.ctx.set_transform(old * body);
        let c = centre;
        let g = Gradient::new_radial((c.x - 0.1 * r, c.y - 0.2 * r), r as f32)
            .with_stops(&stops(&k::BALL, &[0.0, 0.62, 1.0])[..]);
        self.ctx.set_paint(g);
        self.ctx.fill_path(&Circle::new(c, r).to_path(0.05));
        self.paint(
            &Ellipse::new((c.x - 0.3 * r, c.y - 0.42 * r), (0.42 * r, 0.3 * r), 0.0),
            k::SHINE,
        );
        let gx = v.gaze as f64 * 0.1 * r;
        let line = (0.026 * ball).max(1.0);
        for side in [-1.0, 1.0] {
            let e = Point::new(c.x + side * 0.24 * r + gx, c.y - 0.2 * r);
            match v.eyes {
                Eyes::Open => self.paint(
                    &Ellipse::new(e, ((0.075 * r).max(0.9), (0.145 * r).max(1.6)), 0.0),
                    k::EYES,
                ),
                Eyes::Round => self.paint(&Ellipse::new(e, (0.11 * r, 0.17 * r), 0.0), k::EYES),
                Eyes::Shut => {
                    let mut p = BezPath::new();
                    p.move_to((e.x - 0.09 * r, e.y + 0.04 * r));
                    p.quad_to((e.x, e.y + 0.16 * r), (e.x + 0.09 * r, e.y + 0.04 * r));
                    self.stroke(&p, k::EYES, line);
                }
                Eyes::Happy => {
                    let mut p = BezPath::new();
                    p.move_to((e.x - 0.1 * r, e.y + 0.06 * r));
                    p.quad_to((e.x, e.y - 0.26 * r), (e.x + 0.1 * r, e.y + 0.06 * r));
                    self.stroke(&p, k::EYES, line);
                }
            }
        }
        let mx = c.x + gx * 0.6;
        let smile = |half: f64| {
            let mut p = BezPath::new();
            let y = c.y + 0.14 * r;
            p.move_to((mx - half, y));
            p.curve_to(
                (mx - 0.74 * half, c.y + 0.66 * r),
                (mx + 0.74 * half, c.y + 0.66 * r),
                (mx + half, y),
            );
            p
        };
        match v.mouth {
            Mouth::Smile => self.stroke(&smile(0.7 * r), k::EYES, line),
            Mouth::Pout => {
                let mut p = BezPath::new();
                p.move_to((mx - 0.36 * r, c.y + 0.3 * r));
                p.quad_to((mx, c.y + 0.16 * r), (mx + 0.36 * r, c.y + 0.3 * r));
                self.stroke(&p, k::EYES, line);
            }
            Mouth::OpenSmile => {
                let mut p = smile(0.7 * r);
                p.close_path();
                self.paint(&p, k::EYES);
                self.stroke(&p, k::EYES, line);
            }
            Mouth::Oh => self.paint(
                &Ellipse::new((mx, c.y + 0.3 * r), (0.13 * r, 0.14 * r), 0.0),
                k::EYES,
            ),
            Mouth::Yawn(p) => {
                let h = r * (0.06 + 0.22 * (PI * p as f64).sin());
                self.paint(
                    &Ellipse::new((mx, c.y + 0.3 * r), (0.17 * r, h), 0.0),
                    k::EYES,
                );
            }
            Mouth::Chew(cc) => {
                let cc = cc as f64;
                self.paint(
                    &Ellipse::new(
                        (mx, c.y + 0.3 * r),
                        ((0.2 - 0.06 * cc) * r, (0.03 + 0.1 * cc) * r),
                        0.0,
                    ),
                    k::EYES,
                );
            }
        }
        if v.hat {
            // 102 % of the ball's width, 44 % of its height, 43 % of the hat above the ball; turns with her.
            let (w, h) = (1.02 * ball, 0.44 * ball);
            let top = c.y - r - 0.43 * h;
            self.hat(
                Affine::translate((c.x - w / 2.0, top))
                    * Affine::scale_non_uniform(w / 38.0, h / 25.0),
            );
        }
        self.ctx.set_transform(old);
        if v.zzz {
            let s = 0.2 * size;
            let (zx, zy) = (x + 0.75 * r, floor - size - v.lift as f64 + s);
            let mut p = BezPath::new();
            p.move_to((zx, zy - s));
            p.line_to((zx + s * 0.8, zy - s));
            p.line_to((zx, zy));
            p.line_to((zx + s * 0.8, zy));
            self.stroke(&p, tone.ink(0x99), (s / 6.0).max(1.0));
        }
        if let Some(pp) = v.hearts {
            let s = 0.14 * size;
            for i in 0..3 {
                let kk = 1.4 * pp as f64 - 0.2 * i as f64;
                if kk <= 0.0 || kk >= 1.0 {
                    continue;
                }
                let hx = x + (i as f64 - 1.0) * 0.75 * r;
                let hy = bottom - ball + 0.2 * ball - 0.45 * kk * size;
                let mut p = BezPath::new();
                p.move_to((hx, hy + 0.9 * s));
                p.curve_to(
                    (hx - 1.1 * s, hy + 0.2 * s),
                    (hx - 0.5 * s, hy - 0.6 * s),
                    (hx, hy),
                );
                p.curve_to(
                    (hx + 0.5 * s, hy - 0.6 * s),
                    (hx + 1.1 * s, hy + 0.2 * s),
                    (hx, hy + 0.9 * s),
                );
                let a = ((1.0 - kk) * 255.0) as u8;
                self.paint(&p, with_alpha(k::HEART, a));
            }
        }
    }

    /// DSN-021 cookie: a disc of radius 4.5 x left resting on its bottom at `(x, floor - height)`.
    pub fn cookie(&mut self, x: f64, floor: f64, height: f64, left: f64) {
        let rr = 4.5 * left.max(0.15);
        let c = Point::new(x, floor - height - rr);
        self.paint(&Circle::new(c, rr), k::COOKIE);
        for (dx, dy) in [(-0.4, -0.3), (0.35, -0.1), (-0.05, 0.4)] {
            self.paint(
                &Circle::new((c.x + dx * rr, c.y + dy * rr), 0.2 * rr),
                k::CHIP,
            );
        }
    }

    /// W11: a print and the snowball.
    pub fn print(&mut self, x: f64, floor: f64, y: f64, age: f64, tone: &Tone) {
        let a = (0.65 * (1.0 - age) * 255.0) as u8;
        let ice = with_alpha(tone.ice(), a);
        let (px, py) = (x, floor - y);
        self.paint(&Ellipse::new((px, py), (1.6, 1.2), 0.0), ice);
        for j in [-1.0, 0.0, 1.0f64] {
            self.paint(
                &Ellipse::new((px + 1.55 * j, py - 2.2 + 0.5 * j.abs()), (0.6, 0.7), 0.0),
                ice,
            );
        }
    }

    pub fn snowball(&mut self, x: f64, floor: f64, height: f64, tone: &Tone) {
        self.paint(&Circle::new((x, floor - height), 3.1), tone.ice());
    }

    /// W6: snow edge and lights of a surface `w` by `h` at `(x, y)`; `window` picks the two short strands.
    pub fn scene_still(&mut self, s: &SceneView, area: Rect, window: bool, tone: &Tone) {
        let (x, y, w, h) = (area.x0, area.y0, area.width(), area.height());
        if w <= 36.0 {
            return;
        }
        if s.edge {
            let to = Affine::translate((x, y + h)) * Affine::scale_non_uniform(w / 100.0, 1.0);
            self.paint(&(to * svg(EDGE)), tone.ink(0xB5));
        }
        if s.lights {
            let strands: Vec<(f64, f64, usize)> = if window {
                vec![(70.0, 40.0, 4), (w - 110.0, 40.0, 4)]
            } else {
                let len = w - 32.0;
                let loops = (len / 84.0).round().max(1.0) as usize;
                vec![(16.0, len, 6 * loops)]
            };
            let warm = tone.warm();
            let glow = k::pick(k::GLOW, tone.dark);
            for (sx, len, gaps) in strands {
                let g = if window { 4 } else { 6 };
                let at = |i: usize| {
                    let bx = x + sx + len * i as f64 / gaps as f64;
                    (bx, y + 7.0 + 3.0 * ((i % g) as f64 * PI / g as f64).sin())
                };
                for i in 0..gaps {
                    let (a, b) = (at(i), at(i + 1));
                    self.stroke(
                        &Line::new((a.0, a.1 - 2.5), (b.0, b.1 - 2.5)),
                        tone.ink(0x59),
                        1.0,
                    );
                }
                for i in 0..=gaps {
                    let (bx, by) = at(i);
                    self.paint(&Ellipse::new((bx, by), (4.5, 5.0), 0.0), glow);
                    let ry = if i % 2 == 0 { 1.8 } else { 2.2 };
                    self.paint(&Ellipse::new((bx, by), (1.6, ry), 0.0), warm);
                }
            }
        }
    }

    /// W6: the flakes of a surface, only those whose box touches `clip` (all when `None`).
    pub fn flakes(&mut self, f: &Flakes, area: Rect, clip: Option<Rect>, tone: &Tone) {
        let (x, y, w, h) = (area.x0, area.y0, area.width(), area.height());
        if w <= 36.0 {
            return;
        }
        for (i, fl) in f.all.iter().take(f.n as usize).enumerate() {
            let b = flake_box(f, i, w, h) + Vec2::new(x, y);
            if clip.is_some_and(|c| c.intersect(b).is_zero_area()) {
                continue;
            }
            let (cx, cy) = flake_at(f, i, w, h);
            let (cx, cy) = (x + cx, y + cy);
            let s = fl.size as f64;
            if i % 6 == 0 {
                let arm = 2.7 + 0.4 * s;
                let base = (fl.phase as f64 + fl.speed as f64 * f.t as f64 / 28.0) / 2.0;
                for kk in 0..3 {
                    let a = base + (kk as f64 * 60.0).to_radians();
                    let (dx, dy) = (arm * a.cos(), arm * a.sin());
                    self.stroke(
                        &Line::new((cx - dx, cy - dy), (cx + dx, cy + dy)),
                        tone.ink(0x69),
                        0.85,
                    );
                }
            } else {
                self.paint(
                    &Circle::new((cx, cy), s),
                    tone.ink(if s < 1.2 { 0x38 } else { 0x59 }),
                );
            }
        }
    }

    /// DSN-027: the village, 120 by 22, at `(x, y)`.
    pub fn village(&mut self, x: f64, y: f64, tone: &Tone) {
        self.paint(
            &Rect::new(x + 1.0, y + 19.0, x + 119.0, y + 20.0),
            tone.ink(0x38),
        );
        for (hx, w, hh) in [
            (4.0, 13.0, 7.0),
            (22.0, 16.0, 12.0),
            (42.0, 13.0, 9.0),
            (61.0, 16.0, 11.0),
            (83.0, 12.0, 7.0),
            (101.0, 14.0, 10.0),
        ] {
            let (l, top) = (x + hx, y + 19.0 - hh);
            self.paint(&Rect::new(l, top, l + w, y + 19.0), tone.ink(0x23));
            let ridge = (l + w / 2.0, top - 5.0);
            self.stroke(&Line::new((l - 2.0, top + 1.0), ridge), tone.ink(0x90), 1.0);
            self.stroke(
                &Line::new(ridge, (l + w + 2.0, top + 1.0)),
                tone.ink(0x90),
                1.0,
            );
            for at in [0.25, 0.6] {
                let wx = l + w * at;
                self.paint(&Rect::new(wx, top + 2.0, wx + 2.5, top + 5.0), tone.warm());
            }
        }
    }

    /// DSN-028: the eight stars of a surface `w` by `h`.
    pub fn sparkle(&mut self, s: Sparkle, x: f64, y: f64, w: f64, h: f64, tone: &Tone) {
        for i in 0..8 {
            let fromside = 16.0 + 4.0 * i as f64;
            let sx = if i % 2 == 0 {
                x + fromside
            } else {
                x + w - fromside
            };
            let sy = y + 17.0 + (h - 28.0) * ((3 * i % 8) as f64 / 8.0);
            let arm = match s {
                Sparkle::Still => 3.1,
                Sparkle::At(t) => 2.5 + 1.3 * (4.0 * t as f64 + 1.7 * i as f64).sin(),
            };
            let c = if i % 2 == 0 {
                tone.warm()
            } else {
                tone.ink(0x69)
            };
            self.stroke(&Line::new((sx - arm, sy), (sx + arm, sy)), c, 1.0);
            self.stroke(&Line::new((sx, sy - arm), (sx, sy + arm)), c, 1.0);
        }
    }

    /// DSN-028: the sleigh across a surface `w` wide.
    pub fn sleigh(&mut self, s: Sleigh, x: f64, y: f64, w: f64, tone: &Tone) {
        let p = match s {
            Sleigh::Still => 0.72,
            Sleigh::At(p) => p as f64,
        };
        let sx = match s {
            Sleigh::Still => x + 0.72 * w,
            Sleigh::At(_) => x - 40.0 + (w + 40.0) * p,
        };
        let sy = y + if matches!(s, Sleigh::Still) {
            2.0
        } else {
            2.0 + 4.0 * (PI * p).sin()
        };
        let to = Affine::translate((sx, sy));
        self.paint(&(to * svg(SLEIGH_BODY)), k::pick(k::CRANBERRY, tone.dark));
        self.stroke(&(to * svg(SLEIGH_RUNNER)), tone.warm(), 1.0);
        self.paint(
            &(to * RoundedRect::new(9.0, 4.0, 16.0, 11.0, 1.0).to_path(0.05)),
            k::pick(k::EVERGREEN, tone.dark),
        );
        self.paint(
            &(to * RoundedRect::new(17.0, 6.0, 23.0, 12.0, 1.0).to_path(0.05)),
            tone.warm(),
        );
        self.stroke(
            &(to * Line::new((-2.5, 10.0), (2.5, 10.0)).to_path(0.05)),
            tone.warm(),
            1.0,
        );
        self.stroke(
            &(to * Line::new((0.0, 7.5), (0.0, 12.5)).to_path(0.05)),
            tone.warm(),
            1.0,
        );
    }

    /// DSN-029: the candle, 14 by 16, at `(x, y)`.
    pub fn candle(&mut self, x: f64, y: f64, tone: &Tone) {
        let to = Affine::translate((x, y));
        self.paint(
            &(to * Ellipse::new((7.0, 6.0), (6.0, 5.0), 0.0).to_path(0.05)),
            k::pick(k::GLOW, tone.dark),
        );
        self.paint(&(to * svg(FLAME)), tone.warm());
        self.paint(
            &(to * RoundedRect::new(4.5, 9.0, 9.5, 15.0, 1.0).to_path(0.05)),
            tone.ice(),
        );
    }

    /// DSN-029: a Beam transfer bar as the ribbon, `v` of `r` filled.
    pub fn ribbon(&mut self, r: Rect, v: f64, tone: &Tone) {
        let c = if tone.dark {
            k::RIBBON_DARK
        } else {
            k::RIBBON_LIGHT
        };
        let fill = Rect::new(r.x0, r.y0, r.x0 + r.width() * v.clamp(0.0, 1.0), r.y1);
        let g = Gradient::new_linear((r.x0, r.y0), (r.x0, r.y1))
            .with_stops(&stops(&c, &[0.0, 0.55, 1.0])[..]);
        self.ctx.set_paint(g);
        self.ctx
            .fill_path(&RoundedRect::from_rect(fill, r.height() / 2.0).to_path(0.05));
    }

    /// DSN-029: the frost line on the seek bar `r`.
    pub fn frost(&mut self, r: Rect, tone: &Tone) {
        self.paint(
            &Rect::new(r.x0 + 3.0, r.y0, r.x1 - 3.0, r.y0 + 1.0),
            tone.ink(0x87),
        );
    }
}

/// W6: the middle of flake `i` on a surface `w` by `h`.
pub fn flake_at(f: &Flakes, i: usize, w: f64, h: f64) -> (f64, f64) {
    let fl = f.all[i];
    let (t, n) = (f.t as f64, f.n as f64);
    let sway = (fl.phase as f64 + fl.speed as f64 * t / 28.0).sin() * (3.0 + 3.0 * fl.size as f64);
    let left = 18.0 + fl.x as f64 * 44.0 / n * (w - 36.0) + sway;
    let top = (fl.y as f64 + fl.speed as f64 * t / (h + 8.0)).fract() * (h + 8.0) - 4.0;
    (left, top)
}

/// The box a flake covers, with a pixel of antialiasing round it.
pub fn flake_box(f: &Flakes, i: usize, w: f64, h: f64) -> Rect {
    let (x, y) = flake_at(f, i, w, h);
    let s = f.all[i].size as f64;
    let reach = if i.is_multiple_of(6) {
        2.7 + 0.4 * s + 0.5
    } else {
        s
    } + 1.0;
    Rect::new(
        (x - reach).floor(),
        (y - reach).floor(),
        (x + reach).ceil(),
        (y + reach).ceil(),
    )
}

/// W12: the boxes a frame from `before` to `now` must redraw: each drawn flake's old and new box.
pub fn snow_damage(before: &Flakes, now: &Flakes, w: f64, h: f64) -> Vec<Rect> {
    let n = before.n.max(now.n) as usize;
    (0..n)
        .flat_map(|i| [flake_box(before, i, w, h), flake_box(now, i, w, h)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_view::decor::{Flake, SceneView, Text, VerityView};
    use holm_view::design::fixed;

    fn flakes(t: f32) -> Flakes {
        // Fixed test flakes in the ranges of W6.
        let all = std::array::from_fn(|i| Flake {
            x: (i as f32 + 0.5) / 44.0,
            y: (i * 7 % 44) as f32 / 44.0,
            speed: 14.0 + (i % 20) as f32,
            phase: i as f32 * 0.7,
            size: 0.7 + (i % 5) as f32 * 0.28,
        });
        Flakes { all, n: 44, t }
    }

    fn dark() -> Tone {
        Tone {
            ink: fixed::WHITE,
            dark: true,
            instrument: false,
        }
    }

    fn verity(eyes: Eyes, mouth: Mouth) -> VerityView {
        VerityView {
            closed: false,
            x: 0.0,
            lift: 0.0,
            angle: 0.0,
            squash: 0.0,
            gaze: 0.0,
            eyes,
            mouth,
            zzz: false,
            hearts: None,
            hat: false,
            hint: Text::plain(""),
        }
    }

    fn save(name: &str, p: vello_cpu::Pixmap) {
        let png = p.into_png().expect("png");
        assert!(png.starts_with(b"\x89PNG"));
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            std::fs::write(std::path::Path::new(&dir).join(name), png).unwrap();
        }
    }

    /// W12 and the prototype's step 4: a snow frame redraws only small boxes, under 6 % of a 560 by 200 notch.
    #[test]
    fn snow_redraws_boxes_only() {
        let (w, h) = (560.0, 200.0);
        let (a, b) = (flakes(10.0), flakes(10.033));
        let boxes = snow_damage(&a, &b, w, h);
        assert_eq!(boxes.len(), 88);
        let area: f64 = boxes.iter().map(|r| r.area()).sum();
        assert!(area < 0.06 * w * h, "{area}");
        for (i, r) in boxes.iter().enumerate() {
            assert!(r.width() <= 12.0 && r.height() <= 12.0, "box {i} {r:?}");
        }
        // A frame drawn into one box equals the full picture there.
        let tone = dark();
        let full = {
            let mut c = Canvas::new(560, 200, 1.0, 0);
            c.flakes(&b, Rect::new(0.0, 0.0, w, h), None, &tone);
            c.finish()
        };
        let r = boxes[1];
        let part = {
            let mut c = Canvas::new(560, 200, 1.0, 0);
            c.flakes(&b, Rect::new(0.0, 0.0, w, h), Some(r), &tone);
            c.finish()
        };
        for y in r.y0.max(0.0) as u16..(r.y1.min(h) as u16) {
            for x in r.x0.max(0.0) as u16..(r.x1.min(w) as u16) {
                assert_eq!(full.sample(x, y), part.sample(x, y));
            }
        }
        // A surface 36 px wide or less shows nothing.
        let mut c = Canvas::new(40, 40, 1.0, 0);
        c.flakes(&a, Rect::new(0.0, 0.0, 36.0, 40.0), None, &tone);
        let p = c.finish();
        assert!((0..40).all(|y| (0..40).all(|x| p.sample(x, y).r == 0)));
    }

    /// DSN-018 pixels: the ball's middle is yellow, an open eye dark.
    #[test]
    fn verity_pixels() {
        let mut c = Canvas::new(40, 40, 1.0, 0);
        c.verity(&verity(Eyes::Open, Mouth::Smile), 20.0, 36.0, 30.0, &dark());
        let p = c.finish();
        let r = 30.0 * 0.82 / 2.0;
        let mid = p.sample(20, (36.0 - r) as u16 + 3);
        assert!(mid.r > 0xD0 && mid.g > 0xB0 && mid.b < 0x80, "{mid:?}");
        let eye = p.sample((20.0 + 0.24 * r) as u16, (36.0 - r - 0.2 * r) as u16);
        assert!(eye.r < 0x40, "{eye:?}");
    }

    /// Self-test pictures of this package (written when `HOLM_UI_PICTURES` names a folder).
    #[test]
    fn selftest_pictures() {
        let tone = dark();
        // Verity's faces and states.
        let faces = [
            verity(Eyes::Open, Mouth::Smile),
            VerityView {
                gaze: 1.0,
                ..verity(Eyes::Open, Mouth::Smile)
            },
            VerityView {
                zzz: true,
                ..verity(Eyes::Shut, Mouth::Smile)
            },
            verity(Eyes::Open, Mouth::Pout),
            verity(Eyes::Round, Mouth::Oh),
            VerityView {
                hearts: Some(0.4),
                ..verity(Eyes::Happy, Mouth::OpenSmile)
            },
            verity(Eyes::Shut, Mouth::Yawn(0.5)),
            verity(Eyes::Open, Mouth::Chew(1.0)),
            VerityView {
                hat: true,
                ..verity(Eyes::Open, Mouth::Smile)
            },
            VerityView {
                hat: true,
                angle: 90.0,
                lift: 8.0,
                ..verity(Eyes::Open, Mouth::Smile)
            },
            VerityView {
                squash: 0.2,
                ..verity(Eyes::Open, Mouth::Smile)
            },
            VerityView {
                hat: true,
                ..verity(Eyes::Open, Mouth::Smile)
            },
        ];
        let mut c = Canvas::new(12 * 44, 64, 2.0, 0x1C1C1E);
        for (i, v) in faces.iter().enumerate() {
            let size = if i == 11 { 16.0 } else { 30.0 };
            c.verity(v, 22.0 + 44.0 * i as f64, 56.0, size, &tone);
        }
        c.cookie(22.0 + 44.0 * 7.0 + 14.0, 56.0, 0.0, 0.6);
        save("verity-faces.png", c.finish());

        // The open notch in December: snow, edge, lights, village, sparkle, sleigh, Verity with a hat, prints.
        let (w, h) = (560.0, 200.0);
        let mut c = Canvas::new(560, 200, 2.0, 0x000000);
        let s = SceneView {
            flakes: Some(flakes(12.0)),
            edge: true,
            lights: true,
        };
        c.flakes(
            s.flakes.as_ref().unwrap(),
            Rect::new(0.0, 0.0, w, h),
            None,
            &tone,
        );
        c.scene_still(&s, Rect::new(0.0, 0.0, w, h), false, &tone);
        c.sleigh(Sleigh::At(0.4), 0.0, 0.0, w, &tone);
        c.sparkle(Sparkle::At(3.0), 0.0, 0.0, w, h, &tone);
        c.village(220.0, 92.0, &tone);
        for (i, x) in [380.0, 388.0, 396.0].iter().enumerate() {
            c.print(
                *x,
                170.0,
                if i % 2 == 0 { 5.0 } else { 2.0 },
                0.2 * i as f64,
                &tone,
            );
        }
        c.verity(
            &VerityView {
                hat: true,
                ..verity(Eyes::Open, Mouth::Smile)
            },
            420.0,
            170.0,
            30.0,
            &tone,
        );
        c.snowball(450.0, 170.0, 22.0, &tone);
        c.candle(40.0, 120.0, &tone);
        c.ribbon(Rect::new(70.0, 126.0, 190.0, 130.0), 0.6, &tone);
        c.frost(Rect::new(70.0, 140.0, 190.0, 144.0), &tone);
        save("winter-notch.png", c.finish());

        // A light design.
        let light = Tone {
            ink: fixed::NEAR_BLACK,
            dark: false,
            instrument: false,
        };
        let mut c = Canvas::new(560, 120, 2.0, 0xFBF8F2);
        let s = SceneView {
            flakes: Some(flakes(3.0)),
            edge: true,
            lights: true,
        };
        c.flakes(
            s.flakes.as_ref().unwrap(),
            Rect::new(0.0, 0.0, 560.0, 120.0),
            None,
            &light,
        );
        c.scene_still(&s, Rect::new(0.0, 0.0, 560.0, 120.0), true, &light);
        c.village(220.0, 50.0, &light);
        c.logo_hat(20.0, 80.0);
        save("winter-window-light.png", c.finish());

        // HUB-014: the Winter page in December, one switch off; text as stand-in bars (3.3, 3.4).
        let p = crate::paint::Palette {
            surface: 0x1C1C1E,
            ink: 0xFFFFFF,
            accent: 0x0A84FF,
        };
        let mut c = Canvas::new(420, 40 + 16 * 36, 2.0, p.surface);
        c.paint(&Rect::new(16.0, 10.0, 80.0, 18.0), tone.ink(0xFF));
        c.paint(&Rect::new(16.0, 22.0, 240.0, 27.0), tone.ink(0x99));
        c.paint(&Rect::new(16.0, 31.0, 200.0, 36.0), tone.ink(0x99));
        for (i, row) in holm_view::decor::WINTER_ROWS.iter().enumerate() {
            let y = 44.0 + 36.0 * i as f64;
            c.paint(&RoundedRect::new(16.0, y, 46.0, y + 30.0, 7.0), 0xFF26_6880);
            c.paint(
                &Rect::new(56.0, y + 6.0, 56.0 + 6.0 * row.0.len() as f64, y + 12.0),
                tone.ink(0xFF),
            );
            c.paint(
                &Rect::new(
                    56.0,
                    y + 18.0,
                    56.0 + 3.0 * row.1.len() as f64 * 0.8,
                    y + 22.0,
                ),
                tone.ink(0x80),
            );
            c.classic_switch(364.0, y + 3.0, if i == 3 { 0.0 } else { 1.0 }, &p);
        }
        save("winter-page.png", c.finish());
    }
}

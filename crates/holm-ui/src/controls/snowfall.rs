//! Seasonal winter decorations drawn behind the controls on the notch or Settings window
//! (`Holm.App/Controls/Snowfall.cs`).

use std::f64::consts::{PI, TAU};
use std::sync::{Arc, Mutex};

use holm_core::winter::Winter;
use taffy::AvailableSpace;

use crate::controls::usage_ring::svg_path_to_vector_path;
use crate::controls::winter_art::WinterArt;
use crate::display_list::{
    Affine2D, Brush, ClipShape, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect,
    VectorPath,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;
use crate::theme::Look;

/// Configuration of active seasonal elements in [`Snowfall`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WinterScene {
    pub flakes: usize,
    pub animate: bool,
    pub snow_trim: bool,
    pub lights: bool,
    pub sleigh: bool,
    pub sparkle: bool,
}

impl WinterScene {
    pub const fn is_visible(self) -> bool {
        self.flakes > 0 || self.snow_trim || self.lights || self.sleigh || self.sparkle
    }

    pub const fn is_moving(self) -> bool {
        self.animate && (self.flakes > 0 || self.sleigh || self.sparkle)
    }
}

#[derive(Clone, Copy, Debug)]
struct Flake {
    x: f64,
    y: f64,
    speed: f64,
    phase: f64,
    radius: f64,
}

struct SnowfallInner {
    flakes: Vec<Flake>,
    scene: WinterScene,
    corner_radius: f32,
    light_inset: f32,
    full_width_lights: bool,
    sleigh_age: f64,
    sparkle_age: f64,
    last_frame_s: Option<f64>,
    small_flake: Color32,
    near_flake: Color32,
    snow_edge: Color32,
    crystal: Color32,
    warm: Color32,
    glow: Color32,
    cranberry: Color32,
    evergreen: Color32,
}

fn next_rand(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    (x as f64) / (u64::MAX as f64)
}

/// Seasonal snowfall, snow trim, string lights, Christmas Eve sleigh, and New Year sparkle.
#[derive(Clone)]
pub struct Snowfall {
    inner: Arc<Mutex<SnowfallInner>>,
}

impl Snowfall {
    pub const EDGE_PADDING: f32 = 18.0;
    pub const VERTICAL_PADDING: f32 = 4.0;
    pub const FRAME_INTERVAL_S: f64 = 0.033;

    const SNOW_TRIM_SVG: &'static str =
        "M0,0 L0,-3 C5,-3 7,-5 12,-4 C16,-3 18,-2 22,-3 C28,-5 32,-5 38,-3 \
         C44,-1 47,-2 52,-3 C58,-5 61,-4 67,-3 C73,-2 75,-5 81,-5 C86,-5 89,-2 93,-3 \
         C96,-4 98,-4 100,-3 L100,0Z";
    const SLEIGH_BODY_SVG: &'static str =
        "M4,7 C7,10 16,12 24,11 L27,5 L31,5 L29,13 C28,16 25,16 20,16 L10,16 C6,16 4,13 4,7Z";
    const SLEIGH_RUNNER_SVG: &'static str =
        "M5,17 C5,20 8,21 12,21 L29,21 C32,21 34,19 34,17 M12,16 L12,21 M24,16 L24,21";

    pub fn new(look: &Look) -> Self {
        Self::with_seed(look, 0x5EED_C0DE_2026_1224)
    }

    pub fn with_seed(look: &Look, seed: u64) -> Self {
        let mut rng = seed.max(1);
        let mut flakes = Vec::with_capacity(Winter::MAX_FLAKES);
        for i in 0..Winter::MAX_FLAKES {
            flakes.push(Flake {
                x: (i as f64 + next_rand(&mut rng)) / Winter::MAX_FLAKES as f64,
                y: next_rand(&mut rng),
                speed: 14.0 + 19.0 * next_rand(&mut rng),
                phase: next_rand(&mut rng) * TAU,
                radius: 0.7 + 1.15 * next_rand(&mut rng),
            });
        }
        Self {
            inner: Arc::new(Mutex::new(SnowfallInner {
                flakes,
                scene: WinterScene::default(),
                corner_radius: 0.0,
                light_inset: 16.0,
                full_width_lights: false,
                sleigh_age: 0.0,
                sparkle_age: 0.0,
                last_frame_s: None,
                small_flake: look.ink_a(0x38),
                near_flake: look.ink_a(0x59),
                snow_edge: look.ink_a(0xB5),
                crystal: look.ink_a(0x69),
                warm: WinterArt::warm(look),
                glow: WinterArt::glow(look),
                cranberry: WinterArt::cranberry(look),
                evergreen: WinterArt::evergreen(look),
            })),
        }
    }

    pub fn with_corner_radius(self, corner_radius: f32) -> Self {
        self.set_corner_radius(corner_radius);
        self
    }

    pub fn with_light_inset(self, light_inset: f32) -> Self {
        self.set_light_inset(light_inset);
        self
    }

    pub fn with_full_width_lights(self, full_width_lights: bool) -> Self {
        self.set_full_width_lights(full_width_lights);
        self
    }

    pub fn set_corner_radius(&self, corner_radius: f32) {
        if corner_radius.is_finite() && corner_radius >= 0.0 {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .corner_radius = corner_radius;
        }
    }

    pub fn set_light_inset(&self, light_inset: f32) {
        if light_inset.is_finite() && light_inset >= 0.0 {
            self.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .light_inset = light_inset;
        }
    }

    pub fn set_full_width_lights(&self, full_width_lights: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .full_width_lights = full_width_lights;
    }

    pub fn scene(&self) -> WinterScene {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).scene
    }

    pub fn is_visible(&self) -> bool {
        self.scene().is_visible()
    }

    pub fn is_moving(&self) -> bool {
        self.scene().is_moving()
    }

    pub fn set_scene(&self, scene: WinterScene) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.scene == scene {
            return;
        }
        if !scene.sleigh || !g.scene.sleigh {
            g.sleigh_age = 0.0;
        }
        if !scene.sparkle || !g.scene.sparkle {
            g.sparkle_age = 0.0;
        }
        if !scene.is_moving() {
            g.last_frame_s = None;
        }
        g.scene = scene;
    }

    /// Advances snowfall, sleigh, and sparkle state by `elapsed_s` seconds.
    pub fn advance(&self, elapsed_s: f64, bounds_height: f32) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.scene.is_moving() {
            return false;
        }
        if !elapsed_s.is_finite() || elapsed_s <= 0.0 {
            return true;
        }
        let seconds = elapsed_s.min(0.1);
        let height = if bounds_height.is_finite() && bounds_height > 0.0 {
            bounds_height as f64
        } else {
            100.0
        };
        let travel = (height + 2.0 * Self::VERTICAL_PADDING as f64).max(1.0);
        let count = g.scene.flakes.min(g.flakes.len());
        for flake in &mut g.flakes[..count] {
            flake.y = (flake.y + flake.speed * seconds / travel) % 1.0;
            flake.phase = (flake.phase + flake.speed * seconds / 28.0) % TAU;
        }
        if g.scene.sleigh {
            g.sleigh_age += elapsed_s;
        }
        if g.scene.sparkle {
            g.sparkle_age += elapsed_s;
        }
        true
    }

    /// Steps using an absolute timestamp `now_s`.
    pub fn step(&self, now_s: f64, bounds_height: f32) -> bool {
        let elapsed = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.scene.is_moving() {
                g.last_frame_s = None;
                return false;
            }
            if !now_s.is_finite() {
                return true;
            }
            let prev = g.last_frame_s.replace(now_s);
            prev.map(|p| (now_s - p).max(0.0)).unwrap_or(0.0)
        };
        self.advance(elapsed, bounds_height)
    }

    pub fn snow_trim_path() -> VectorPath {
        svg_path_to_vector_path(Self::SNOW_TRIM_SVG)
    }

    pub fn sleigh_body_path() -> VectorPath {
        svg_path_to_vector_path(Self::SLEIGH_BODY_SVG)
    }

    pub fn sleigh_runner_path() -> VectorPath {
        svg_path_to_vector_path(Self::SLEIGH_RUNNER_SVG)
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.scene.is_visible() {
            return;
        }
        let width = bounds.width;
        let height = bounds.height;
        if !width.is_finite()
            || !height.is_finite()
            || width <= 2.0 * Self::EDGE_PADDING
            || height <= 0.0
        {
            return;
        }

        list.push(DisplayCommand::PushClip(ClipShape::RoundedRect {
            rect: bounds,
            radii: [g.corner_radius; 4],
        }));
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y),
        });

        if g.scene.snow_trim {
            list.push(DisplayCommand::PushLayer {
                opacity: 1.0,
                transform: Affine2D::translate(0.0, height) * Affine2D::scale(width / 100.0, 1.0),
            });
            list.push(DisplayCommand::FillPath {
                path: Self::snow_trim_path(),
                brush: Brush::Solid(g.snow_edge),
                even_odd: false,
            });
            list.push(DisplayCommand::PopLayer);
        }

        draw_flakes(&g, width, height, list);
        if g.scene.lights {
            draw_lights(&g, width, list);
        }
        if g.scene.sleigh {
            draw_sleigh(&g, width, list);
        }
        if g.scene.sparkle {
            draw_sparkle(&g, width, height, list);
        }

        list.push(DisplayCommand::PopLayer);
        list.push(DisplayCommand::PopClip);
    }
}

fn draw_flakes(g: &SnowfallInner, width: f32, height: f32, list: &mut DisplayList) {
    let flake_count = g.scene.flakes.min(g.flakes.len());
    if flake_count == 0 {
        return;
    }
    let total_flakes = g.flakes.len() as f64;
    let active_flakes = flake_count as f64;
    let travel = height as f64 + 2.0 * Snowfall::VERTICAL_PADDING as f64;
    let inner_w = (width - 2.0 * Snowfall::EDGE_PADDING) as f64;

    for (i, flake) in g.flakes[..flake_count].iter().enumerate() {
        let x = Snowfall::EDGE_PADDING as f64
            + flake.x * total_flakes / active_flakes * inner_w
            + flake.phase.sin() * (3.0 + flake.radius * 3.0);
        let y = flake.y * travel - Snowfall::VERTICAL_PADDING as f64;
        let cx = x as f32;
        let cy = y as f32;

        if i % 6 != 0 {
            let color = if flake.radius < 1.2 {
                g.small_flake
            } else {
                g.near_flake
            };
            list.push(DisplayCommand::FillEllipse {
                center: [cx, cy],
                rx: flake.radius as f32,
                ry: flake.radius as f32,
                brush: Brush::Solid(color),
            });
            continue;
        }

        let r = (2.7 + flake.radius * 0.4) as f32;
        for spoke in 0..3 {
            let angle = flake.phase * 0.5 + (spoke as f64) * PI / 3.0;
            let dx = (angle.cos() as f32) * r;
            let dy = (angle.sin() as f32) * r;
            list.push(DisplayCommand::DrawLine {
                p0: [cx - dx, cy - dy],
                p1: [cx + dx, cy + dy],
                brush: Brush::Solid(g.crystal),
                width: 0.85,
                cap: LineCap::Round,
            });
        }
    }
}

fn draw_lights(g: &SnowfallInner, width: f32, list: &mut DisplayList) {
    if g.full_width_lights {
        let span = width - 2.0 * g.light_inset;
        let loops = (span / 84.0).round().max(1.0) as usize;
        draw_light_strand(g, g.light_inset, width - g.light_inset, loops, 6, list);
        return;
    }

    draw_light_strand(g, g.light_inset, g.light_inset + 40.0, 1, 4, list);
    draw_light_strand(g, width - g.light_inset, width - g.light_inset - 40.0, 1, 4, list);
}

fn draw_light_strand(
    g: &SnowfallInner,
    start: f32,
    end: f32,
    loops: usize,
    gaps_per_loop: usize,
    list: &mut DisplayList,
) {
    let gaps = loops * gaps_per_loop;
    if gaps == 0 {
        return;
    }
    let spacing = (end - start) / gaps as f32;
    let cord_dy = 2.5_f32;
    let mut prev_cord = [start, 7.0 - cord_dy];

    for i in 0..=gaps {
        let sag = 3.0 * (((i % gaps_per_loop) as f32) * std::f32::consts::PI / gaps_per_loop as f32).sin();
        let bx = start + (i as f32) * spacing;
        let by = 7.0 + sag;
        let cord = [bx, by - cord_dy];
        if i > 0 {
            list.push(DisplayCommand::DrawLine {
                p0: prev_cord,
                p1: cord,
                brush: Brush::Solid(g.warm),
                width: 1.0,
                cap: LineCap::Round,
            });
        }
        list.push(DisplayCommand::FillEllipse {
            center: [bx, by],
            rx: 4.5,
            ry: 5.0,
            brush: Brush::Solid(g.glow),
        });
        list.push(DisplayCommand::FillEllipse {
            center: [bx, by],
            rx: 1.6,
            ry: 1.8 + (i % 2) as f32 * 0.4,
            brush: Brush::Solid(g.warm),
        });
        prev_cord = cord;
    }
}

fn draw_sleigh(g: &SnowfallInner, width: f32, list: &mut DisplayList) {
    let t = (g.sleigh_age / 6.0).clamp(0.0, 1.0);
    let x = if g.scene.animate {
        -40.0 + (t as f32) * (width + 40.0)
    } else {
        width * 0.72
    };
    let y = 2.0 + 4.0 * ((t * PI).sin() as f32);

    list.push(DisplayCommand::PushLayer {
        opacity: 1.0,
        transform: Affine2D::translate(x, y),
    });
    list.push(DisplayCommand::FillPath {
        path: Snowfall::sleigh_body_path(),
        brush: Brush::Solid(g.cranberry),
        even_odd: false,
    });
    list.push(DisplayCommand::StrokePath {
        path: Snowfall::sleigh_runner_path(),
        brush: Brush::Solid(g.warm),
        width: 1.0,
        cap: LineCap::Round,
        join: LineJoin::Miter,
        glow: None,
    });
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(9.0, 4.0, 7.0, 7.0),
        radii: [1.0; 4],
        brush: Brush::Solid(g.evergreen),
        shadow: None,
    });
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(17.0, 6.0, 6.0, 6.0),
        radii: [1.0; 4],
        brush: Brush::Solid(g.warm),
        shadow: None,
    });
    draw_star([0.0, 10.0], 2.5, g.warm, list);
    list.push(DisplayCommand::PopLayer);
}

fn draw_sparkle(g: &SnowfallInner, width: f32, height: f32, list: &mut DisplayList) {
    for i in 0..8 {
        let radius = if g.scene.animate {
            2.5 + 1.3 * ((g.sparkle_age * 4.0 + (i as f64) * 1.7).sin() as f32)
        } else {
            3.1
        };
        let x = if i % 2 == 0 {
            16.0 + (i as f32) * 4.0
        } else {
            width - 16.0 - (i as f32) * 4.0
        };
        let y = 17.0 + (height - 28.0) * (((i * 3) % 8) as f32 / 8.0);
        let color = if i % 2 == 0 { g.warm } else { g.crystal };
        draw_star([x, y], radius, color, list);
    }
}

fn draw_star(center: [f32; 2], radius: f32, color: Color32, list: &mut DisplayList) {
    list.push(DisplayCommand::DrawLine {
        p0: [center[0] - radius, center[1]],
        p1: [center[0] + radius, center[1]],
        brush: Brush::Solid(color),
        width: 1.0,
        cap: LineCap::Round,
    });
    list.push(DisplayCommand::DrawLine {
        p0: [center[0], center[1] - radius],
        p1: [center[0], center[1] + radius],
        brush: Brush::Solid(color),
        width: 1.0,
        cap: LineCap::Round,
    });
}

impl CustomControl for Snowfall {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => w,
                _ => 0.0,
            }),
            height: known.height.unwrap_or(match available.height {
                AvailableSpace::Definite(h) => h,
                _ => 0.0,
            }),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        Snowfall::paint(self, bounds, list);
    }

    fn needs_frames(&self) -> bool {
        self.is_moving()
    }

    /// 30 fps like the C# `DispatcherTimer`: snow needs no more, and each frame repaints
    /// the whole hub on the CPU.
    fn frame_interval_s(&self) -> f64 {
        Self::FRAME_INTERVAL_S
    }
}

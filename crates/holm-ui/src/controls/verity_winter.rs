//! Verity's seasonal paw prints and snowball toss overlay (`Holm.App/Controls/VerityWinter.cs`).

use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

use taffy::AvailableSpace;

use crate::controls::winter_art::WinterArt;
use crate::display_list::{Affine2D, Brush, Color32, DisplayCommand, DisplayList, Rect};
use crate::scene::CustomControl;
use crate::text::TextEngine;
use crate::theme::Look;

struct VerityWinterInner {
    prints: Vec<([f32; 2], f64)>,
    last_print: Option<f64>,
    throw_start: [f32; 2],
    throw_direction: f64,
    ball_age: f64,
    ice: Color32,
    glow: Color32,
}

/// Draws fading icy paw prints behind Verity and an animated tossed snowball (`VerityWinter.cs`).
#[derive(Clone)]
pub struct VerityWinter {
    inner: Arc<Mutex<VerityWinterInner>>,
}

impl VerityWinter {
    const PRINT_LIFETIME_S: f64 = 1.6;
    const BALL_FLIGHT_S: f64 = 0.75;
    const MAX_PRINTS: usize = 6;

    pub fn new(look: &Look) -> Self {
        Self::with_colors(WinterArt::ice(look), WinterArt::glow(look))
    }

    pub fn from_dark(is_dark: bool) -> Self {
        Self::with_colors(
            WinterArt::ice_for_dark(is_dark),
            WinterArt::glow_for_dark(is_dark),
        )
    }

    pub fn with_colors(ice: Color32, glow: Color32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VerityWinterInner {
                prints: Vec::with_capacity(Self::MAX_PRINTS),
                last_print: None,
                throw_start: [0.0, 0.0],
                throw_direction: 1.0,
                ball_age: 1.0,
                ice,
                glow,
            })),
        }
    }

    pub fn set_colors(&self, ice: Color32, glow: Color32) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.ice = ice;
        g.glow = glow;
    }

    pub fn toss(&self, x: f64, y: f64, width: f64) {
        if !x.is_finite() || !y.is_finite() || !width.is_finite() {
            return;
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.throw_start = [x as f32, y as f32];
        g.throw_direction = if x < width * 0.5 { 1.0 } else { -1.0 };
        g.ball_age = 0.0;
    }

    /// Advances paw prints and snowball flight; returns `true` when repaint is needed.
    pub fn advance(
        &self,
        seconds: f64,
        x: f64,
        floor: f64,
        grounded: bool,
        prints: bool,
        snowball: bool,
    ) -> bool {
        let dt = if seconds.is_finite() && seconds > 0.0 {
            seconds
        } else {
            0.0
        };
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut repaint = !g.prints.is_empty() || g.ball_age < 1.0;

        if !snowball {
            g.ball_age = 1.0;
        } else {
            g.ball_age += dt;
        }

        if !prints {
            g.prints.clear();
            g.last_print = None;
        } else {
            let mut i = g.prints.len();
            while i > 0 {
                i -= 1;
                let age = g.prints[i].1 + dt;
                if age >= Self::PRINT_LIFETIME_S {
                    g.prints.remove(i);
                } else {
                    g.prints[i].1 = age;
                }
            }

            if grounded && x.is_finite() && floor.is_finite() {
                if let Some(last) = g.last_print {
                    if (x - last).abs() >= 8.0 {
                        if g.prints.len() == Self::MAX_PRINTS {
                            g.prints.remove(0);
                        }
                        let py = floor - 2.0 - ((g.prints.len() % 2) * 3) as f64;
                        g.prints.push(([last as f32, py as f32], 0.0));
                        repaint = true;
                        g.last_print = Some(x);
                    }
                } else {
                    g.last_print = Some(x);
                }
            }
        }

        repaint
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.prints.clear();
        g.last_print = None;
        g.ball_age = 1.0;
    }

    pub fn print_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .prints
            .len()
    }

    pub fn is_ball_active(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ball_age
            < Self::BALL_FLIGHT_S
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.prints.is_empty() && g.ball_age >= Self::BALL_FLIGHT_S {
            return;
        }

        for &(at, age) in &g.prints {
            let opacity = ((1.0 - age / Self::PRINT_LIFETIME_S) * 0.65).clamp(0.0, 1.0) as f32;
            if opacity <= 0.001 {
                continue;
            }
            let px = bounds.x + at[0];
            let py = bounds.y + at[1];
            list.push(DisplayCommand::PushLayer {
                opacity,
                transform: Affine2D::IDENTITY,
            });
            list.push(DisplayCommand::FillEllipse {
                center: [px, py],
                rx: 1.6,
                ry: 1.2,
                brush: Brush::Solid(g.ice),
            });
            for toe in -1..=1_i32 {
                let tx = px + (toe as f32) * 1.55;
                let ty = py - 2.2 + (toe.abs() as f32) * 0.5;
                list.push(DisplayCommand::FillEllipse {
                    center: [tx, ty],
                    rx: 0.6,
                    ry: 0.7,
                    brush: Brush::Solid(g.ice),
                });
            }
            list.push(DisplayCommand::PopLayer);
        }

        if g.ball_age < Self::BALL_FLIGHT_S {
            let t = (g.ball_age / Self::BALL_FLIGHT_S).clamp(0.0, 1.0);
            let span = (bounds.width as f64 * 0.5).min(64.0);
            let bx = bounds.x + g.throw_start[0] + (t * g.throw_direction * span) as f32;
            let by =
                bounds.y + g.throw_start[1] + (-(t * PI).sin() * 17.0 + t * 12.0) as f32;
            list.push(DisplayCommand::FillEllipse {
                center: [bx, by],
                rx: 3.1,
                ry: 3.1,
                brush: Brush::Solid(g.ice),
            });
            list.push(DisplayCommand::FillEllipse {
                center: [bx - 0.7, by - 0.8],
                rx: 1.0,
                ry: 1.0,
                brush: Brush::Solid(g.glow),
            });
        }
    }
}

impl CustomControl for VerityWinter {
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
        VerityWinter::paint(self, bounds, list);
    }

    fn needs_frames(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        !g.prints.is_empty() || g.ball_age < Self::BALL_FLIGHT_S
    }
}

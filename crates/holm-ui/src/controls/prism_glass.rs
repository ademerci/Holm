//! `PrismGlass`: optical 4-layer rim over the live notch spring outline (with
//! pointer-tracking light) or 3-layer rounded surface rim, plus `notch_surface`,
//! `floating_surface`, and `draw_lens` (`Holm.App/Controls/PrismGlass.cs`).

use std::sync::{Arc, Mutex};

use holm_core::design::{Design, Designs};
use taffy::AvailableSpace;

use crate::display_list::{
    BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GradientStop, LineCap,
    LineJoin, Rect, VectorPath,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;

#[derive(Clone, Debug, Default)]
struct PrismGlassInner {
    corners: f32,
    outline: Option<(VectorPath, f32)>,
    light_center: Option<f32>,
}

/// Optical rim overlay and lens helper for the `liquid` ("Prism Glass") design.
#[derive(Clone, Debug, Default)]
pub struct PrismGlass {
    inner: Arc<Mutex<PrismGlassInner>>,
}

impl PrismGlass {
    pub const DESIGN_ID: &'static str = "liquid";

    pub fn new(corners: f32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(PrismGlassInner {
                corners,
                outline: None,
                light_center: None,
            })),
        }
    }

    pub fn apply_outline(&self, outline: VectorPath, height: f32) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.outline = Some((outline, height));
    }

    pub fn clear_outline(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.outline = None;
    }

    pub fn aim_light(&self, x: f32, bounds_width: f32) {
        if bounds_width <= 0.0 {
            return;
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.light_center = Some((x / bounds_width).clamp(0.0, 1.0));
    }

    pub fn clear_light(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.light_center = None;
    }

    pub fn light_center(&self) -> Option<f32> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .light_center
    }

    pub fn inner_shade_brush() -> Brush {
        diagonal(&[
            (0x2250_5C70, 0.0),
            (0x0250_5C70, 0.27),
            (0x0050_5C70, 0.64),
            (0x3650_5C70, 1.0),
        ])
    }

    pub fn dispersion_brush() -> Brush {
        diagonal(&[
            (0xAFBA_ECFF, 0.0),
            (0x107B_C7E4, 0.14),
            (0x007B_C7E4, 0.32),
            (0x00BB_A6E1, 0.73),
            (0x78AC_A8D0, 0.88),
            (0xEAFF_F3E5, 1.0),
        ])
    }

    pub fn reflection_brush() -> Brush {
        diagonal(&[
            (0xFFFF_FFFF, 0.0),
            (0xDBFF_FFFF, 0.19),
            (0x245D_7082, 0.42),
            (0x0A4E_5869, 0.64),
            (0xCBDC_E8F2, 0.82),
            (0xFFFF_FFFF, 1.0),
        ])
    }

    pub fn lens_face_brush() -> Brush {
        vertical(&[
            (0xBFFF_FFFF, 0.0),
            (0x1CFF_FFFF, 0.28),
            (0x04FF_FFFF, 0.52),
            (0x1855_6675, 0.80),
            (0xAFFF_FFFF, 1.0),
        ])
    }

    pub fn lens_shadow() -> BoxShadow {
        BoxShadow {
            offset: [0.0, 1.0],
            blur_radius: 2.0,
            spread: 0.0,
            color: Color32(0x5053_6776),
        }
    }

    pub fn notch_surface(design: &Design) -> Brush {
        let c0 = design.fill.first().copied().unwrap_or(0xCCF4_F7FB);
        let c1 = design.fill.get(1).copied().unwrap_or(c0);
        let c2 = design.fill.get(2).copied().unwrap_or(c1);
        vertical(&[(c0, 0.0), (c1, 0.20), (c1, 0.70), (c2, 1.0)])
    }

    pub fn floating_surface(tint: u32, ink: u32) -> Brush {
        vertical(&[
            (0x9CFB_FDFF, 0.0),
            (tint, 0.10),
            (tint, 0.88),
            (Designs::with_alpha(ink, 0x0C), 0.985),
            (0x7AFF_FFFF, 1.0),
        ])
    }

    /// Draws the refractive capsule lens over `track` (`PrismGlass.DrawLens`).
    pub fn draw_lens(list: &mut DisplayList, lens: Rect, track: Rect, color: Brush) {
        if lens.width <= 0.0 || lens.height <= 0.0 {
            return;
        }
        let radius = lens.height * 0.5;
        let radii = [radius; 4];

        list.push(DisplayCommand::FillRoundedRect {
            rect: lens,
            radii,
            brush: Brush::Solid(Color32::TRANSPARENT),
            shadow: Some(Self::lens_shadow()),
        });

        list.push(DisplayCommand::PushClip(ClipShape::RoundedRect {
            rect: lens,
            radii,
        }));
        let cx = lens.x + lens.width * 0.5;
        let cy = lens.y + lens.height * 0.5;
        let mag_h = track.height * 1.65;
        let magnified = Rect::new(
            cx + (track.x - cx) * 1.25,
            cy + (track.y - cy) * 1.65,
            track.width * 1.25,
            mag_h,
        );
        if !magnified.is_empty() {
            list.push(DisplayCommand::FillRoundedRect {
                rect: magnified,
                radii: [mag_h * 0.5; 4],
                brush: color,
                shadow: None,
            });
        }
        list.push(DisplayCommand::PopClip);

        list.push(DisplayCommand::FillRoundedRect {
            rect: lens,
            radii,
            brush: Self::lens_face_brush(),
            shadow: None,
        });
        list.push(DisplayCommand::StrokeRoundedRect {
            rect: lens,
            radii,
            brush: Self::reflection_brush(),
            width: 1.0,
        });
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        if bounds.width < 2.0 || bounds.height < 2.0 {
            return;
        }
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner_shade = Self::inner_shade_brush();
        let dispersion = Self::dispersion_brush();
        let reflection = Self::reflection_brush();

        if let Some((ref outline, height)) = g.outline {
            let depth = (height * 0.05).clamp(2.0, 6.0);
            for (brush, width) in [
                (&inner_shade, depth * 2.0),
                (&inner_shade, depth * 1.3),
                (&dispersion, depth * 0.75),
                (&reflection, 1.6),
            ] {
                list.push(DisplayCommand::StrokePath {
                    path: outline.clone(),
                    brush: brush.clone(),
                    width,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
            if let Some(center) = g.light_center {
                let light = Brush::LinearGradient {
                    start: [center - 0.18, 0.38],
                    end: [center + 0.18, 0.62],
                    stops: vec![
                        GradientStop {
                            offset: 0.0,
                            color: Color32::TRANSPARENT,
                        },
                        GradientStop {
                            offset: 0.5,
                            color: Color32::WHITE,
                        },
                        GradientStop {
                            offset: 1.0,
                            color: Color32::TRANSPARENT,
                        },
                    ],
                };
                list.push(DisplayCommand::StrokePath {
                    path: outline.clone(),
                    brush: light,
                    width: 2.5,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
            return;
        }

        // Rounded surface mode (Hub & sidebar)
        let deflate = |r: Rect, d: f32| -> Rect {
            Rect::new(
                r.x + d,
                r.y + d,
                (r.width - d * 2.0).max(0.0),
                (r.height - d * 2.0).max(0.0),
            )
        };
        for (inset, width, brush) in [
            (1.5, 3.0, inner_shade),
            (1.0, 1.8, dispersion),
            (0.6, 1.0, reflection),
        ] {
            let r = (g.corners - inset).max(0.0);
            let rect = deflate(bounds, inset);
            if !rect.is_empty() {
                list.push(DisplayCommand::StrokeRoundedRect {
                    rect,
                    radii: [r; 4],
                    brush,
                    width,
                });
            }
        }
    }
}

impl CustomControl for PrismGlass {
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
        PrismGlass::paint(self, bounds, list);
    }
}

fn vertical(stops: &[(u32, f32)]) -> Brush {
    Brush::LinearGradient {
        start: [0.0, 0.0],
        end: [0.0, 1.0],
        stops: stops
            .iter()
            .map(|&(c, o)| GradientStop {
                offset: o,
                color: Color32(c),
            })
            .collect(),
    }
}

fn diagonal(stops: &[(u32, f32)]) -> Brush {
    Brush::LinearGradient {
        start: [0.0, 0.0],
        end: [1.0, 1.0],
        stops: stops
            .iter()
            .map(|&(c, o)| GradientStop {
                offset: o,
                color: Color32(c),
            })
            .collect(),
    }
}

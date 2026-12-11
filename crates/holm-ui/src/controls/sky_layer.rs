//! `SkyLayer`: `540×420` open-notch sky glow with two elliptical radial gradients
//! and deterministic 16 stars at night matching C#'s `new Random(7)`
//! (`Holm.App/NotchWindow.Sky.cs:68-110`).

use holm_core::layout::{SkyColor, SkyLook};
use taffy::AvailableSpace;

use crate::display_list::{Brush, Color32, DisplayCommand, DisplayList, GradientStop, Rect};
use crate::scene::CustomControl;
use crate::text::TextEngine;

/// Exact .NET Knuth subtractive PRNG (`System.Random(int seed)`) so the 16 stars match
/// `new Random(7)` deterministically with zero extra crate dependencies.
struct DotNetRandom {
    inext: usize,
    inextp: usize,
    seed_array: [i32; 56],
}

impl DotNetRandom {
    const MBIG: i32 = i32::MAX;
    const MSEED: i32 = 161_803_398;

    fn new(seed: i32) -> Self {
        let mut seed_array = [0i32; 56];
        let subtraction = if seed == i32::MIN {
            i32::MAX
        } else {
            seed.abs()
        };
        let mut mj = Self::MSEED - subtraction;
        seed_array[55] = mj;
        let mut mk = 1i32;
        for i in 1..55 {
            let ii = (21 * i) % 55;
            seed_array[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(Self::MBIG);
            }
            mj = seed_array[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + n]);
                if seed_array[i] < 0 {
                    seed_array[i] = seed_array[i].wrapping_add(Self::MBIG);
                }
            }
        }
        Self {
            inext: 0,
            inextp: 21,
            seed_array,
        }
    }

    fn internal_sample(&mut self) -> i32 {
        let mut loc_inext = self.inext + 1;
        if loc_inext >= 56 {
            loc_inext = 1;
        }
        let mut loc_inextp = self.inextp + 1;
        if loc_inextp >= 56 {
            loc_inextp = 1;
        }
        let mut ret = self.seed_array[loc_inext].wrapping_sub(self.seed_array[loc_inextp]);
        if ret == Self::MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret = ret.wrapping_add(Self::MBIG);
        }
        self.seed_array[loc_inext] = ret;
        self.inext = loc_inext;
        self.inextp = loc_inextp;
        ret
    }

    fn next_double(&mut self) -> f64 {
        self.internal_sample() as f64 * (1.0 / Self::MBIG as f64)
    }

    fn next_max(&mut self, max_value: i32) -> i32 {
        (self.next_double() * max_value as f64) as i32
    }
}

#[derive(Clone, Debug, Default)]
pub struct SkyLayer {
    pub look: Option<SkyLook>,
}

impl SkyLayer {
    pub const WIDTH: f32 = 540.0;
    pub const HEIGHT: f32 = 420.0;

    pub fn new(look: Option<SkyLook>) -> Self {
        Self { look }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let Some(ref look) = self.look else {
            return;
        };

        Self::paint_glow(
            list,
            look.left,
            0.46,
            [bounds.x + 120.0, bounds.y - 30.0],
            330.0,
            250.0,
        );
        Self::paint_glow(
            list,
            look.right,
            0.30,
            [bounds.x + 470.0, bounds.y - 20.0],
            270.0,
            200.0,
        );

        if !look.stars {
            return;
        }
        let mut random = DotNetRandom::new(7);
        for _ in 0..16 {
            let sx = bounds.x + 30.0 + (random.next_double() as f32) * (Self::WIDTH - 60.0);
            let sy = bounds.y + 8.0 + (random.next_double() as f32) * 150.0;
            let size = 0.55 + (random.next_double() as f32) * 0.7;
            let alpha = (70 + random.next_max(110)) as u8;
            list.push(DisplayCommand::FillEllipse {
                center: [sx, sy],
                rx: size,
                ry: size,
                brush: Brush::Solid(Color32::from_argb(alpha, 255, 255, 255)),
            });
        }
    }

    fn paint_glow(
        list: &mut DisplayList,
        color: SkyColor,
        strength: f64,
        center: [f32; 2],
        rx: f32,
        ry: f32,
    ) {
        let at = |alpha: f64| -> Color32 {
            let a = (255.0 * strength * alpha).round().clamp(0.0, 255.0) as u8;
            Color32::from_argb(a, color.r, color.g, color.b)
        };
        let brush = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: at(1.0),
                },
                GradientStop {
                    offset: 0.45,
                    color: at(0.45),
                },
                GradientStop {
                    offset: 0.75,
                    color: at(0.12),
                },
                GradientStop {
                    offset: 1.0,
                    color: at(0.0),
                },
            ],
        };
        list.push(DisplayCommand::FillEllipse {
            center,
            rx,
            ry,
            brush,
        });
    }
}

impl CustomControl for SkyLayer {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(Self::WIDTH),
            height: known.height.unwrap_or(Self::HEIGHT),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        SkyLayer::paint(self, bounds, list);
    }
}

//! Seasonal winter artwork & small vector controls (`WinterArt`, `WinterVillage`,
//! `SantaHat`, `WinterCandle`) ported from `Holm.App/Controls/WinterArt.cs`.

use std::sync::{Arc, Mutex};

use taffy::AvailableSpace;

use crate::controls::usage_ring::svg_path_to_vector_path;
use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, LineCap, Rect, VectorPath,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;
use crate::theme::Look;

/// 16×16 snowflake icon vector path (`WinterArt.Snowflake`).
pub const SNOWFLAKE_SVG: &str =
    "M8,1 V15 M1.94,4.5 L14.06,11.5 M1.94,11.5 L14.06,4.5 \
     M5.7,2.6 L8,4.9 L10.3,2.6 M5.7,13.4 L8,11.1 L10.3,13.4 \
     M1.8,7.4 L4.65,6.65 L3.9,3.8 M12.1,12.2 L11.35,9.35 L14.2,8.6 \
     M1.8,8.6 L4.65,9.35 L3.9,12.2 M12.1,3.8 L11.35,6.65 L14.2,7.4";

/// Shared seasonal palette & vector helpers (`Holm.App/Controls/WinterArt.cs`).
pub struct WinterArt;

impl WinterArt {
    pub fn snowflake_path() -> VectorPath {
        svg_path_to_vector_path(SNOWFLAKE_SVG)
    }

    pub fn warm(look: &Look) -> Color32 {
        Self::warm_for(look.instrument, look.current.is_dark())
    }

    pub fn warm_for(instrument: bool, is_dark: bool) -> Color32 {
        if instrument {
            Color32(if is_dark { 0xFFFF_CB88 } else { 0xFF9A_4A16 })
        } else {
            Color32(if is_dark { 0xFFFF_C17A } else { 0xFFA1_4A19 })
        }
    }

    pub fn glow(look: &Look) -> Color32 {
        Self::glow_for_dark(look.current.is_dark())
    }

    pub fn glow_for_dark(is_dark: bool) -> Color32 {
        Color32(if is_dark { 0x42FF_BB6D } else { 0x30C4_7120 })
    }

    pub fn ice(look: &Look) -> Color32 {
        Self::ice_for_dark(look.current.is_dark())
    }

    pub fn ice_for_dark(is_dark: bool) -> Color32 {
        Color32(if is_dark { 0xFFC5_E9F7 } else { 0xFF28_6783 })
    }

    pub fn cranberry(look: &Look) -> Color32 {
        Self::cranberry_for_dark(look.current.is_dark())
    }

    pub fn cranberry_for_dark(is_dark: bool) -> Color32 {
        Color32(if is_dark { 0xFFED_777C } else { 0xFFA0_2746 })
    }

    pub fn evergreen(look: &Look) -> Color32 {
        Self::evergreen_for_dark(look.current.is_dark())
    }

    pub fn evergreen_for_dark(is_dark: bool) -> Color32 {
        Color32(if is_dark { 0xFF88_CAA9 } else { 0xFF2B_6D5A })
    }

    pub fn ribbon(look: &Look) -> Brush {
        Self::ribbon_for_dark(look.current.is_dark())
    }

    pub fn ribbon_for_dark(is_dark: bool) -> Brush {
        if is_dark {
            Look::vertical_gradient(&[
                (0xFFFF_B58B, 0.0),
                (0xFFDA_5D65, 0.55),
                (0xFFA8_425E, 1.0),
            ])
        } else {
            Look::vertical_gradient(&[
                (0xFFC9_5C66, 0.0),
                (0xFFA6_3853, 0.55),
                (0xFF83_2F48, 1.0),
            ])
        }
    }

    pub fn icy_accent(look: &Look, cover: Color32) -> Color32 {
        Self::icy_accent_for_dark(look.current.is_dark(), cover)
    }

    pub fn icy_accent_for_dark(is_dark: bool, cover: Color32) -> Color32 {
        let ice = Self::ice_for_dark(is_dark);
        let r = (cover.r() as f64 * 0.35 + ice.r() as f64 * 0.65) as u8;
        let g = (cover.g() as f64 * 0.35 + ice.g() as f64 * 0.65) as u8;
        let b = (cover.b() as f64 * 0.35 + ice.b() as f64 * 0.65) as u8;
        Color32::from_argb(255, r, g, b)
    }
}

/// Tiny row of lit houses below the clock (`WinterVillage` in `WinterArt.cs`).
#[derive(Clone, Debug)]
pub struct WinterVillage {
    inner: Arc<Mutex<WinterVillageInner>>,
}

#[derive(Clone, Debug)]
struct WinterVillageInner {
    roof: Color32,
    ground: Color32,
    house_fill: Color32,
    warm: Color32,
}

impl WinterVillage {
    pub const WIDTH: f32 = 120.0;
    pub const HEIGHT: f32 = 22.0;

    const HOUSES: &[(f32, f32, f32)] = &[
        (4.0, 13.0, 7.0),
        (22.0, 16.0, 12.0),
        (42.0, 13.0, 9.0),
        (61.0, 16.0, 11.0),
        (83.0, 12.0, 7.0),
        (101.0, 14.0, 10.0),
    ];

    pub fn new(look: &Look) -> Self {
        Self {
            inner: Arc::new(Mutex::new(WinterVillageInner {
                roof: look.ink_a(0x90),
                ground: look.ink_a(0x38),
                house_fill: look.ink_a(0x23),
                warm: WinterArt::warm(look),
            })),
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let y = bounds.y + bounds.height - 2.0;
        list.push(DisplayCommand::DrawLine {
            p0: [bounds.x + 1.0, y],
            p1: [bounds.x + 119.0, y],
            brush: Brush::Solid(g.ground),
            width: 1.0,
            cap: LineCap::Butt,
        });
        for &(hx, hw, hh) in Self::HOUSES {
            let x = bounds.x + hx;
            let roof_y = y - hh;
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(x, roof_y, hw, hh),
                radii: [0.0; 4],
                brush: Brush::Solid(g.house_fill),
                shadow: None,
            });
            list.push(DisplayCommand::DrawLine {
                p0: [x - 2.0, roof_y + 1.0],
                p1: [x + hw * 0.5, roof_y - 5.0],
                brush: Brush::Solid(g.roof),
                width: 1.0,
                cap: LineCap::Round,
            });
            list.push(DisplayCommand::DrawLine {
                p0: [x + hw * 0.5, roof_y - 5.0],
                p1: [x + hw + 2.0, roof_y + 1.0],
                brush: Brush::Solid(g.roof),
                width: 1.0,
                cap: LineCap::Round,
            });
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(x + hw * 0.25, roof_y + 2.0, 2.5, 3.0),
                radii: [0.0; 4],
                brush: Brush::Solid(g.warm),
                shadow: None,
            });
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(x + hw * 0.60, roof_y + 2.0, 2.5, 3.0),
                radii: [0.0; 4],
                brush: Brush::Solid(g.warm),
                shadow: None,
            });
        }
    }
}

impl CustomControl for WinterVillage {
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
        WinterVillage::paint(self, bounds, list);
    }
}

/// Santa hat drawn on Verity or the Settings sidebar brand icon (`SantaHat` in `WinterArt.cs`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SantaHat;

impl SantaHat {
    const CROWN_SVG: &'static str =
        "M3,16 C5,12 8,7 14,4 C20,1 27,-0.5 32,3.6 C36,7 35,14 37,20 L32,21 \
         C30,17 30,12 27,11 C26,14 27,16 27,18 C19,16 11,16 3,16Z";
    const CROWN_FOLD_SVG: &'static str =
        "M32,20 C30,17 29,13 27,11 C24,8 21,9 19,10 C23,10 25,12 25,16 L27,18 \
         C27,15 26,13 27,11 C30,12 30,18 32,20Z";
    const CROWN_SHEEN_SVG: &'static str = "M7,12 C12,6 19,2.7 25,2.8 C19,3.5 13,7 10,12Z";
    const BRIM_SVG: &'static str =
        "M3.4,13.6 C10,12.3 21,12.6 26.7,14.1 C28.8,14.7 29.7,16.1 29.4,18.2 \
         C29.1,20.1 28,21 26,21 C20,20.7 10,20.5 3,21 C0.7,21 0.1,19.6 0.6,17.5 \
         C0.9,15.7 1.7,14.2 3.4,13.6Z";

    pub fn draw(bounds: Rect, list: &mut DisplayList) {
        if !bounds.width.is_finite()
            || !bounds.height.is_finite()
            || bounds.width <= 0.0
            || bounds.height <= 0.0
        {
            return;
        }
        let felt = Look::vertical_gradient(&[
            (0xFFFF_4B4D, 0.0),
            (0xFFD9_203D, 0.58),
            (0xFF99_0D2B, 1.0),
        ]);
        let fold = Brush::Solid(Color32(0x85A2_0D30));
        let sheen = Brush::Solid(Color32(0x55FF_9794));
        let fur = Look::vertical_gradient(&[
            (0xFFFF_FEF8, 0.0),
            (0xFFF7_F0EB, 0.55),
            (0xFFD7_CAD0, 1.0),
        ]);

        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y)
                * Affine2D::scale(bounds.width / 38.0, bounds.height / 25.0),
        });
        list.push(DisplayCommand::FillPath {
            path: svg_path_to_vector_path(Self::CROWN_SVG),
            brush: felt,
            even_odd: false,
        });
        list.push(DisplayCommand::FillPath {
            path: svg_path_to_vector_path(Self::CROWN_FOLD_SVG),
            brush: fold,
            even_odd: false,
        });
        list.push(DisplayCommand::FillPath {
            path: svg_path_to_vector_path(Self::CROWN_SHEEN_SVG),
            brush: sheen,
            even_odd: false,
        });
        list.push(DisplayCommand::FillPath {
            path: svg_path_to_vector_path(Self::BRIM_SVG),
            brush: fur.clone(),
            even_odd: false,
        });
        list.push(DisplayCommand::FillEllipse {
            center: [34.2, 21.0],
            rx: 3.8,
            ry: 3.25,
            brush: fur,
        });
        list.push(DisplayCommand::PopLayer);
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        Self::draw(bounds, list);
    }
}

impl CustomControl for SantaHat {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(38.0),
            height: known.height.unwrap_or(25.0),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        Self::draw(bounds, list);
    }
}

/// Small winter candle shown on timers and Focumon sessions (`WinterCandle` in `WinterArt.cs`).
#[derive(Clone, Debug)]
pub struct WinterCandle {
    glow: Color32,
    warm: Color32,
    ice: Color32,
}

impl WinterCandle {
    pub const WIDTH: f32 = 14.0;
    pub const HEIGHT: f32 = 16.0;
    const FLAME_SVG: &'static str = "M7,0 C7,3 10,4 10,6 C10,10 4,10 4,6 C4,4 6,3 7,0Z";

    pub fn new(look: &Look) -> Self {
        Self {
            glow: WinterArt::glow(look),
            warm: WinterArt::warm(look),
            ice: WinterArt::ice(look),
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y),
        });
        list.push(DisplayCommand::FillEllipse {
            center: [7.0, 6.0],
            rx: 6.0,
            ry: 5.0,
            brush: Brush::Solid(self.glow),
        });
        list.push(DisplayCommand::FillPath {
            path: svg_path_to_vector_path(Self::FLAME_SVG),
            brush: Brush::Solid(self.warm),
            even_odd: false,
        });
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(4.5, 9.0, 5.0, 6.0),
            radii: [1.0; 4],
            brush: Brush::Solid(self.ice),
            shadow: None,
        });
        list.push(DisplayCommand::PopLayer);
    }
}

impl CustomControl for WinterCandle {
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
        WinterCandle::paint(self, bounds, list);
    }
}

//! `BatteryGlyph`: fixed `25×12` iOS-style battery with outline, cap nub,
//! proportional fill (`<= 20%` red, charging green, else `Look.ink`), and charging bolt
//! (`Holm.App/Controls/BatteryGlyph.cs`).

use taffy::AvailableSpace;

use crate::display_list::{
    Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect, VectorPathBuilder,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;
use crate::theme::Look;

#[derive(Clone, Debug)]
pub struct BatteryGlyph {
    pub level: f64,
    pub charging: bool,
    pub ink: Color32,
    pub outline: Color32,
}

impl Default for BatteryGlyph {
    fn default() -> Self {
        Self::new(100.0, false, Color32::WHITE)
    }
}

impl BatteryGlyph {
    pub const WIDTH: f32 = 25.0;
    pub const HEIGHT: f32 = 12.0;
    pub const GREEN: Color32 = Color32(0xFF30_D158);
    pub const RED: Color32 = Color32(0xFFFF_453A);

    pub fn new(level: f64, charging: bool, ink: Color32) -> Self {
        Self {
            level,
            charging,
            ink,
            outline: ink.with_alpha(0x73),
        }
    }

    pub fn from_look(level: f64, charging: bool, look: &Look) -> Self {
        Self::new(level, charging, look.ink)
    }

    pub fn fill_color(&self) -> Color32 {
        let clamped = self.level.clamp(0.0, 100.0);
        if self.charging {
            Self::GREEN
        } else if clamped <= 20.0 {
            Self::RED
        } else {
            self.ink
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let ox = bounds.x;
        let oy = bounds.y;

        // 1. Body outline: (0.5, 0.5, 21, 11), rx=3.2
        list.push(DisplayCommand::StrokeRoundedRect {
            rect: Rect::new(ox + 0.5, oy + 0.5, 21.0, 11.0),
            radii: [3.2; 4],
            brush: Brush::Solid(self.outline),
            width: 1.0,
        });

        // 2. Cap nub: (22.6, 4.0, 1.8, 4.0), rx=0.9
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(ox + 22.6, oy + 4.0, 1.8, 4.0),
            radii: [0.9; 4],
            brush: Brush::Solid(self.outline),
            shadow: None,
        });

        // 3. Charge bar: (2.0, 2.0, max(2.0, 18.0 * clamp(level, 0, 100) / 100.0), 8.0), rx=1.6
        let clamped = self.level.clamp(0.0, 100.0);
        let fill_w = (18.0 * clamped / 100.0).max(2.0) as f32;
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(ox + 2.0, oy + 2.0, fill_w, 8.0),
            radii: [1.6; 4],
            brush: Brush::Solid(self.fill_color()),
            shadow: None,
        });

        // 4. Charging bolt: "M12.6,1.6 L8.4,6.6 L11,6.6 L9.6,10.4 L13.8,5.4 L11.2,5.4 Z"
        if self.charging {
            let mut pb = VectorPathBuilder::new();
            pb.move_to([ox + 12.6, oy + 1.6])
                .line_to([ox + 8.4, oy + 6.6])
                .line_to([ox + 11.0, oy + 6.6])
                .line_to([ox + 9.6, oy + 10.4])
                .line_to([ox + 13.8, oy + 5.4])
                .line_to([ox + 11.2, oy + 5.4])
                .close();
            let bolt = pb.build();
            list.push(DisplayCommand::FillPath {
                path: bolt.clone(),
                brush: Brush::Solid(Color32::WHITE),
                even_odd: false,
            });
            list.push(DisplayCommand::StrokePath {
                path: bolt,
                brush: Brush::Solid(Color32::BLACK),
                width: 0.9,
                cap: LineCap::Butt,
                join: LineJoin::Round,
                glow: None,
            });
        }
    }
}

impl CustomControl for BatteryGlyph {
    fn measure(
        &self,
        _known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: Self::WIDTH,
            height: Self::HEIGHT,
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        BatteryGlyph::paint(self, bounds, list);
    }
}

//! `DesignDetail`: surface details for `blueprint` (32×32 pattern tile),
//! `marginnotes` (double rule), and `commanddeck` (prompt chevron + cursor rect)
//! (`Holm.App/Controls/DesignDetail.cs`).

use holm_core::design::{Design, Designs};
use taffy::AvailableSpace;

use crate::display_list::{Brush, Color32, DisplayCommand, DisplayList, LineCap, PatternKey, Rect};
use crate::scene::CustomControl;
use crate::text::TextEngine;

#[derive(Clone, Debug)]
pub struct DesignDetail {
    pub design_id: String,
    pub ink: u32,
    pub accent: u32,
    pub preview: bool,
}

impl DesignDetail {
    pub fn from_design(design: &Design, preview: bool) -> Option<Self> {
        if matches!(
            design.id.as_str(),
            "blueprint" | "marginnotes" | "commanddeck"
        ) {
            Some(Self {
                design_id: design.id.clone(),
                ink: design.ink,
                accent: design.accent,
                preview,
            })
        } else {
            None
        }
    }

    pub fn supports(design_id: &str) -> bool {
        matches!(design_id, "blueprint" | "marginnotes" | "commanddeck")
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        if bounds.width < 20.0 || bounds.height < 12.0 {
            return;
        }

        if self.design_id == "blueprint" {
            list.push(DisplayCommand::FillRoundedRect {
                rect: bounds,
                radii: [0.0; 4],
                brush: Brush::PatternTile {
                    key: PatternKey::BlueprintGrid,
                    width: 32.0,
                    height: 32.0,
                    color: Color32(Designs::with_alpha(self.ink, 0x25)),
                },
                shadow: None,
            });
            return;
        }

        let inset = if self.preview { 5.5 } else { 14.5 };
        let mark = Brush::Solid(Color32(Designs::with_alpha(self.accent, 0x90)));

        if self.design_id == "marginnotes" {
            list.push(DisplayCommand::DrawLine {
                p0: [bounds.x + inset, bounds.y],
                p1: [bounds.x + inset, bounds.bottom()],
                brush: mark.clone(),
                width: 1.0,
                cap: LineCap::Butt,
            });
            list.push(DisplayCommand::DrawLine {
                p0: [bounds.x + inset + 3.0, bounds.y],
                p1: [bounds.x + inset + 3.0, bounds.bottom()],
                brush: mark,
                width: 1.0,
                cap: LineCap::Butt,
            });
            return;
        }

        if self.design_id == "commanddeck" {
            let x = bounds.right() - inset - 15.0;
            let y = bounds.y;
            list.push(DisplayCommand::DrawLine {
                p0: [x, y + 4.0],
                p1: [x + 3.0, y + 7.0],
                brush: mark.clone(),
                width: 1.0,
                cap: LineCap::Butt,
            });
            list.push(DisplayCommand::DrawLine {
                p0: [x + 3.0, y + 7.0],
                p1: [x, y + 10.0],
                brush: mark.clone(),
                width: 1.0,
                cap: LineCap::Butt,
            });
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(x + 6.0, y + 8.0, 6.0, 2.0),
                radii: [0.0; 4],
                brush: mark,
                shadow: None,
            });
        }
    }
}

impl CustomControl for DesignDetail {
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
        DesignDetail::paint(self, bounds, list);
    }
}

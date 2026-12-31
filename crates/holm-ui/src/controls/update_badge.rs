//! `UpdateBadge`: `20×20` logical grid scaled to `bounds` with `#FF0A84FF` disc,
//! white download arrow path, `#FF49494D` track, and green progress arc
//! (`Holm.App/NotchWindow.Updates.cs:190-220`).

use taffy::AvailableSpace;

use crate::controls::usage_ring::{AMPLE_COLOR, usage_arc_path};
use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect,
    VectorPathBuilder,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;

#[derive(Clone, Copy, Debug)]
pub struct UpdateBadge {
    pub size: f32,
    pub show_ring: bool,
    pub percent: f64,
}

impl Default for UpdateBadge {
    fn default() -> Self {
        Self::new(20.0)
    }
}

impl UpdateBadge {
    pub const BLUE: Color32 = Color32(0xFF0A_84FF);
    pub const TRACK: Color32 = Color32(0xFF49_494D);

    pub const fn new(size: f32) -> Self {
        Self {
            size,
            show_ring: false,
            percent: 0.0,
        }
    }

    pub fn set_progress(&mut self, percent: f64) {
        self.show_ring = true;
        self.percent = percent.clamp(0.0, 100.0);
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y)
                * Affine2D::scale(bounds.width / 20.0, bounds.height / 20.0),
        });

        let center = [10.0, 10.0];
        let radius = if self.show_ring { 7.4 } else { 10.0 };
        list.push(DisplayCommand::FillEllipse {
            center,
            rx: radius,
            ry: radius,
            brush: Brush::Solid(Self::BLUE),
        });

        // "M10,4.5 V12.5 M6.5,9 L10,12.5 L13.5,9 M5.5,15.5 H14.5"
        let mut pb = VectorPathBuilder::new();
        pb.move_to([10.0, 4.5])
            .line_to([10.0, 12.5])
            .move_to([6.5, 9.0])
            .line_to([10.0, 12.5])
            .line_to([13.5, 9.0])
            .move_to([5.5, 15.5])
            .line_to([14.5, 15.5]);
        list.push(DisplayCommand::StrokePath {
            path: pb.build(),
            brush: Brush::Solid(Color32::WHITE),
            width: 1.5,
            cap: LineCap::Round,
            join: LineJoin::Round,
            glow: None,
        });

        if self.show_ring {
            list.push(DisplayCommand::StrokeEllipse {
                center,
                rx: 9.0,
                ry: 9.0,
                brush: Brush::Solid(Self::TRACK),
                width: 1.8,
            });
            if self.percent >= 99.5 {
                list.push(DisplayCommand::StrokeEllipse {
                    center,
                    rx: 9.0,
                    ry: 9.0,
                    brush: Brush::Solid(AMPLE_COLOR),
                    width: 1.8,
                });
            } else if let Some(arc) = usage_arc_path(10.0, 9.0, self.percent) {
                list.push(DisplayCommand::StrokePath {
                    path: arc,
                    brush: Brush::Solid(AMPLE_COLOR),
                    width: 1.8,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
        }

        list.push(DisplayCommand::PopLayer);
    }
}

impl CustomControl for UpdateBadge {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(self.size),
            height: known.height.unwrap_or(self.size),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        UpdateBadge::paint(self, bounds, list);
    }
}

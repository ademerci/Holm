//! `AeroScenery`: sunlight radial ellipse, `FarHill` / `NearHill` cubic Bezier hills,
//! and glossy glass bubbles for the `aero` ("Frutiger Aero") design
//! (`Holm.App/Controls/AeroScenery.cs`).

use taffy::AvailableSpace;

use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, GradientStop, Rect, VectorPathBuilder,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;

const NOTCH_BUBBLES: &[(f32, f32, f32)] = &[
    (0.75, 0.37, 29.0),
    (0.92, 0.44, 12.0),
    (0.65, 0.46, 7.0),
    (0.94, 0.69, 6.0),
];

const SIDEBAR_BUBBLES: &[(f32, f32, f32)] = &[
    (0.76, 0.70, 36.0),
    (0.89, 0.56, 14.0),
    (0.44, 0.62, 9.0),
    (0.25, 0.83, 17.0),
    (0.65, 0.55, 5.0),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct AeroScenery {
    pub sidebar: bool,
}

impl AeroScenery {
    pub const fn new(sidebar: bool) -> Self {
        Self { sidebar }
    }

    pub fn detail_opacity(&self, height: f32) -> f32 {
        if self.sidebar {
            1.0
        } else {
            ((height - 44.0) / 42.0).clamp(0.0, 1.0)
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let width = bounds.width;
        let height = bounds.height;
        if width <= 0.0 || height <= 0.0 {
            return;
        }

        // Sunlight ellipse
        let sunlight = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32(0xFFFF_FFFF),
                },
                GradientStop {
                    offset: 0.25,
                    color: Color32(0xB9F9_FFFF),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32(0x00F9_FFFF),
                },
            ],
        };
        list.push(DisplayCommand::FillEllipse {
            center: [bounds.x + width * 0.88, bounds.y + height * 0.07],
            rx: width * 0.31,
            ry: height * 0.54,
            brush: sunlight,
        });

        let detail_opacity = self.detail_opacity(height);
        if detail_opacity <= 0.0 {
            return;
        }

        list.push(DisplayCommand::PushLayer {
            opacity: detail_opacity,
            transform: Affine2D::IDENTITY,
        });

        // Hills scaled from 100x100 logical coordinate space
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y)
                * Affine2D::scale(width / 100.0, height / 100.0),
        });

        // FarHill: "M0,88 C28,96 58,91 77,76 C87,68 95,64 100,66 L100,100 L0,100 Z"
        let mut far = VectorPathBuilder::new();
        far.move_to([0.0, 88.0])
            .cubic_to([28.0, 96.0], [58.0, 91.0], [77.0, 76.0])
            .cubic_to([87.0, 68.0], [95.0, 64.0], [100.0, 66.0])
            .line_to([100.0, 100.0])
            .line_to([0.0, 100.0])
            .close();
        list.push(DisplayCommand::FillPath {
            path: far.build(),
            brush: vertical(&[
                (0xFFC4_F878, 0.0),
                (0xFF8F_DB4B, 0.36),
                (0xFF4E_BC3C, 1.0),
            ]),
            even_odd: false,
        });

        // NearHill: "M0,82 C23,83 26,99 56,94 C76,92 90,79 100,80 L100,100 L0,100 Z"
        let mut near = VectorPathBuilder::new();
        near.move_to([0.0, 82.0])
            .cubic_to([23.0, 83.0], [26.0, 99.0], [56.0, 94.0])
            .cubic_to([76.0, 92.0], [90.0, 79.0], [100.0, 80.0])
            .line_to([100.0, 100.0])
            .line_to([0.0, 100.0])
            .close();
        list.push(DisplayCommand::FillPath {
            path: near.build(),
            brush: vertical(&[
                (0xFFE5_FF91, 0.0),
                (0xFFA4_E64C, 0.26),
                (0xFF55_BE3B, 1.0),
            ]),
            even_odd: false,
        });
        list.push(DisplayCommand::PopLayer);

        // Bubbles
        let bubble_glass = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.37,
                    color: Color32(0x08FF_FFFF),
                },
                GradientStop {
                    offset: 0.73,
                    color: Color32(0x3A81_F3FF),
                },
                GradientStop {
                    offset: 0.93,
                    color: Color32(0xC01D_8ACC),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32(0xE0B6_F9FF),
                },
            ],
        };
        let rim = Brush::Solid(Color32(0xB8FF_FFFF));
        let refraction = Brush::Solid(Color32(0x6545_AEE8));
        let glint = vertical(&[(0xF4FF_FFFF, 0.0), (0x22FF_FFFF, 1.0)]);
        let reflected = Brush::Solid(Color32(0x8CD6_FFFF));

        let bubbles = if self.sidebar {
            SIDEBAR_BUBBLES
        } else {
            NOTCH_BUBBLES
        };
        for &(bx, by, radius) in bubbles {
            let r = radius.min(width.min(height) * 0.17);
            let center = [bounds.x + width * bx, bounds.y + height * by];
            list.push(DisplayCommand::StrokeEllipse {
                center,
                rx: r + 0.8,
                ry: r + 0.8,
                brush: refraction.clone(),
                width: 1.0,
            });
            list.push(DisplayCommand::FillEllipse {
                center,
                rx: r,
                ry: r,
                brush: bubble_glass.clone(),
            });
            list.push(DisplayCommand::StrokeEllipse {
                center,
                rx: r,
                ry: r,
                brush: rim.clone(),
                width: 0.9,
            });
            list.push(DisplayCommand::FillEllipse {
                center: [center[0] - r * 0.24, center[1] - r * 0.54],
                rx: r * 0.39,
                ry: r * 0.18,
                brush: glint.clone(),
            });
            list.push(DisplayCommand::FillEllipse {
                center: [center[0] + r * 0.30, center[1] + r * 0.62],
                rx: r * 0.25,
                ry: r * 0.09,
                brush: reflected.clone(),
            });
        }

        list.push(DisplayCommand::PopLayer);
    }
}

impl CustomControl for AeroScenery {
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
        AeroScenery::paint(self, bounds, list);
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

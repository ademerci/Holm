//! `ToggleSwitch`: `240 ms BackEaseOut` interpolated toggle across Classic, Instrument,
//! Prism (`PrismGlass::draw_lens`), and Aero (`SettingsWindow.cs:586-646`).

use std::sync::{Arc, Mutex};

use holm_core::design::Designs;
use taffy::AvailableSpace;

use crate::controls::PrismGlass;
use crate::display_list::{Brush, Color32, DisplayCommand, DisplayList, GradientStop, Rect};
use crate::engine::TweenEase;
use crate::scene::CustomControl;
use crate::text::TextEngine;
use crate::theme::Look;

struct ToggleSwitchInner {
    is_on: bool,
    position: f64,
    from: f64,
    to: f64,
    start_s: f64,
    animating: bool,
    instrument: bool,
    prism: bool,
    aero: bool,
    off_color: Color32,
    on_color: Color32,
}

#[derive(Clone)]
pub struct ToggleSwitch {
    inner: Arc<Mutex<ToggleSwitchInner>>,
}

impl ToggleSwitch {
    pub const DURATION_S: f64 = 0.240;

    pub fn new(look: &Look, initial_on: bool) -> Self {
        let off_color = if look.aero {
            Color32(0xFF55_84A0)
        } else {
            look.pick(
                Color32(0xFF5C_5E63),
                Color32(Designs::with_alpha(look.current.ink, 0x40)),
            )
        };
        let on_color = Color32(look.current.toggle_color());
        let pos = if initial_on { 1.0 } else { 0.0 };
        Self {
            inner: Arc::new(Mutex::new(ToggleSwitchInner {
                is_on: initial_on,
                position: pos,
                from: pos,
                to: pos,
                start_s: 0.0,
                animating: false,
                instrument: look.instrument,
                prism: look.prism,
                aero: look.aero,
                off_color,
                on_color,
            })),
        }
    }

    pub fn set(&self, on: bool, animate: bool, now_s: f64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.is_on = on;
        let target = if on { 1.0 } else { 0.0 };
        if !animate || !now_s.is_finite() {
            g.position = target;
            g.from = target;
            g.to = target;
            g.animating = false;
        } else {
            g.from = g.position;
            g.to = target;
            g.start_s = now_s;
            g.animating = true;
        }
    }

    pub fn step(&self, now_s: f64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.animating {
            return false;
        }
        if !now_s.is_finite() || !g.start_s.is_finite() {
            g.position = g.to;
            g.animating = false;
            return false;
        }
        let elapsed = (now_s - g.start_s).max(0.0);
        let t = (elapsed / Self::DURATION_S).clamp(0.0, 1.0);
        let eased = TweenEase::BackOut.eval(t);
        g.position = g.from + (g.to - g.from) * eased;
        if t >= 1.0 {
            g.position = g.to;
            g.animating = false;
        }
        g.animating
    }

    pub fn is_on(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).is_on
    }

    pub fn position(&self) -> f64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .position
    }

    pub fn is_animating(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .animating
    }

    pub fn logical_size(&self) -> (f32, f32) {
        if self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .instrument
        {
            (32.0, 18.0)
        } else {
            (40.0, 24.0)
        }
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let t = g.position.clamp(0.0, 1.0);
        let pos = g.position as f32;
        let ox = bounds.x;
        let oy = bounds.y;

        let lerp = |a: u8, b: u8| -> u8 {
            ((a as f64) + ((b as f64) - (a as f64)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };

        if g.instrument {
            let ink = Color32::from_argb(
                255,
                lerp(g.off_color.r(), g.on_color.r()),
                lerp(g.off_color.g(), g.on_color.g()),
                lerp(g.off_color.b(), g.on_color.b()),
            );
            list.push(DisplayCommand::StrokeRoundedRect {
                rect: Rect::new(ox + 0.75, oy + 0.75, 30.5, 16.5),
                radii: [2.0; 4],
                brush: Brush::Solid(ink),
                width: 1.5,
            });
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(ox + 3.5 + 14.0 * pos, oy + 3.5, 11.0, 11.0),
                radii: [0.0; 4],
                brush: Brush::Solid(ink),
                shadow: None,
            });
            return;
        }

        let track = Color32::from_argb(
            lerp(g.off_color.a(), g.on_color.a()),
            lerp(g.off_color.r(), g.on_color.r()),
            lerp(g.off_color.g(), g.on_color.g()),
            lerp(g.off_color.b(), g.on_color.b()),
        );
        let track_brush = Brush::Solid(track);
        let center = [ox + 12.0 + 16.0 * pos, oy + 12.0];

        if g.prism {
            let rail = Rect::new(ox + 3.0, oy + 6.5, 34.0, 11.0);
            list.push(DisplayCommand::FillRoundedRect {
                rect: rail,
                radii: [5.5; 4],
                brush: track_brush.clone(),
                shadow: None,
            });
            PrismGlass::draw_lens(
                list,
                Rect::new(ox + 1.5 + 14.0 * (t as f32), oy + 1.5, 23.0, 21.0),
                rail,
                track_brush,
            );
            return;
        }

        if g.aero {
            let aero_rim = Brush::Solid(Color32(0xB02B_5E7B));
            let aero_sheen = Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [0.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color32(0x9EFF_FFFF),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color32(0x36FF_FFFF),
                    },
                ],
            };
            let aero_knob = Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [0.0, 1.0],
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: Color32(0xFFFF_FFFF),
                    },
                    GradientStop {
                        offset: 0.55,
                        color: Color32(0xFFE5_FAFF),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: Color32(0xFFA8_DBF0),
                    },
                ],
            };
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(ox + 0.5, oy + 0.5, 39.0, 23.0),
                radii: [11.5; 4],
                brush: track_brush,
                shadow: None,
            });
            list.push(DisplayCommand::StrokeRoundedRect {
                rect: Rect::new(ox + 0.5, oy + 0.5, 39.0, 23.0),
                radii: [11.5; 4],
                brush: aero_rim.clone(),
                width: 1.0,
            });
            list.push(DisplayCommand::FillRoundedRect {
                rect: Rect::new(ox + 3.0, oy + 2.0, 34.0, 9.0),
                radii: [4.5; 4],
                brush: aero_sheen,
                shadow: None,
            });
            list.push(DisplayCommand::FillEllipse {
                center,
                rx: 9.5,
                ry: 9.5,
                brush: aero_knob,
            });
            list.push(DisplayCommand::StrokeEllipse {
                center,
                rx: 9.5,
                ry: 9.5,
                brush: aero_rim,
                width: 1.0,
            });
            return;
        }

        // Classic
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(ox, oy, 40.0, 24.0),
            radii: [12.0; 4],
            brush: track_brush,
            shadow: None,
        });
        list.push(DisplayCommand::FillEllipse {
            center,
            rx: 10.0,
            ry: 10.0,
            brush: Brush::Solid(Color32::WHITE),
        });
    }
}

impl CustomControl for ToggleSwitch {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let (w, h) = self.logical_size();
        taffy::Size {
            width: known.width.unwrap_or(w),
            height: known.height.unwrap_or(h),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        ToggleSwitch::paint(self, bounds, list);
    }

    fn needs_frames(&self) -> bool {
        self.is_animating()
    }
}

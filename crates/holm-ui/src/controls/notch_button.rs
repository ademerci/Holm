//! `NotchButton`: `Default` (round/icon, 0.86 press), `Row` (0.98 press), and `Pill`
//! (0.94 press, 0.82 hover opacity) across Classic and Instrument looks
//! (`Holm.App/Controls/NotchButton.cs`).

use std::sync::{Arc, Mutex};

use taffy::AvailableSpace;

use crate::display_list::{Affine2D, Brush, Color32, DisplayCommand, DisplayList, Rect};
use crate::scene::CustomControl;
use crate::text::{TextAlign, TextEngine, TextStyle};
use crate::theme::Look;

pub type ClickCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotchButtonKind {
    Default,
    Row,
    Pill,
}

#[derive(Clone, Debug)]
pub enum NotchButtonContent {
    None,
    Label(String),
    Icon(char, f32),
}

struct NotchButtonInner {
    kind: NotchButtonKind,
    pressed_scale: f32,
    corner_radius: f32,
    rest: Brush,
    hover_fill: Brush,
    pressed_fill: Brush,
    top_border: Option<Color32>,
    full_border: Option<Color32>,
    pad: [f32; 4],
    min_width: f32,
    height: Option<f32>,
    ink: Color32,
    content: NotchButtonContent,
    enabled: bool,
    over: bool,
    pressed: bool,
    on_click: Option<ClickCallback>,
}

/// Interactive `NotchButton` (`NotchButton.cs`).
#[derive(Clone)]
pub struct NotchButton {
    inner: Arc<Mutex<NotchButtonInner>>,
}

impl NotchButton {
    pub fn default_round(look: &Look, content: NotchButtonContent) -> Self {
        Self::with_pressed_scale(look, content, 0.86)
    }

    pub fn with_pressed_scale(look: &Look, content: NotchButtonContent, pressed_scale: f32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(NotchButtonInner {
                kind: NotchButtonKind::Default,
                pressed_scale,
                corner_radius: look.pick(4.0, 22.0),
                rest: Brush::Solid(Color32::TRANSPARENT),
                hover_fill: Brush::Solid(look.ink_a(0x1F)),
                pressed_fill: Brush::Solid(look.ink_a(0x33)),
                top_border: None,
                full_border: None,
                pad: [0.0; 4],
                min_width: 0.0,
                height: None,
                ink: look.ink,
                content,
                enabled: true,
                over: false,
                pressed: false,
                on_click: None,
            })),
        }
    }

    pub fn row(look: &Look, content: NotchButtonContent) -> Self {
        let rest = look.pick(Brush::Solid(Color32::TRANSPARENT), Brush::Solid(look.ink_a(0x14)));
        let hover_fill = Brush::Solid(look.ink_a(look.pick(0x0D, 0x24)));
        let pressed_fill = Brush::Solid(look.ink_a(look.pick(0x1A, 0x33)));
        let hairline = look.ink_a(0x26);
        Self {
            inner: Arc::new(Mutex::new(NotchButtonInner {
                kind: NotchButtonKind::Row,
                pressed_scale: 0.98,
                corner_radius: look.pick(0.0, 14.0),
                rest,
                hover_fill,
                pressed_fill,
                top_border: look.pick(Some(hairline), None),
                full_border: None,
                pad: look.pick([2.0, 9.0, 4.0, 9.0], [10.0, 8.0, 12.0, 8.0]),
                min_width: 0.0,
                height: None,
                ink: look.ink,
                content,
                enabled: true,
                over: false,
                pressed: false,
                on_click: None,
            })),
        }
    }

    pub fn pill(look: &Look, label: impl Into<String>, bg: Option<Brush>) -> Self {
        let rest = bg.unwrap_or_else(|| {
            look.pick(Brush::Solid(Color32::TRANSPARENT), Brush::Solid(look.ink_a(0x2E)))
        });
        let pill_edge = look.pick(Some(look.ink_a(0x4D)), None);
        Self {
            inner: Arc::new(Mutex::new(NotchButtonInner {
                kind: NotchButtonKind::Pill,
                pressed_scale: 0.94,
                corner_radius: look.pick(3.0, 13.0),
                rest: rest.clone(),
                hover_fill: rest.clone(),
                pressed_fill: rest,
                top_border: None,
                full_border: pill_edge,
                pad: [12.0, 0.0, 12.0, 0.0],
                min_width: 54.0,
                height: Some(26.0),
                ink: look.ink,
                content: NotchButtonContent::Label(label.into()),
                enabled: true,
                over: false,
                pressed: false,
                on_click: None,
            })),
        }
    }

    pub fn set_on_click(&self, cb: Option<ClickCallback>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_click = cb;
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.enabled = enabled;
        if !enabled {
            g.pressed = false;
        }
    }

    pub fn set_rest(&self, rest: Brush) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).rest = rest;
    }

    /// Colour of the icon or label (`Foreground`); the caller marks the node dirty.
    pub fn set_ink(&self, ink: Color32) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).ink = ink;
    }

    pub fn set_content(&self, content: NotchButtonContent) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).content = content;
    }

    pub fn set_label(&self, label: impl Into<String>) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).content =
            NotchButtonContent::Label(label.into());
    }

    pub fn pointer_enter(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).over = true;
    }

    pub fn pointer_exit(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).over = false;
    }

    pub fn pointer_down(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.enabled {
            g.pressed = true;
        }
    }

    pub fn pointer_up(&self, inside_bounds: bool) -> bool {
        let cb = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.pressed {
                return false;
            }
            g.pressed = false;
            if inside_bounds && g.enabled {
                g.on_click.clone()
            } else {
                None
            }
        };
        if let Some(f) = cb {
            f();
            true
        } else {
            false
        }
    }

    pub fn pointer_capture_lost(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).pressed = false;
    }

    pub fn state_snapshot(&self) -> (NotchButtonKind, f32, f32, f32, bool, bool, bool) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let opacity = if g.kind == NotchButtonKind::Pill && g.over {
            0.82
        } else {
            1.0
        };
        (
            g.kind,
            g.corner_radius,
            g.pressed_scale,
            opacity,
            g.enabled,
            g.over,
            g.pressed,
        )
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let button_opacity = if g.kind == NotchButtonKind::Pill && g.over {
            0.82_f32
        } else {
            1.0_f32
        };

        let pushed_button_layer = button_opacity < 0.999;
        if pushed_button_layer {
            list.push(DisplayCommand::PushLayer {
                opacity: button_opacity,
                transform: Affine2D::IDENTITY,
            });
        }

        let bg = if g.kind == NotchButtonKind::Pill {
            g.rest.clone()
        } else if g.pressed {
            g.pressed_fill.clone()
        } else if g.over {
            g.hover_fill.clone()
        } else {
            g.rest.clone()
        };

        list.push(DisplayCommand::FillRoundedRect {
            rect: bounds,
            radii: [g.corner_radius; 4],
            brush: bg,
            shadow: None,
        });

        if let Some(border_color) = g.full_border {
            list.push(DisplayCommand::StrokeRoundedRect {
                rect: bounds,
                radii: [g.corner_radius; 4],
                brush: Brush::Solid(border_color),
                width: 1.0,
            });
        }
        if let Some(top_color) = g.top_border {
            list.push(DisplayCommand::DrawLine {
                p0: [bounds.x, bounds.y + 0.5],
                p1: [bounds.right(), bounds.y + 0.5],
                brush: Brush::Solid(top_color),
                width: 1.0,
                cap: crate::display_list::LineCap::Butt,
            });
        }

        let child_opacity = if g.enabled { 1.0 } else { 0.3 };
        let cx = bounds.x + bounds.width * 0.5;
        let cy = bounds.y + bounds.height * 0.5;
        let child_transform = if g.pressed {
            Affine2D::translate(cx, cy)
                * Affine2D::scale(g.pressed_scale, g.pressed_scale)
                * Affine2D::translate(-cx, -cy)
        } else {
            Affine2D::IDENTITY
        };
        let pushed_child = child_opacity < 0.999 || g.pressed;
        if pushed_child {
            list.push(DisplayCommand::PushLayer {
                opacity: child_opacity,
                transform: child_transform,
            });
        }

        let content_rect = Rect::new(
            bounds.x + g.pad[0],
            bounds.y + g.pad[1],
            (bounds.width - g.pad[0] - g.pad[2]).max(0.0),
            (bounds.height - g.pad[1] - g.pad[3]).max(0.0),
        );

        match &g.content {
            NotchButtonContent::None => {}
            NotchButtonContent::Label(label) => {
                let style = TextStyle {
                    font_family: "sans".to_string(),
                    font_size: 12.0,
                    weight: 600,
                    color: g.ink,
                    align: if g.kind == NotchButtonKind::Row {
                        TextAlign::Start
                    } else {
                        TextAlign::Center
                    },
                    ..TextStyle::default()
                };
                let laid = text.layout_text(label, &style, Some(content_rect.width));
                let ox = if g.kind == NotchButtonKind::Row {
                    content_rect.x
                } else {
                    content_rect.x + ((content_rect.width - laid.width) * 0.5).max(0.0)
                };
                let oy = content_rect.y + ((content_rect.height - laid.height) * 0.5).max(0.0);
                for batch in &laid.runs {
                    let glyphs = batch
                        .glyphs
                        .iter()
                        .map(|gl| crate::display_list::PositionedGlyph {
                            glyph_key: gl.glyph_key,
                            x: ox + gl.x,
                            y: oy + gl.y,
                        })
                        .collect();
                    list.push(DisplayCommand::DrawGlyphRun {
                        color: batch.color,
                        glyphs,
                    });
                }
            }
            NotchButtonContent::Icon(ch, size) => {
                let mut s = String::with_capacity(4);
                s.push(*ch);
                let style = TextStyle {
                    font_family: "icons".to_string(),
                    font_size: *size,
                    color: g.ink,
                    ..TextStyle::default()
                };
                let laid = text.layout_text(&s, &style, None);
                let ox = content_rect.x + ((content_rect.width - laid.width) * 0.5).max(0.0);
                let oy = content_rect.y + ((content_rect.height - laid.height) * 0.5).max(0.0);
                for batch in &laid.runs {
                    let glyphs = batch
                        .glyphs
                        .iter()
                        .map(|gl| crate::display_list::PositionedGlyph {
                            glyph_key: gl.glyph_key,
                            x: ox + gl.x,
                            y: oy + gl.y,
                        })
                        .collect();
                    list.push(DisplayCommand::DrawGlyphRun {
                        color: batch.color,
                        glyphs,
                    });
                }
            }
        }

        if pushed_child {
            list.push(DisplayCommand::PopLayer);
        }
        if pushed_button_layer {
            list.push(DisplayCommand::PopLayer);
        }
    }
}

impl CustomControl for NotchButton {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (cw, ch) = match &g.content {
            NotchButtonContent::None => (0.0, 0.0),
            NotchButtonContent::Label(label) => {
                let style = TextStyle {
                    font_family: "sans".to_string(),
                    font_size: 12.0,
                    weight: 600,
                    ..TextStyle::default()
                };
                text.measure_text(label, &style, None)
            }
            NotchButtonContent::Icon(_, size) => (*size, *size),
        };
        let w = (cw + g.pad[0] + g.pad[2]).max(g.min_width);
        let h = g.height.unwrap_or(ch + g.pad[1] + g.pad[3]).max(16.0);
        taffy::Size {
            width: known.width.unwrap_or(w),
            height: known.height.unwrap_or(h),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        NotchButton::paint(self, bounds, list, text);
    }
}

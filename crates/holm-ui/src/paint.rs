//! Drawing the widgets with `vello_cpu` (the painter of `docs/prototype-results.md`), headless into a pixmap.
//! Only the measures of step 4 are drawn here; colours per design are `look.md`'s and come in as arguments.

use crate::pointer::State;
use crate::widgets::{self, BatteryFill, Rgb, rgb};
use holm_view::design::fixed;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, BezPath, Rect, RoundedRect, Shape};
use vello_cpu::{Pixmap, RenderContext};

/// The colours a widget takes from the design.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub surface: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
}

fn rgba(c: Rgb, a: u8) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, a)
}

/// A drawing surface at `scale` device pixels per layout pixel.
pub struct Canvas {
    pub(crate) ctx: RenderContext,
}

impl Canvas {
    /// `width` and `height` are layout pixels; the pixmap is `scale` times larger.
    pub fn new(width: u16, height: u16, scale: f64, background: Rgb) -> Self {
        let (width, height) = (
            (width as f64 * scale) as u16,
            (height as f64 * scale) as u16,
        );
        let mut ctx = RenderContext::new(width, height);
        ctx.set_paint(rgba(background, 0xFF));
        ctx.fill_rect(&Rect::new(0.0, 0.0, width as f64, height as f64));
        ctx.set_transform(Affine::scale(scale));
        Self { ctx }
    }

    fn fill(&mut self, shape: &impl Shape, c: Rgb, a: u8) {
        self.ctx.set_paint(rgba(c, a));
        self.ctx.fill_path(&shape.to_path(0.05));
    }

    /// A notch button (DSN-033) at `(x, y)`, 32×32, with its content (a square glyph stand-in) scaled when pressed.
    pub fn notch_button(&mut self, x: f64, y: f64, state: State, p: &Palette) {
        let (rest, hover, pressed) = widgets::BUTTON_INK;
        let (a, scale) = match state {
            State::Hover | State::Pressed { inside: false } => (hover, 1.0),
            State::Pressed { inside: true } => (pressed, widgets::PRESSED_BUTTON as f64),
            _ => (rest, 1.0),
        };
        if a > 0 {
            self.fill(&RoundedRect::new(x, y, x + 32.0, y + 32.0, 8.0), p.ink, a);
        }
        let h = 7.0 * scale;
        let alpha = if state == State::Disabled { 0x4D } else { 0xFF };
        self.fill(
            &RoundedRect::new(x + 16.0 - h, y + 16.0 - h, x + 16.0 + h, y + 16.0 + h, 2.0),
            p.ink,
            alpha,
        );
    }

    #[allow(clippy::too_many_arguments)] // the measures of one slider; a struct would only rename them
    /// A slider (DSN-034): 16 px control, bar 4 px (7 px when `active`), empty part ink `38`.
    pub fn slider(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        v: f32,
        active: bool,
        fill: Option<Rgb>,
        p: &Palette,
    ) {
        let t = if active { 7.0 } else { 4.0 };
        let top = y + (16.0 - t) / 2.0;
        self.fill(
            &RoundedRect::new(x, top, x + width, top + t, t / 2.0),
            p.ink,
            0x38,
        );
        let len = widgets::slider_fill(v, width as f32, t as f32) as f64;
        if len > 0.0 {
            self.fill(
                &RoundedRect::new(x, top, x + len, top + t, t / 2.0),
                fill.unwrap_or(p.ink),
                0xFF,
            );
        }
    }

    /// A Classic switch (DSN-035): 40×24, 20 px knob; `t` is the slide from 0 (off) to 1 (on).
    pub fn classic_switch(&mut self, x: f64, y: f64, t: f64, p: &Palette) {
        let off = rgb(fixed::SWITCH_OFF);
        let track = if t >= 0.5 { p.accent } else { off };
        self.fill(
            &RoundedRect::new(x, y, x + 40.0, y + 24.0, 12.0),
            track,
            0xFF,
        );
        let cx = x + 12.0 + 16.0 * t;
        let knob = widgets::classic_knob(p.accent);
        self.fill(
            &vello_cpu::kurbo::Circle::new((cx, y + 12.0), 10.0),
            knob,
            0xFF,
        );
    }

    /// The battery symbol (DSN-036), 25×12.
    pub fn battery(&mut self, x: f64, y: f64, pct: f32, charging: bool, p: &Palette) {
        let outline = RoundedRect::new(x + 0.5, y + 0.5, x + 21.5, y + 11.5, 3.2);
        self.ctx.set_paint(rgba(p.ink, 0x73));
        self.ctx.set_stroke(vello_cpu::kurbo::Stroke::new(1.0));
        self.ctx.stroke_path(&outline.to_path(0.05));
        self.fill(
            &RoundedRect::new(x + 22.0, y + 4.0, x + 23.8, y + 8.0, 0.9),
            p.ink,
            0x73,
        );
        let (kind, len) = widgets::battery(pct, charging);
        let colour = match kind {
            BatteryFill::Charging => rgb(fixed::GREEN),
            BatteryFill::Low => rgb(fixed::RED),
            BatteryFill::Ink => p.ink,
        };
        self.fill(
            &RoundedRect::new(x + 2.0, y + 2.0, x + 2.0 + len as f64, y + 10.0, 1.6),
            colour,
            0xFF,
        );
        if charging {
            // shortcut: a plain bolt shape, the chapter's bolt path is not in docs/ (findings-pkg-3-3.md).
            let mut b = BezPath::new();
            for (i, (px, py)) in [
                (12.5, 1.0),
                (7.5, 6.5),
                (10.5, 6.5),
                (9.5, 11.0),
                (14.5, 5.5),
                (11.5, 5.5),
            ]
            .into_iter()
            .enumerate()
            {
                if i == 0 {
                    b.move_to((x + px, y + py))
                } else {
                    b.line_to((x + px, y + py))
                }
            }
            b.close_path();
            self.ctx.set_paint(rgba(widgets::BLACK, 0xFF));
            self.ctx
                .set_stroke(vello_cpu::kurbo::Stroke::new(0.9 * 2.0));
            self.ctx.stroke_path(&b);
            self.fill(&b, widgets::WHITE, 0xFF);
        }
    }

    /// The equaliser (DSN-037): four bars 3×14 growing from their middle; `heights` 0..1.
    pub fn equaliser(&mut self, x: f64, y: f64, heights: [f32; 4], p: &Palette) {
        for (i, h) in heights.iter().enumerate() {
            let h = 14.0 * *h as f64;
            let bx = x + i as f64 * 5.0;
            self.fill(
                &RoundedRect::new(bx, y + 7.0 - h / 2.0, bx + 3.0, y + 7.0 + h / 2.0, 1.5),
                p.ink,
                0xFF,
            );
        }
    }

    /// A Holm window main button (DSN-041), at least 32 px high, in the accent colour.
    pub fn main_button(&mut self, x: f64, y: f64, width: f64, hover: bool, p: &Palette) {
        let a = if hover { 0xD1 } else { 0xFF };
        self.fill(
            &RoundedRect::new(x, y, x + width, y + 32.0, 8.0),
            p.accent,
            a,
        );
        // Stand-in for the label: a bar in the "on accent" colour where the text goes.
        self.fill(
            &RoundedRect::new(x + 14.0, y + 13.0, x + width - 14.0, y + 19.0, 3.0),
            widgets::on_accent(p.accent),
            0xFF,
        );
    }

    /// The focus ring (7.3): 2 px accent outside a control with its corners plus 2.
    pub fn focus_ring(&mut self, r: Rect, radius: f64, p: &Palette) {
        let o = RoundedRect::new(r.x0 - 3.0, r.y0 - 3.0, r.x1 + 3.0, r.y1 + 3.0, radius + 2.0);
        self.ctx.set_paint(rgba(p.accent, 0xFF));
        self.ctx.set_stroke(vello_cpu::kurbo::Stroke::new(2.0));
        self.ctx.stroke_path(&o.to_path(0.05));
    }

    pub fn finish(mut self) -> Pixmap {
        let mut pix = Pixmap::new(self.ctx.width(), self.ctx.height());
        self.ctx.flush();
        self.ctx.render(&mut pix, &mut vello_cpu::Resources::new());
        pix
    }
}

/// The widget sheet of the self-test: every widget of this module in its states, on the given palette.
pub fn widget_sheet(p: &Palette) -> Pixmap {
    let mut c = Canvas::new(560, 240, 2.0, p.surface);
    for (i, s) in [
        State::Idle,
        State::Hover,
        State::Pressed { inside: true },
        State::Disabled,
    ]
    .into_iter()
    .enumerate()
    {
        c.notch_button(8.0 + 40.0 * i as f64, 8.0, s, p);
    }
    c.focus_ring(Rect::new(168.0, 8.0, 200.0, 40.0), 8.0, p);
    c.notch_button(168.0, 8.0, State::Idle, p);
    c.slider(8.0, 52.0, 100.0, 0.25, false, None, p);
    c.slider(120.0, 52.0, 100.0, 0.6, true, Some(p.accent), p);
    c.slider(232.0, 52.0, 100.0, 0.0, false, None, p);
    c.classic_switch(8.0, 76.0, 0.0, p);
    c.classic_switch(56.0, 76.0, 1.0, p);
    c.battery(8.0, 108.0, 20.0, false, p);
    c.battery(40.0, 108.0, 21.0, false, p);
    c.battery(72.0, 108.0, 5.0, true, p);
    c.battery(104.0, 108.0, 100.0, false, p);
    c.equaliser(8.0, 124.0, widgets::EQ_STILL, p);
    c.main_button(8.0, 144.0, 96.0, false, p);
    c.main_button(112.0, 144.0, 96.0, true, p);
    c.finish()
}

/// A `motion.md` outline as a path, arcs turned into curves.
pub fn outline_path(cmds: &[holm_view::motion::Cmd]) -> BezPath {
    use holm_view::motion::Cmd;
    use vello_cpu::kurbo::{Arc, Point, SvgArc, Vec2};
    let mut p = BezPath::new();
    let mut at = Point::ZERO;
    for c in cmds {
        match *c {
            Cmd::Move(x, y) => p.move_to((x, y)),
            Cmd::Line(x, y) => p.line_to((x, y)),
            Cmd::Arc { r, x, y, cw } => {
                let arc = SvgArc {
                    from: at,
                    to: Point::new(x, y),
                    radii: Vec2::new(r, r),
                    x_rotation: 0.0,
                    large_arc: false,
                    sweep: cw,
                };
                match Arc::from_svg_arc(&arc) {
                    Some(a) => a.to_cubic_beziers(0.05, |p1, p2, p3| p.curve_to(p1, p2, p3)),
                    None => p.line_to((x, y)),
                }
            }
        }
        at = match *c {
            Cmd::Move(x, y) | Cmd::Line(x, y) | Cmd::Arc { x, y, .. } => Point::new(x, y),
        };
    }
    p.close_path();
    p
}

/// The notch buffer of `overlay-window.md` step 3: `width` by `height` device px, the shape's outline around `notch_x`
/// (buffer px) at `scale` device px per shape px, black, as premultiplied BGRA for both presenters.
pub fn notch_buffer(
    shape: &holm_view::motion::Shape,
    notch_x: f64,
    scale: f64,
    width: u16,
    height: u16,
) -> Vec<u8> {
    let (o, _) = holm_view::motion::outline(
        shape.w,
        shape.h,
        shape.radius,
        shape.ear,
        0.0,
        shape.lean,
        1.0,
    );
    let mut ctx = RenderContext::new(width.max(1), height.max(1));
    ctx.set_transform(Affine::translate((notch_x, 0.0)) * Affine::scale(scale));
    ctx.set_paint(AlphaColor::from_rgba8(0, 0, 0, 255));
    ctx.fill_path(&outline_path(&o));
    let mut pix = Pixmap::new(width.max(1), height.max(1));
    ctx.flush();
    ctx.render(&mut pix, &mut vello_cpu::Resources::new());
    let mut v = pix.data_as_u8_slice().to_vec();
    for px in v.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC: Palette = Palette {
        surface: 0x000000,
        ink: 0xFFFFFF,
        accent: 0x0A84FF,
    };
    const NEON: Palette = Palette {
        surface: 0x05060A,
        ink: 0xE6FBFF,
        accent: 0x00F0FF,
    };

    fn px(p: &Pixmap, x: u16, y: u16) -> (u8, u8, u8) {
        let c = p.sample(x, y);
        (c.r, c.g, c.b)
    }

    /// T9: animations off, two frames of the equaliser are identical.
    #[test]
    fn t9_equaliser_frames_identical() {
        let frame = || {
            let mut c = Canvas::new(40, 40, 2.0, 0);
            c.equaliser(1.0, 1.0, widgets::EQ_STILL, &CLASSIC);
            c.finish().data_as_u8_slice().to_vec()
        };
        assert_eq!(frame(), frame());
    }

    /// T8 on pixels: the 20 % battery is red, the 21 % one ink, charging green.
    #[test]
    fn t8_battery_pixels() {
        let sheet = widget_sheet(&CLASSIC);
        assert_eq!(px(&sheet, 2 * 11, 2 * 114), (0xFF, 0x45, 0x3A));
        assert_eq!(px(&sheet, 2 * 43, 2 * 114), (0xFF, 0xFF, 0xFF));
        assert_eq!(px(&sheet, 2 * 75, 2 * 114 + 1), (0x30, 0xD1, 0x58));
    }

    /// T11 on pixels: Neon's main button is cyan with near-black text.
    #[test]
    fn t11_neon_main_button() {
        let sheet = widget_sheet(&NEON);
        assert_eq!(px(&sheet, 2 * 20, 2 * 150), (0x00, 0xF0, 0xFF));
        assert_eq!(px(&sheet, 2 * 50, 2 * 160), (0x0B, 0x0B, 0x0C));
    }

    /// The self-test pictures: written as PNG when `HOLM_UI_PICTURES` names a folder.
    #[test]
    fn selftest_pictures() {
        for (name, p) in [("widgets-classic", CLASSIC), ("widgets-neon", NEON)] {
            let png = widget_sheet(&p).into_png().expect("png");
            assert!(png.starts_with(b"\x89PNG"));
            if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
                std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), png)
                    .unwrap();
            }
        }
    }

    #[test]
    fn notch_buffer_is_premultiplied_bgra_around_notch_x() {
        let shape = holm_view::motion::Shape {
            w: 150.0,
            h: 30.0,
            radius: 15.0,
            ear: 10.0,
            scale: 1.0,
            lean: 0.0,
        };
        let v = super::notch_buffer(&shape, 100.0, 1.0, 200, 40);
        assert_eq!(v.len(), 200 * 40 * 4);
        let at = |x: usize, y: usize| &v[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4];
        assert_eq!(at(100, 10), [0, 0, 0, 255], "black and opaque inside");
        assert_eq!(at(2, 35)[3], 0, "see-through outside");
    }
}

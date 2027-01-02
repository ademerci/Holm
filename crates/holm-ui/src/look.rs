//! Drawing a design (`look.md` S1 step 2, S6 step 1, S10 step 2): the fill, the edge and the tile of the Design
//! page with the surface details of Blueprint, Margin Notes, Command Deck and the Dot Matrix grid. Prism Glass and
//! Aero artwork and text are gaps (`docs/findings-pkg-3-4.md`); text is a stand-in bar as in `paint.rs`.

use crate::paint::Canvas;
use crate::widgets::rgb;
use holm_view::design::{Argb, Artwork, Colours, Design, FillKind, Layout, alpha};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{BezPath, Circle, Rect, RoundedRect, RoundedRectRadii, Shape, Stroke};
use vello_cpu::peniko::{ColorStop, Gradient};

fn colour(c: Argb) -> AlphaColor<Srgb> {
    let v = rgb(c);
    AlphaColor::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, alpha(c))
}

/// The tile of DSN-002: 132×84 plus 10 px free space to the right and below.
pub const TILE: (f64, f64) = (132.0, 84.0);

impl Canvas {
    fn paint_fill(&mut self, d: &Design, r: Rect) {
        let stops: Vec<ColorStop> = d
            .stops()
            .iter()
            .map(|&(p, c)| ColorStop::from((p, colour(c))))
            .collect();
        if stops.len() == 1 {
            self.ctx.set_paint(colour(d.fill[0]));
            return;
        }
        let g = match d.kind {
            FillKind::Vertical => Gradient::new_linear((r.x0, r.y0), (r.x0, r.y1)),
            FillKind::Diagonal => Gradient::new_linear((r.x0, r.y0), (r.x1, r.y1)),
            // Centred at 50 % / 15 %, starting at 200° (0° is twelve o'clock, clockwise; kurbo's 0 is +x).
            FillKind::Conic => {
                let a = (200.0f32 - 90.0).to_radians();
                Gradient::new_sweep(
                    (r.x0 + r.width() * 0.5, r.y0 + r.height() * 0.15),
                    a,
                    a + std::f32::consts::TAU,
                )
            }
        };
        self.ctx.set_paint(g.with_stops(&stops[..]));
    }

    fn shape(&mut self, s: &impl Shape, c: Argb) {
        self.ctx.set_paint(colour(c));
        self.ctx.fill_path(&s.to_path(0.05));
    }

    fn line(&mut self, s: &impl Shape, c: Argb, w: f64) {
        self.ctx.set_paint(colour(c));
        self.ctx.set_stroke(Stroke::new(w));
        self.ctx.stroke_path(&s.to_path(0.05));
    }

    /// Surface details (DSN-014 grid, DSN-015) on a tile, clipped to `clip`.
    fn tile_details(&mut self, d: &Design, c: &Colours, r: Rect, clip: &BezPath) {
        self.ctx.push_clip_layer(clip);
        let ink = |a| holm_view::design::with_alpha(d.ink, a);
        let accent90 = holm_view::design::with_alpha(c.accent, 0x90);
        match d.artwork {
            Some(Artwork::DotMatrix) => {
                let mut y = r.y0 + 2.5;
                while y < r.y1 {
                    let mut x = r.x0 + 2.5;
                    while x < r.x1 {
                        self.shape(&Circle::new((x, y), 0.6), ink(0x30));
                        x += 5.0;
                    }
                    y += 5.0;
                }
            }
            Some(Artwork::Blueprint) => {
                for (step, a) in [(8.0, 0x0E), (32.0, 0x25)] {
                    let mut x = r.x0 + step;
                    while x < r.x1 {
                        self.shape(&Rect::new(x, r.y0, x + 1.0, r.y1), ink(a));
                        x += step;
                    }
                    let mut y = r.y0 + step;
                    while y < r.y1 {
                        self.shape(&Rect::new(r.x0, y, r.x1, y + 1.0), ink(a));
                        y += step;
                    }
                }
            }
            Some(Artwork::MarginNotes) => {
                for x in [5.5, 8.5] {
                    self.shape(
                        &Rect::new(r.x0 + x - 0.5, r.y0, r.x0 + x + 0.5, r.y1),
                        accent90,
                    );
                }
            }
            Some(Artwork::CommandDeck) => {
                let x = r.x1 - 5.5 - 15.0;
                let mut gt = BezPath::new();
                gt.move_to((x, r.y0 + 4.0));
                gt.line_to((x + 3.0, r.y0 + 7.0));
                gt.line_to((x, r.y0 + 10.0));
                self.line(&gt, accent90, 1.0);
                self.shape(
                    &Rect::new(x + 6.0, r.y0 + 8.0, x + 12.0, r.y0 + 10.0),
                    accent90,
                );
            }
            _ => {}
        }
        self.ctx.pop_layer();
    }

    /// One tile of the Design page (*Drawing measures* DSN-002), `marked` with the running accent.
    pub fn design_tile(&mut self, x: f64, y: f64, d: &Design, marked: Option<Argb>) {
        let c = Colours::of(d);
        let (w, h) = TILE;
        let r = Rect::new(x, y, x + w, y + h);
        let corner = d.corners.min(12.0) as f64;
        let body = RoundedRect::from_rect(r, corner);
        self.shape(&body, c.panel_opaque);
        self.tile_details(d, &c, r, &body.to_path(0.05));
        // The small notch, 64×16 at the top centre.
        let bottom = if d.layout == Layout::Classic {
            8.0
        } else {
            3.0
        };
        let n = Rect::new(x + (w - 64.0) / 2.0, y, x + (w + 64.0) / 2.0, y + 16.0);
        let notch = RoundedRect::from_rect(n, RoundedRectRadii::new(0.0, 0.0, bottom, bottom))
            .to_path(0.05);
        self.paint_fill(d, n);
        self.ctx.fill_path(&notch);
        if let Some((e, width)) = d.edge_line() {
            let width = width.min(2.0) as f64;
            self.ctx.push_clip_layer(&notch);
            self.line(&notch, e, 2.0 * width);
            self.ctx.pop_layer();
        }
        // Name 13 px, 10 px from the side, with the accent bar 18×4 5 px under it; the pair ends 9 px above the
        // bottom (reading of DSN-002, docs/findings-pkg-3-4.md). The name is a stand-in bar.
        let bar_y = y + h - 9.0 - 4.0;
        self.shape(
            &RoundedRect::new(x + 10.0, bar_y, x + 28.0, bar_y + 4.0, 2.0),
            c.accent,
        );
        let name_w = (d.name.chars().count() as f64 * 7.0).min(w - 20.0);
        let name_y = bar_y - 5.0 - 10.0;
        self.shape(
            &RoundedRect::new(x + 10.0, name_y, x + 10.0 + name_w, name_y + 10.0, 2.0),
            c.ink,
        );
        match marked {
            Some(a) => self.line(
                &RoundedRect::from_rect(r.inset(1.25), corner + 1.25),
                a,
                2.5,
            ),
            None => self.line(
                &RoundedRect::from_rect(r.inset(0.5), corner),
                c.window_edge,
                1.0,
            ),
        }
    }
}

/// The 25 built-in tiles in a 5×5 grid on `page`, the first one marked in `accent`.
pub fn tile_sheet(designs: &[Design], page: Argb, accent: Argb) -> vello_cpu::Pixmap {
    let (w, h) = (TILE.0 + 10.0, TILE.1 + 10.0);
    let rows = designs.len().div_ceil(5) as f64;
    let mut c = Canvas::new(
        (10.0 + 5.0 * w) as u16,
        (10.0 + rows * h) as u16,
        2.0,
        rgb(page),
    );
    for (i, d) in designs.iter().enumerate() {
        let (col, row) = ((i % 5) as f64, (i / 5) as f64);
        c.design_tile(
            10.0 + col * w,
            10.0 + row * h,
            d,
            (i == 0).then_some(accent),
        );
    }
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_view::design::{Icon, builtin, builtins, fixed};

    fn px(p: &vello_cpu::Pixmap, x: u16, y: u16) -> (u8, u8, u8) {
        let c = p.sample(x, y);
        (c.r, c.g, c.b)
    }

    /// DSN-040, SRV-022: every used code point is in the bundled icon font.
    #[test]
    fn every_used_icon_is_in_the_font() {
        let mut f = crate::fonts::Fonts::default();
        let font = crate::fonts::BUILT_IN
            .iter()
            .find(|b| b.0 == "HolmIcons.ttf")
            .expect("icon font")
            .1;
        for i in Icon::ALL {
            let l = f.layout(&i.char().to_string(), "Holm Icons", 16.0);
            let g = crate::fonts::glyphs(&l);
            assert!(
                g.len() == 1 && g[0].font == font && g[0].glyph != 0,
                "{i:?} missing in HolmIcons.ttf"
            );
        }
    }

    /// S4 step 5, DSN-011: no colour literal and no colour constructor with number arguments in `holm-ui`.
    #[test]
    fn no_colour_literal_in_holm_ui() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            for (at, _) in code.match_indices("0x") {
                let hex = code[at + 2..]
                    .chars()
                    .take_while(|c| c.is_ascii_hexdigit() || *c == '_');
                assert!(
                    hex.filter(|c| *c != '_').count() < 6,
                    "colour literal in {}",
                    path.display()
                );
            }
            for (at, _) in code.match_indices("from_rgba8(") {
                let arg = code[at + 11..].trim_start();
                assert!(
                    !arg.starts_with(|c: char| c.is_ascii_digit()),
                    "colour constructor in {}",
                    path.display()
                );
            }
        }
    }

    /// DSN-002 tile on pixels: the panel, the notch fill and the marked border in the running accent.
    #[test]
    fn tile_pixels() {
        let d = builtin("paper").unwrap();
        let mut c = Canvas::new(160, 110, 1.0, rgb(fixed::BLACK));
        c.design_tile(10.0, 10.0, &d, Some(0xFF0A_84FF));
        let p = c.finish();
        assert_eq!(px(&p, 20, 60), (0xFB, 0xF8, 0xF2), "opaque panel");
        assert_eq!(px(&p, 76, 14), (0xFB, 0xF8, 0xF2), "paper notch fill");
        assert_eq!(px(&p, 76, 9), (0x0A, 0x84, 0xFF), "marked border");
        let n = builtin("neon").unwrap();
        let mut c = Canvas::new(160, 110, 1.0, rgb(fixed::BLACK));
        c.design_tile(10.0, 10.0, &n, None);
        let p = c.finish();
        assert_eq!(
            px(&p, 76, 25),
            (0xFF, 0x2B, 0xD6),
            "neon edge inside the notch outline"
        );
    }

    /// The self-test picture of this package: every built-in tile, written when `HOLM_UI_PICTURES` names a folder.
    #[test]
    fn selftest_tiles() {
        let png = tile_sheet(&builtins(), fixed::BLACK, 0xFF0A_84FF)
            .into_png()
            .expect("png");
        assert!(png.starts_with(b"\x89PNG"));
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            std::fs::write(std::path::Path::new(&dir).join("design-tiles.png"), png).unwrap();
        }
    }
}

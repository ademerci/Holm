//! Candidate 1 of prototype.md part D: the shell's `Painter` drawn with `vello_cpu`, text shaped by
//! `parley`. `pictures` writes the capture-free pictures of part A (closed, closed-neon, p5, p7, report).
//! `tiny-skia` (the path fallback of crates.md) is not built: every path of the pieces draws with vello_cpu.
#[path = "../../shell/src/painter.rs"]
pub mod painter;

use painter::{Brush, Glyph, Path, Picture, Rgba, Seg};
use parley::{FontContext, Layout, LayoutContext, PositionedLayoutItem, StyleProperty};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::kurbo::{Affine, BezPath, Rect, Shape, Stroke};
use vello_cpu::peniko::{Blob, FontData, Gradient, ImageAlphaType, ImageSampler};
use vello_cpu::{Image, ImageSource, PixelMetadata, Pixmap, RenderContext, Resources};

pub use painter::Painter;

pub const BACKEND: &str = "vello_cpu 0.5.0 (parley 0.14.0)";

pub struct VelloPainter {
    ctx: RenderContext,
    res: Resources,
    // Keyed by the font bytes' address and length: callers pass the same slice for the same font.
    fonts: HashMap<(usize, usize), FontData>,
    frame: Vec<u32>,
}

impl Default for VelloPainter {
    fn default() -> Self {
        Self { ctx: RenderContext::new(1, 1), res: Resources::new(), fonts: HashMap::new(), frame: Vec::new() }
    }
}

fn color(c: Rgba) -> AlphaColor<Srgb> {
    // The trait's colours are premultiplied; peniko takes straight alpha.
    let a = c[3];
    let un = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
    AlphaColor::from_rgba8(un(c[0]), un(c[1]), un(c[2]), a)
}

fn bez(p: &Path) -> BezPath {
    let mut b = BezPath::new();
    let f = |v: f32| v as f64;
    for s in &p.0 {
        match *s {
            Seg::MoveTo(x, y) => b.move_to((f(x), f(y))),
            Seg::LineTo(x, y) => b.line_to((f(x), f(y))),
            Seg::QuadTo(a, c, x, y) => b.quad_to((f(a), f(c)), (f(x), f(y))),
            Seg::CubicTo(a, c, d, e, x, y) => b.curve_to((f(a), f(c)), (f(d), f(e)), (f(x), f(y))),
            Seg::Close => b.close_path(),
        }
    }
    b
}

impl VelloPainter {
    fn set_brush(&mut self, brush: &Brush) {
        match brush {
            Brush::Solid(c) => self.ctx.set_paint(color(*c)),
            Brush::Linear { start, end, stops } => {
                let stops: Vec<(f32, AlphaColor<Srgb>)> = stops.iter().map(|(t, c)| (*t, color(*c))).collect();
                let g = Gradient::new_linear((start.0 as f64, start.1 as f64), (end.0 as f64, end.1 as f64))
                    .with_stops(stops.as_slice());
                self.ctx.set_paint(g);
            }
        }
    }

    fn blur(sigma: f32) -> Filter {
        Filter::from_primitive(FilterPrimitive::GaussianBlur {
            std_deviation_x: sigma,
            std_deviation_y: sigma,
            edge_mode: EdgeMode::None,
        })
    }
}

impl Painter for VelloPainter {
    fn begin(&mut self, width: u32, height: u32) {
        if (self.ctx.width() as u32, self.ctx.height() as u32) != (width, height) {
            self.ctx = RenderContext::new(width as u16, height as u16);
        } else {
            self.ctx.reset();
        }
    }
    fn fill_path(&mut self, path: &Path, brush: &Brush) {
        self.set_brush(brush);
        self.ctx.fill_path(&bez(path));
    }
    fn stroke_path(&mut self, path: &Path, width: f32, brush: &Brush) {
        self.set_brush(brush);
        self.ctx.set_stroke(Stroke::new(width as f64));
        self.ctx.stroke_path(&bez(path));
    }
    fn shadow(&mut self, path: &Path, blur: f32, offset: (f32, f32), c: Rgba, inward: bool) {
        // `blur` is the radius as Avalonia's BoxShadow gives it; the Gaussian's sigma is half of it.
        self.ctx.push_filter_layer(Self::blur(blur / 2.0));
        self.ctx.set_paint(color(c));
        self.ctx.set_transform(Affine::translate((offset.0 as f64, offset.1 as f64)));
        let mut p = bez(path);
        if inward {
            // Everything outside the path, blurred inward; the caller clips to the path.
            let (w, h) = (self.ctx.width() as f64, self.ctx.height() as f64);
            let mut outside = Rect::new(-w, -h, 2.0 * w, 2.0 * h).to_path(0.1);
            outside.extend(p);
            p = outside;
            self.ctx.set_fill_rule(vello_cpu::peniko::Fill::EvenOdd);
        }
        self.ctx.fill_path(&p);
        self.ctx.set_fill_rule(vello_cpu::peniko::Fill::NonZero);
        self.ctx.reset_transform();
        self.ctx.pop_layer();
    }
    fn glyphs(&mut self, font: &[u8], size: f32, glyphs: &[Glyph], brush: &Brush) {
        // shortcut: collection index 0 only (the trait passes bytes); add the index if a .ttc font is ever used.
        let key = (font.as_ptr() as usize, font.len());
        let font = self
            .fonts
            .entry(key)
            .or_insert_with(|| FontData::new(Blob::new(Arc::new(font.to_vec())), 0))
            .clone();
        self.set_brush(brush);
        let run = glyphs.iter().map(|g| vello_cpu::Glyph { id: g.id, x: g.x, y: g.y });
        let _ = self.ctx.glyph_run(&mut self.res, &font).font_size(size).hint(false).fill_glyphs(run);
    }
    fn picture(&mut self, pic: &Picture, x: f32, y: f32, width: f32, height: f32) {
        let meta = PixelMetadata { may_have_transparency: true, alpha_type: ImageAlphaType::AlphaPremultiplied };
        let pixmap = Pixmap::from_parts(pic.pixels.to_vec(), pic.width as u16, pic.height as u16, meta);
        let image = Image { image: ImageSource::Pixmap(Arc::new(pixmap)), sampler: ImageSampler::default() };
        let (sx, sy) = (width as f64 / pic.width as f64, height as f64 / pic.height as f64);
        self.ctx.set_transform(Affine::translate((x as f64, y as f64)) * Affine::scale_non_uniform(sx, sy));
        self.ctx.set_paint(image);
        self.ctx.fill_rect(&Rect::new(0.0, 0.0, pic.width as f64, pic.height as f64));
        self.ctx.reset_transform();
    }
    fn push_clip(&mut self, path: &Path) {
        self.ctx.push_clip_layer(&bez(path));
    }
    fn pop_clip(&mut self) {
        self.ctx.pop_layer();
    }
    fn finish(&mut self) -> &[u32] {
        let (w, h) = (self.ctx.width(), self.ctx.height());
        let mut pix = Pixmap::new(w, h);
        self.ctx.flush();
        self.ctx.render(&mut pix, &mut self.res);
        self.frame.clear();
        self.frame.extend(pix.data().iter().map(|p| {
            (p.a as u32) << 24 | (p.r as u32) << 16 | (p.g as u32) << 8 | p.b as u32
        }));
        &self.frame
    }
}

// ---------------------------------------------------------------------------------------------
// The pictures of prototype.md part A, "What the pieces show".

const INTER_LIGHT: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-Light.ttf");
const INTER_REGULAR: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../fixtures/fonts/Inter-SemiBold.ttf");
const BUBBLES: &str = include_str!("../../../fixtures/bubbles.txt");

pub fn argb(c: u32) -> Rgba {
    let a = c >> 24;
    let pm = |v: u32| ((v & 0xFF) * a / 255) as u8;
    [pm(c >> 16), pm(c >> 8), pm(c), a as u8]
}

/// One design's notch colours (Holm.Core/Design.cs at v2.10.1).
pub struct Look {
    pub fill: u32,
    pub dim: u32,
    pub edge: Option<(u32, f32)>,
    pub glow: bool,
}
pub const CLASSIC: Look = Look { fill: 0xFF000000, dim: 0x99FFFFFF, edge: None, glow: false };
pub const NEON: Look = Look { fill: 0xFF07040D, dim: 0xFFA99BD6, edge: Some((0xFFFF2BD6, 1.5)), glow: true };

const K: f32 = 0.552_284_8; // cubic handle of a quarter circle

/// The notch outline of NotchWindow.cs (v2.10.1): concave top ears `e`, round bottom corners `r`.
pub fn notch(left: f32, w: f32, h: f32, r: f32, e: f32, s: f32) -> Path {
    let (l, rt, h, r, e) = (left * s, (left + w) * s, h * s, r * s, e * s);
    Path(vec![
        Seg::MoveTo(l - e, 0.0),
        Seg::LineTo(rt + e, 0.0),
        Seg::CubicTo(rt + e - K * e, 0.0, rt, e - K * e, rt, e),
        Seg::LineTo(rt, h - r),
        Seg::CubicTo(rt, h - r + K * r, rt - r + K * r, h, rt - r, h),
        Seg::LineTo(l + r, h),
        Seg::CubicTo(l + r - K * r, h, l, h - r + K * r, l, h - r),
        Seg::LineTo(l, e),
        Seg::CubicTo(l, e - K * e, l - e + K * e, 0.0, l - e, 0.0),
        Seg::Close,
    ])
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let (x2, y2) = (x + w, y + h);
    Path(vec![
        Seg::MoveTo(x + r, y),
        Seg::LineTo(x2 - r, y),
        Seg::CubicTo(x2 - r + K * r, y, x2, y + r - K * r, x2, y + r),
        Seg::LineTo(x2, y2 - r),
        Seg::CubicTo(x2, y2 - r + K * r, x2 - r + K * r, y2, x2 - r, y2),
        Seg::LineTo(x + r, y2),
        Seg::CubicTo(x + r - K * r, y2, x, y2 - r + K * r, x, y2 - r),
        Seg::LineTo(x, y + r),
        Seg::CubicTo(x, y + r - K * r, x + r - K * r, y, x + r, y),
        Seg::Close,
    ])
}

/// Text shaping with parley: Inter built in, the system fonts for fallback (the emoji of P5 and P7).
pub struct Text {
    pub fcx: FontContext,
    pub lcx: LayoutContext<()>,
}

impl Default for Text {
    fn default() -> Self {
        let mut fcx = FontContext::new();
        for f in [INTER_LIGHT, INTER_REGULAR, INTER_SEMIBOLD] {
            fcx.collection.register_fonts(Blob::new(Arc::new(f)), None);
        }
        Self { fcx, lcx: LayoutContext::new() }
    }
}

impl Text {
    /// Lays out `text` at `scale` (device pixels), wrapped at `max` logical px.
    pub fn layout(&mut self, text: &str, size: f32, weight: f32, scale: f32, max: Option<f32>) -> Layout<()> {
        let mut b = self.lcx.ranged_builder(&mut self.fcx, text, scale, true);
        b.push_default(StyleProperty::FontFamily("Inter, emoji".into()));
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::FontWeight(parley::FontWeight::new(weight)));
        let mut l = b.build(text);
        l.break_all_lines(max.map(|m| m * scale));
        if l.is_rtl() && max.is_some() {
            // parley aligns right-to-left lines to the right of `max`; the bubble is as wide as the text,
            // so break again at the text's own width to keep it inside, aligned right.
            let w = l.width().ceil();
            l.break_all_lines(Some(w));
        }
        l
    }
}

/// Draws a laid-out text with its top left at (x, y) device px; returns its box.
pub fn draw_text(p: &mut dyn Painter, l: &Layout<()>, x: f32, y: f32, brush: &Brush) -> (f32, f32, f32, f32) {
    for line in l.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(gr) = item {
                let run = gr.run();
                let glyphs: Vec<Glyph> =
                    gr.positioned_glyphs().map(|g| Glyph { id: g.id, x: x + g.x, y: y + g.y }).collect();
                p.glyphs(run.font().data.data(), run.font_size(), &glyphs, brush);
            }
        }
    }
    (x, y, l.width(), l.height())
}

fn save_png(dir: &std::path::Path, name: &str, w: u32, h: u32, px: &[u32]) -> Result<(), String> {
    // Straight-alpha RGBA as PNG wants it.
    let mut data = Vec::with_capacity(px.len() * 4);
    for &v in px {
        let a = v >> 24;
        let un = |c: u32| if a == 0 { 0 } else { ((c & 0xFF) * 255 + a / 2) / a } as u8;
        data.extend([un(v >> 16), un(v >> 8), un(v), a as u8]);
    }
    let f = std::fs::File::create(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| format!("{name}: {e}"))?;
    wr.write_image_data(&data).map_err(|e| format!("{name}: {e}"))
}

/// closed.png / closed-neon.png: 1120 x 74 at scale 2, the closed shape of P2 with only `09:41`.
fn closed(p: &mut dyn Painter, t: &mut Text, look: &Look, file: &str, report: &mut String) -> (u32, u32) {
    const S: f32 = 2.0;
    let (w, h) = (1120, 74);
    p.begin(w, h);
    let left = (560.0 - 150.0) / 2.0;
    let shape = notch(left, 150.0, 30.0, 15.0, 10.0, S);
    p.fill_path(&shape, &Brush::Solid(argb(look.fill)));
    if look.glow {
        // DSN-010: inward glow of blur 10 under a clip to the shape.
        let (c, _) = look.edge.unwrap();
        p.push_clip(&shape);
        p.shadow(&shape, 10.0 * S, (0.0, 0.0), argb(c), true);
        p.pop_clip();
    }
    if let Some((c, ew)) = look.edge {
        p.stroke_path(&shape, ew * S, &Brush::Solid(argb(c)));
    }
    let l = t.layout("09:41", 11.0, 600.0, S, None);
    let y = (30.0 * S - l.height()) / 2.0;
    let b = draw_text(p, &l, (left + 14.0) * S, y, &Brush::Solid(argb(look.dim)));
    let _ = writeln!(report, "text: {file} {:.0} {:.0} {:.0} {:.0}", b.0, b.1, b.2.ceil(), b.3.ceil());
    (w, h)
}

/// p5.png: 200 x 80 at scale 2, Classic background, the family and a flag at 32 px in the middle.
fn p5(p: &mut dyn Painter, t: &mut Text, report: &mut String) -> (u32, u32) {
    const S: f32 = 2.0;
    let (w, h) = (400, 160);
    p.begin(w, h);
    p.fill_path(&rounded(0.0, 0.0, w as f32, h as f32, 0.0), &Brush::Solid(argb(CLASSIC.fill)));
    let l = t.layout("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466} \u{1F1E8}\u{1F1ED}", 32.0, 400.0, S, None);
    let (x, y) = ((w as f32 - l.width()) / 2.0, (h as f32 - l.height()) / 2.0);
    let b = draw_text(p, &l, x, y, &Brush::Solid(argb(0xFFFFFFFF)));
    let _ = writeln!(report, "text: p5.png {:.0} {:.0} {:.0} {:.0}", b.0, b.1, b.2.ceil(), b.3.ceil());
    (w, h)
}

/// The P7 list: bubbles from `scroll` (logical px) down to the bottom of a `view_h` window; only
/// bubbles in view are drawn. Returns the number laid out.
pub fn p7_list(p: &mut dyn Painter, t: &mut Text, scale: f32, view_h: f32, scroll: f32, report: &mut String) -> usize {
    const W: f32 = 980.0;
    let (r, px, py, max, gap, side) = (14.0, 10.0, 6.0, 380.0, 6.0, 12.0);
    let card = Brush::Solid(argb(0x14FFFFFF)); // Classic card: ink at 0x14
    let mine = Brush::Solid(argb(0xFF0A84FF));
    let ink = Brush::Solid(argb(0xFFFFFFFF));
    let mut y = gap - scroll;
    let mut laid = 0;
    for (i, text) in BUBBLES.lines().enumerate() {
        if y > view_h {
            break;
        }
        // shortcut: bubbles above the view are laid out too to learn their height; cache heights for the scrolling run of P7.
        let l = t.layout(text, 13.0, 400.0, scale, Some(max - 2.0 * px));
        laid += 1;
        let (tw, th) = (l.width() / scale, l.height() / scale);
        let (bw, bh) = (tw + 2.0 * px, th + 2.0 * py);
        let bx = if i % 2 == 0 { side } else { W - side - bw };
        if y + bh >= 0.0 {
            let fill = if i % 2 == 0 { &card } else { &mine };
            p.fill_path(&rounded(bx * scale, y * scale, bw * scale, bh * scale, r * scale), fill);
            let b = draw_text(p, &l, (bx + px) * scale, (y + py) * scale, &ink);
            let _ = writeln!(report, "text: p7.png {:.0} {:.0} {:.0} {:.0}", b.0, b.1, b.2.ceil(), b.3.ceil());
        }
        y += bh + gap;
    }
    laid
}

/// `--pictures`: draws the four pictures into buffers of their own (not the window) and the report.
pub fn pictures(dir: &std::path::Path, system: &str, scaling: f64) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut p = VelloPainter::default();
    let mut t = Text::default();
    let mut report = format!("system: {system}\nbackend: {BACKEND}\nscaling: {scaling}\n");

    for (look, file) in [(&CLASSIC, "closed.png"), (&NEON, "closed-neon.png")] {
        let (w, h) = closed(&mut p, &mut t, look, file, &mut report);
        save_png(dir, file, w, h, p.finish())?;
    }
    let (w, h) = p5(&mut p, &mut t, &mut report);
    save_png(dir, "p5.png", w, h, p.finish())?;

    let (w, h) = (1960, 1480);
    p.begin(w, h);
    p.fill_path(&rounded(0.0, 0.0, w as f32, h as f32, 0.0), &Brush::Solid(argb(CLASSIC.fill)));
    let laid = p7_list(&mut p, &mut t, 2.0, 740.0, 0.0, &mut report);
    save_png(dir, "p7.png", w, h, p.finish())?;
    let _ = writeln!(report, "p7 bubbles laid out: {laid} of {}", BUBBLES.lines().count());

    std::fs::write(dir.join("report.txt"), report).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_hold_what_prototype_md_asks() {
        let lines: Vec<&str> = BUBBLES.lines().collect();
        assert_eq!(lines.len(), 200);
        assert!(lines.iter().all(|l| (1..=300).contains(&l.chars().count())));
        for probe in ["ü", "日本", "مرحبا", "\u{1F468}\u{200D}"] {
            assert!(lines.iter().any(|l| l.contains(probe)), "{probe}");
        }
        let mut d = gif::DecodeOptions::new();
        d.set_color_output(gif::ColorOutput::RGBA);
        let mut g = d.read_info(&include_bytes!("../../../fixtures/test.gif")[..]).unwrap();
        assert_eq!((g.width(), g.height()), (320, 240));
        let mut n = 0;
        while let Some(f) = g.read_next_frame().unwrap() {
            assert_eq!(f.delay, 10);
            n += 1;
        }
        assert_eq!(n, 30);
    }

    #[test]
    fn right_to_left_text_stays_inside_its_box() {
        let mut t = Text::default();
        let l = t.layout("مرحبا، هذا نص يُقرأ من اليمين إلى اليسار", 13.0, 400.0, 2.0, Some(360.0));
        assert!(l.is_rtl());
        let xs: Vec<f32> = l.lines().flat_map(|line| line.items().collect::<Vec<_>>()).filter_map(|i| match i {
            PositionedLayoutItem::GlyphRun(g) => Some(g.positioned_glyphs().map(|g| g.x).collect::<Vec<_>>()),
            _ => None,
        }).flatten().collect();
        assert!(!xs.is_empty());
        assert!(xs.iter().all(|x| (-1.0..=l.width() + 1.0).contains(x)), "{xs:?} outside 0..{}", l.width());
    }

    #[test]
    fn premultiplied_round_trip() {
        assert_eq!(argb(0x99FFFFFF), [0x99, 0x99, 0x99, 0x99]);
        assert_eq!(color([0x99, 0x99, 0x99, 0x99]).to_rgba8().to_u8_array(), [255, 255, 255, 0x99]);
    }
}

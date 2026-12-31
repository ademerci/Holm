//! Candidate 2 of prototype.md part D: the shell's `Painter` drawn with `skia-safe` (raster only, built
//! from source with the static C runtime), text shaped by `parley` as in candidate 1. `pictures` writes
//! the same capture-free pictures as `paint-vello` (closed, closed-neon, p5, p7, report).
#[path = "../../shell/src/painter.rs"]
pub mod painter;

use painter::{Brush, Glyph, Path, Picture, Rgba, Seg};
use parley::fontique::Blob;
use parley::{FontContext, Layout, LayoutContext, PositionedLayoutItem, StyleProperty};
use skia_safe as sk;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

pub use painter::Painter;

pub const BACKEND: &str = "skia-safe 0.159.0 (Skia m159, parley 0.14.0)";

pub struct SkiaPainter {
    surface: Option<sk::Surface>,
    mgr: sk::FontMgr,
    // Keyed by the font bytes' address and length, as in paint-vello.
    fonts: HashMap<(usize, usize), Option<sk::Typeface>>,
    frame: Vec<u32>,
}

impl Default for SkiaPainter {
    fn default() -> Self {
        Self { surface: None, mgr: sk::FontMgr::new(), fonts: HashMap::new(), frame: Vec::new() }
    }
}

fn color(c: Rgba) -> sk::Color {
    // The trait's colours are premultiplied; a Skia Color is straight alpha.
    let a = c[3];
    let un = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 };
    sk::Color::from_argb(a, un(c[0]), un(c[1]), un(c[2]))
}

fn path(p: &Path) -> sk::Path {
    let mut b = sk::PathBuilder::new();
    for s in &p.0 {
        match *s {
            Seg::MoveTo(x, y) => b.move_to((x, y)),
            Seg::LineTo(x, y) => b.line_to((x, y)),
            Seg::QuadTo(a, c, x, y) => b.quad_to((a, c), (x, y)),
            Seg::CubicTo(a, c, d, e, x, y) => b.cubic_to((a, c), (d, e), (x, y)),
            Seg::Close => b.close(),
        };
    }
    b.detach()
}

fn paint(brush: &Brush) -> sk::Paint {
    let mut p = sk::Paint::default();
    p.set_anti_alias(true);
    match brush {
        Brush::Solid(c) => {
            p.set_color(color(*c));
        }
        Brush::Linear { start, end, stops } => {
            let colors: Vec<sk::Color> = stops.iter().map(|(_, c)| color(*c)).collect();
            let pos: Vec<f32> = stops.iter().map(|(t, _)| *t).collect();
            let g = sk::gradient_shader::linear((*start, *end), colors.as_slice(), pos.as_slice(), sk::TileMode::Clamp, None, None);
            p.set_shader(g);
        }
    }
    p
}

impl SkiaPainter {
    fn canvas(&mut self) -> &sk::Canvas {
        self.surface.as_mut().expect("begin first").canvas()
    }
}

impl Painter for SkiaPainter {
    fn begin(&mut self, width: u32, height: u32) {
        let same = self.surface.as_ref().is_some_and(|s| (s.width() as u32, s.height() as u32) == (width, height));
        if !same {
            self.surface = sk::surfaces::raster_n32_premul((width as i32, height as i32));
        }
        let c = self.canvas();
        c.restore_to_count(1);
        c.reset_matrix();
        c.clear(sk::Color::TRANSPARENT);
    }
    fn fill_path(&mut self, p: &Path, brush: &Brush) {
        let paint = paint(brush);
        self.canvas().draw_path(&path(p), &paint);
    }
    fn stroke_path(&mut self, p: &Path, width: f32, brush: &Brush) {
        let mut paint = paint(brush);
        paint.set_style(sk::PaintStyle::Stroke).set_stroke_width(width);
        self.canvas().draw_path(&path(p), &paint);
    }
    fn shadow(&mut self, p: &Path, blur: f32, offset: (f32, f32), c: Rgba, inward: bool) {
        // `blur` is the radius as Avalonia's BoxShadow gives it; the Gaussian's sigma is half of it (as paint-vello).
        let mut paint = paint(&Brush::Solid(c));
        paint.set_mask_filter(sk::MaskFilter::blur(sk::BlurStyle::Normal, blur / 2.0, false));
        let mut shape = path(p);
        if inward {
            // Everything outside the path, blurred inward; the caller clips to the path.
            let (w, h) = { let s = self.surface.as_ref().unwrap(); (s.width() as f32, s.height() as f32) };
            let mut b = sk::PathBuilder::new();
            b.add_rect(sk::Rect::from_xywh(-w, -h, 3.0 * w, 3.0 * h), None, None);
            b.add_path(&shape, None);
            b.set_fill_type(sk::PathFillType::EvenOdd);
            shape = b.detach();
        }
        let canvas = self.canvas();
        canvas.save();
        canvas.translate(offset);
        canvas.draw_path(&shape, &paint);
        canvas.restore();
    }
    fn glyphs(&mut self, font: &[u8], size: f32, glyphs: &[Glyph], brush: &Brush) {
        // shortcut: collection index 0 only (the trait passes bytes); add the index if a .ttc font is ever used.
        let key = (font.as_ptr() as usize, font.len());
        let mgr = &self.mgr;
        let Some(tf) = self.fonts.entry(key).or_insert_with(|| mgr.new_from_data(sk::Data::new_copy(font), None)).clone() else { return };
        let mut f = sk::Font::from_typeface(tf, size);
        f.set_edging(sk::font::Edging::AntiAlias).set_hinting(sk::FontHinting::None).set_subpixel(true);
        let ids: Vec<sk::GlyphId> = glyphs.iter().map(|g| g.id as sk::GlyphId).collect();
        let pos: Vec<sk::Point> = glyphs.iter().map(|g| sk::Point::new(g.x, g.y)).collect();
        let paint = paint(brush);
        self.canvas().draw_glyphs_at(&ids, pos.as_slice(), (0.0, 0.0), &f, &paint);
    }
    fn picture(&mut self, pic: &Picture, x: f32, y: f32, width: f32, height: f32) {
        let info = sk::ImageInfo::new((pic.width as i32, pic.height as i32), sk::ColorType::RGBA8888, sk::AlphaType::Premul, None);
        let Some(img) = sk::images::raster_from_data(&info, sk::Data::new_copy(pic.pixels), pic.width as usize * 4) else { return };
        let paint = sk::Paint::default();
        self.canvas().draw_image_rect(img, None, sk::Rect::from_xywh(x, y, width, height), &paint);
    }
    fn push_clip(&mut self, p: &Path) {
        let c = self.canvas();
        c.save();
        c.clip_path(&path(p), sk::ClipOp::Intersect, true);
    }
    fn pop_clip(&mut self) {
        self.canvas().restore();
    }
    fn finish(&mut self) -> &[u32] {
        let s = self.surface.as_mut().expect("begin first");
        let (w, h) = (s.width() as usize, s.height() as usize);
        let pm = s.peek_pixels().expect("raster surface");
        let row = pm.row_bytes();
        let bytes = pm.bytes().expect("raster surface");
        let bgra = pm.color_type() == sk::ColorType::BGRA8888;
        self.frame.clear();
        for y in 0..h {
            for px in bytes[y * row..y * row + w * 4].chunks_exact(4) {
                let (r, b) = if bgra { (px[2], px[0]) } else { (px[0], px[2]) };
                self.frame.push((px[3] as u32) << 24 | (r as u32) << 16 | (px[1] as u32) << 8 | b as u32);
            }
        }
        &self.frame
    }
}

// ---------------------------------------------------------------------------------------------
// The pictures of prototype.md part A, "What the pieces show".
// shortcut: copied from paint-vello (only the painter type differs); move both into one shared file of the shell if candidate 2 stays.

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
    let mut p = SkiaPainter::default();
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
    fn premultiplied_round_trip() {
        assert_eq!(argb(0x99FFFFFF), [0x99, 0x99, 0x99, 0x99]);
        assert_eq!(color([0x99, 0x99, 0x99, 0x99]), sk::Color::from_argb(0x99, 255, 255, 255));
    }

    #[test]
    fn draws_a_filled_square_in_bgra_words() {
        let mut p = SkiaPainter::default();
        p.begin(4, 4);
        p.fill_path(&rounded(0.0, 0.0, 2.0, 2.0, 0.0), &Brush::Solid(argb(0xFFFF0000)));
        let f = p.finish();
        assert_eq!((f[0], f[15]), (0xFFFF0000, 0));
    }
}

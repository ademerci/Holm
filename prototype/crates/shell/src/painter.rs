//! The `Painter` trait of prototype.md *State*: only what the seven pieces draw. Candidate 1
//! (`paint-vello`) and candidate 2 (`paint-skia`) implement it in step B4; `NoPainter` is the
//! empty slot the M1 floor runs with.
#![allow(dead_code)]

/// Premultiplied RGBA, 8 bits each.
pub type Rgba = [u8; 4];

#[derive(Clone, Copy, Debug)]
pub enum Seg {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Clone, Debug, Default)]
pub struct Path(pub Vec<Seg>);

pub enum Brush {
    Solid(Rgba),
    /// Linear gradient from `start` to `end`, stops at 0..=1.
    Linear { start: (f32, f32), end: (f32, f32), stops: Vec<(f32, Rgba)> },
}

/// A positioned glyph of a shaped run (shaping is `parley`'s, B4).
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// Decoded pixels, premultiplied RGBA, row by row (a GIF frame, an icon).
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
}

pub trait Painter {
    /// Starts a frame of `width` x `height` device pixels, all see-through.
    fn begin(&mut self, width: u32, height: u32);
    fn fill_path(&mut self, path: &Path, brush: &Brush);
    /// The edge of `closed-neon.png`.
    fn stroke_path(&mut self, path: &Path, width: f32, brush: &Brush);
    /// A drop shadow of `path`, or with `inward` a glow inside it (used under a clip).
    fn shadow(&mut self, path: &Path, blur: f32, offset: (f32, f32), color: Rgba, inward: bool);
    fn glyphs(&mut self, font: &[u8], size: f32, glyphs: &[Glyph], brush: &Brush);
    fn picture(&mut self, picture: &Picture, x: f32, y: f32, width: f32, height: f32);
    fn push_clip(&mut self, path: &Path);
    fn pop_clip(&mut self);
    /// The frame as premultiplied BGRA words (`0xAARRGGBB`), what both presenters take.
    fn finish(&mut self) -> &[u32];
}

/// The empty slot: draws nothing, gives a see-through frame.
#[derive(Default)]
pub struct NoPainter {
    frame: Vec<u32>,
}

impl Painter for NoPainter {
    fn begin(&mut self, width: u32, height: u32) {
        self.frame.clear();
        self.frame.resize((width * height) as usize, 0);
    }
    fn fill_path(&mut self, _: &Path, _: &Brush) {}
    fn stroke_path(&mut self, _: &Path, _: f32, _: &Brush) {}
    fn shadow(&mut self, _: &Path, _: f32, _: (f32, f32), _: Rgba, _: bool) {}
    fn glyphs(&mut self, _: &[u8], _: f32, _: &[Glyph], _: &Brush) {}
    fn picture(&mut self, _: &Picture, _: f32, _: f32, _: f32, _: f32) {}
    fn push_clip(&mut self, _: &Path) {}
    fn pop_clip(&mut self) {}
    fn finish(&mut self) -> &[u32] {
        &self.frame
    }
}

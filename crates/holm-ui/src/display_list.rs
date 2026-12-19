//! Shared retained 2D `DisplayList` / `DisplayCommand` intermediate representation
//! consumed identically by `WgpuRenderer` and `CpuRenderer`.

use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

/// 32-bit sRGB color stored as `0xAARRGGBB` (matching `holm_core::design::Design`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Color32(pub u32);

impl Color32 {
    pub const TRANSPARENT: Self = Self(0x0000_0000);
    pub const BLACK: Self = Self(0xFF00_0000);
    pub const WHITE: Self = Self(0xFFFF_FFFF);

    #[inline]
    pub const fn from_argb(a: u8, r: u8, g: u8, b: u8) -> Self {
        Self(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    #[inline]
    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::from_argb(a, r, g, b)
    }

    #[inline]
    pub const fn argb(self) -> u32 {
        self.0
    }

    #[inline]
    pub const fn a(self) -> u8 {
        (self.0 >> 24) as u8
    }

    #[inline]
    pub const fn r(self) -> u8 {
        ((self.0 >> 16) & 0xFF) as u8
    }

    #[inline]
    pub const fn g(self) -> u8 {
        ((self.0 >> 8) & 0xFF) as u8
    }

    #[inline]
    pub const fn b(self) -> u8 {
        (self.0 & 0xFF) as u8
    }

    #[inline]
    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self((self.0 & 0x00FF_FFFF) | ((alpha as u32) << 24))
    }

    #[inline]
    pub fn scale_alpha(self, factor: f32) -> Self {
        let a = ((self.a() as f32) * factor.clamp(0.0, 1.0)).round() as u8;
        self.with_alpha(a)
    }

    #[inline]
    pub fn to_rgba_f32(self) -> [f32; 4] {
        [
            self.r() as f32 / 255.0,
            self.g() as f32 / 255.0,
            self.b() as f32 / 255.0,
            self.a() as f32 / 255.0,
        ]
    }

    #[inline]
    pub fn to_premul_rgba_f32(self) -> [f32; 4] {
        let a = self.a() as f32 / 255.0;
        [
            (self.r() as f32 / 255.0) * a,
            (self.g() as f32 / 255.0) * a,
            (self.b() as f32 / 255.0) * a,
            a,
        ]
    }

    #[inline]
    pub fn to_tiny_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r(), self.g(), self.b(), self.a())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    #[inline]
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    #[inline]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    #[inline]
    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    #[inline]
    pub fn outset(self, pad: f32) -> Self {
        Self::new(
            self.x - pad,
            self.y - pad,
            self.width + pad * 2.0,
            self.height + pad * 2.0,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PatternKey {
    /// 32x32 architectural blueprint grid.
    BlueprintGrid,
    /// 6x6 dot-matrix dot grid.
    DotMatrixDots,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color32),
    /// `start` and `end` are shape-local normalized `0..=1` coordinates.
    LinearGradient {
        start: [f32; 2],
        end: [f32; 2],
        stops: Vec<GradientStop>,
    },
    /// `center`, `origin`, and elliptical `radius: [rx, ry]` in shape-local normalized `0..=1` coords.
    RadialGradient {
        center: [f32; 2],
        origin: [f32; 2],
        radius: [f32; 2],
        stops: Vec<GradientStop>,
    },
    /// `center` in shape-local normalized `0..=1` coords, `angle_deg` clockwise from top (matching Avalonia).
    ConicGradient {
        center: [f32; 2],
        angle_deg: f32,
        stops: Vec<GradientStop>,
    },
    PatternTile {
        key: PatternKey,
        width: f32,
        height: f32,
        color: Color32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    pub offset: [f32; 2],
    /// `0.0` produces a crisp hard shadow (`Brutalist` / `SignalBox` / `Pocket`).
    pub blur_radius: f32,
    pub spread: f32,
    pub color: Color32,
}

/// 2D affine matrix `[a, b, c, d, tx, ty]` mapping `(x, y)` -> `(a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2D {
    pub m: [f32; 6],
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2D {
    pub const IDENTITY: Self = Self {
        m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    #[inline]
    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 1.0, tx, ty],
        }
    }

    #[inline]
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            m: [sx, 0.0, 0.0, sy, 0.0, 0.0],
        }
    }

    #[inline]
    pub fn rotate_deg(deg: f32) -> Self {
        let rad = deg.to_radians();
        let (s, c) = rad.sin_cos();
        Self {
            m: [c, s, -s, c, 0.0, 0.0],
        }
    }

    #[inline]
    pub fn skew_x_deg(deg: f32) -> Self {
        Self {
            m: [1.0, 0.0, deg.to_radians().tan(), 1.0, 0.0, 0.0],
        }
    }

    #[inline]
    pub fn concat(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, tx1, ty1] = self.m;
        let [a2, b2, c2, d2, tx2, ty2] = rhs.m;
        Self {
            m: [
                a1 * a2 + c1 * b2,
                b1 * a2 + d1 * b2,
                a1 * c2 + c1 * d2,
                b1 * c2 + d1 * d2,
                a1 * tx2 + c1 * ty2 + tx1,
                b1 * tx2 + d1 * ty2 + ty1,
            ],
        }
    }

    #[inline]
    pub fn transform_point(self, x: f32, y: f32) -> [f32; 2] {
        let [a, b, c, d, tx, ty] = self.m;
        [a * x + c * y + tx, b * x + d * y + ty]
    }

    #[inline]
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, tx, ty] = self.m;
        let det = a * d - b * c;
        if det.abs() < 1e-8 || !det.is_finite() {
            return None;
        }
        let inv = 1.0 / det;
        Some(Self {
            m: [
                d * inv,
                -b * inv,
                -c * inv,
                a * inv,
                (c * ty - d * tx) * inv,
                (b * tx - a * ty) * inv,
            ],
        })
    }

    #[inline]
    pub fn to_tiny_skia(self) -> tiny_skia::Transform {
        let [a, b, c, d, tx, ty] = self.m;
        tiny_skia::Transform::from_row(a, b, c, d, tx, ty)
    }
}

impl std::ops::Mul for Affine2D {
    type Output = Self;

    #[inline]
    fn mul(self, rhs: Self) -> Self::Output {
        self.concat(rhs)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClipShape {
    Rect(Rect),
    /// Per-corner radii `[top_left, top_right, bottom_right, bottom_left]`.
    RoundedRect {
        rect: Rect,
        radii: [f32; 4],
    },
    /// Concave top shoulders (radius `ear <= 10`) + rounded bottom corners (radius `r`).
    NotchOutline {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        ear: f32,
    },
    Path(VectorPath),
}

impl ClipShape {
    pub const MAX_EAR: f32 = 10.0;

    /// Builds the exact concave-ear + rounded-bottom geometry matching `Holm.App/NotchWindow.cs:649-663`.
    pub fn notch_outline_path(x: f32, y: f32, w: f32, h: f32, r: f32, ear: f32) -> VectorPath {
        let w = w.max(0.0);
        let h = h.max(0.0);
        let r = r.clamp(0.0, h.min(w * 0.5));
        let e = ear.clamp(0.0, Self::MAX_EAR.min((h - r).max(0.0)));
        let left = x;
        let right = x + w;

        let mut builder = VectorPathBuilder::new();
        builder.move_to([left - e, y]);
        builder.line_to([right + e, y]);
        if e > 0.0 {
            builder.arc_to(e, e, 0.0, false, false, [right, y + e]);
        }
        builder.line_to([right, y + h - r]);
        if r > 0.0 {
            builder.arc_to(r, r, 0.0, false, true, [right - r, y + h]);
        }
        builder.line_to([left + r, y + h]);
        if r > 0.0 {
            builder.arc_to(r, r, 0.0, false, true, [left, y + h - r]);
        }
        builder.line_to([left, y + e]);
        if e > 0.0 {
            builder.arc_to(e, e, 0.0, false, false, [left - e, y]);
        }
        builder.close();
        builder.build()
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        match self {
            Self::Rect(r) => r.contains(px, py),
            Self::RoundedRect { rect, radii } => point_in_rounded_rect(px, py, *rect, *radii),
            Self::NotchOutline { x, y, w, h, r, ear } => {
                let r = (*r).clamp(0.0, h.min(w * 0.5));
                let e = (*ear).clamp(0.0, Self::MAX_EAR.min((h - r).max(0.0)));
                let body = Rect::new(*x, *y, *w, *h);
                if py < *y || py >= *y + *h {
                    return false;
                }
                if py < *y + e && e > 0.0 {
                    // Top concave shoulder flare: outer envelope [x - e, x + w + e]
                    if px >= *x - e && px < *x {
                        let dx = px - (*x - e);
                        let dy = py - (*y + e);
                        return dx * dx + dy * dy >= e * e;
                    }
                    if px >= *x + *w && px < *x + *w + e {
                        let dx = px - (*x + *w + e);
                        let dy = py - (*y + e);
                        return dx * dx + dy * dy >= e * e;
                    }
                }
                point_in_rounded_rect(px, py, body, [0.0, 0.0, r, r])
            }
            Self::Path(path) => path.bounds().contains(px, py),
        }
    }
}

pub(crate) fn point_in_rounded_rect(px: f32, py: f32, rect: Rect, radii: [f32; 4]) -> bool {
    if !rect.contains(px, py) {
        return false;
    }
    let max_r = (rect.width * 0.5).min(rect.height * 0.5);
    let [tl, tr, br, bl] = [
        radii[0].clamp(0.0, max_r),
        radii[1].clamp(0.0, max_r),
        radii[2].clamp(0.0, max_r),
        radii[3].clamp(0.0, max_r),
    ];
    let check_corner = |cx: f32, cy: f32, r: f32| -> bool {
        let dx = px - cx;
        let dy = py - cy;
        dx * dx + dy * dy <= r * r
    };
    if px < rect.x + tl && py < rect.y + tl {
        return check_corner(rect.x + tl, rect.y + tl, tl);
    }
    if px > rect.right() - tr && py < rect.y + tr {
        return check_corner(rect.right() - tr, rect.y + tr, tr);
    }
    if px > rect.right() - br && py > rect.bottom() - br {
        return check_corner(rect.right() - br, rect.bottom() - br, br);
    }
    if px < rect.x + bl && py > rect.bottom() - bl {
        return check_corner(rect.x + bl, rect.bottom() - bl, bl);
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    MoveTo([f32; 2]),
    LineTo([f32; 2]),
    QuadTo([f32; 2], [f32; 2]),
    CubicTo([f32; 2], [f32; 2], [f32; 2]),
    ArcTo {
        rx: f32,
        ry: f32,
        x_rot_deg: f32,
        large_arc: bool,
        sweep_cw: bool,
        end: [f32; 2],
    },
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VectorPath {
    pub id: u64,
    pub segments: Vec<PathSegment>,
}

impl VectorPath {
    pub fn from_segments(segments: Vec<PathSegment>) -> Self {
        let mut hasher = FxHasher::default();
        segments.len().hash(&mut hasher);
        for seg in &segments {
            match *seg {
                PathSegment::MoveTo([x, y]) => {
                    0u8.hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathSegment::LineTo([x, y]) => {
                    1u8.hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathSegment::QuadTo([cx, cy], [x, y]) => {
                    2u8.hash(&mut hasher);
                    cx.to_bits().hash(&mut hasher);
                    cy.to_bits().hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathSegment::CubicTo([c1x, c1y], [c2x, c2y], [x, y]) => {
                    3u8.hash(&mut hasher);
                    c1x.to_bits().hash(&mut hasher);
                    c1y.to_bits().hash(&mut hasher);
                    c2x.to_bits().hash(&mut hasher);
                    c2y.to_bits().hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathSegment::ArcTo {
                    rx,
                    ry,
                    x_rot_deg,
                    large_arc,
                    sweep_cw,
                    end: [x, y],
                } => {
                    4u8.hash(&mut hasher);
                    rx.to_bits().hash(&mut hasher);
                    ry.to_bits().hash(&mut hasher);
                    x_rot_deg.to_bits().hash(&mut hasher);
                    large_arc.hash(&mut hasher);
                    sweep_cw.hash(&mut hasher);
                    x.to_bits().hash(&mut hasher);
                    y.to_bits().hash(&mut hasher);
                }
                PathSegment::Close => 5u8.hash(&mut hasher),
            }
        }
        Self {
            id: hasher.finish(),
            segments,
        }
    }

    pub fn bounds(&self) -> Rect {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut push_pt = |[x, y]: [f32; 2]| {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        };
        for seg in &self.segments {
            match *seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => push_pt(p),
                PathSegment::QuadTo(c, p) => {
                    push_pt(c);
                    push_pt(p);
                }
                PathSegment::CubicTo(c1, c2, p) => {
                    push_pt(c1);
                    push_pt(c2);
                    push_pt(p);
                }
                PathSegment::ArcTo { end, .. } => push_pt(end),
                PathSegment::Close => {}
            }
        }
        if !min_x.is_finite() {
            return Rect::ZERO;
        }
        Rect::new(min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    }
}

#[derive(Default)]
pub struct VectorPathBuilder {
    segments: Vec<PathSegment>,
}

impl VectorPathBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(&mut self, p: [f32; 2]) -> &mut Self {
        self.segments.push(PathSegment::MoveTo(p));
        self
    }

    pub fn line_to(&mut self, p: [f32; 2]) -> &mut Self {
        self.segments.push(PathSegment::LineTo(p));
        self
    }

    pub fn quad_to(&mut self, ctrl: [f32; 2], end: [f32; 2]) -> &mut Self {
        self.segments.push(PathSegment::QuadTo(ctrl, end));
        self
    }

    pub fn cubic_to(&mut self, c1: [f32; 2], c2: [f32; 2], end: [f32; 2]) -> &mut Self {
        self.segments.push(PathSegment::CubicTo(c1, c2, end));
        self
    }

    pub fn arc_to(
        &mut self,
        rx: f32,
        ry: f32,
        x_rot_deg: f32,
        large_arc: bool,
        sweep_cw: bool,
        end: [f32; 2],
    ) -> &mut Self {
        self.segments.push(PathSegment::ArcTo {
            rx,
            ry,
            x_rot_deg,
            large_arc,
            sweep_cw,
            end,
        });
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.segments.push(PathSegment::Close);
        self
    }

    pub fn build(self) -> VectorPath {
        VectorPath::from_segments(self.segments)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum TextureFilter {
    #[default]
    Linear,
    Nearest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphCacheKey {
    pub font_id: u32,
    pub glyph_id: u16,
    /// Font size in `1/4` px increments (`(size_px * 4.0).round() as u16`).
    pub size_q4: u16,
    /// Horizontal subpixel phase `0..=3` (`1/4` px quantization).
    pub subpixel_x_q2: u8,
    /// Device scale the glyph is rasterized at, in `1/4` steps (`4` = 100 %, `8` = 200 %), so
    /// text stays sharp on scaled displays instead of being stretched from 1x.
    pub scale_q2: u8,
}

impl GlyphCacheKey {
    pub fn raster_scale(&self) -> f32 {
        f32::from(self.scale_q2.max(1)) * 0.25
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionedGlyph {
    pub glyph_key: GlyphCacheKey,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DisplayCommand {
    PushClip(ClipShape),
    PopClip,
    PushLayer {
        opacity: f32,
        transform: Affine2D,
    },
    PopLayer,
    FillRoundedRect {
        rect: Rect,
        radii: [f32; 4],
        brush: Brush,
        shadow: Option<BoxShadow>,
    },
    StrokeRoundedRect {
        rect: Rect,
        radii: [f32; 4],
        brush: Brush,
        width: f32,
    },
    FillEllipse {
        center: [f32; 2],
        rx: f32,
        ry: f32,
        brush: Brush,
    },
    StrokeEllipse {
        center: [f32; 2],
        rx: f32,
        ry: f32,
        brush: Brush,
        width: f32,
    },
    DrawLine {
        p0: [f32; 2],
        p1: [f32; 2],
        brush: Brush,
        width: f32,
        cap: LineCap,
    },
    FillPath {
        path: VectorPath,
        brush: Brush,
        even_odd: bool,
    },
    StrokePath {
        path: VectorPath,
        brush: Brush,
        width: f32,
        cap: LineCap,
        join: LineJoin,
        glow: Option<(Color32, f32)>,
    },
    DrawTexturedQuad {
        dst: Rect,
        uv: Rect,
        texture: TextureId,
        tint: Color32,
        filter: TextureFilter,
        radii: [f32; 4],
    },
    DrawGlyphRun {
        color: Color32,
        glyphs: Vec<PositionedGlyph>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayList {
    pub commands: Vec<DisplayCommand>,
}

impl DisplayList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, cmd: DisplayCommand) {
        self.commands.push(cmd);
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

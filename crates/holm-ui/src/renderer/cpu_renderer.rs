//! `tiny-skia` + `softbuffer` (and X11 `x11rb` 32-bit ARGB) CPU fallback renderer
//! plus deterministic `render_offscreen_png(w, h, scale)` for `HOLM_SELFTEST`.

use std::num::NonZeroU32;
use std::sync::Arc;

use rustc_hash::FxHashMap;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop as SkiaStop, IntSize, LineCap as SkiaCap,
    LineJoin as SkiaJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapPaint, PixmapRef, RadialGradient, SpreadMode, Stroke, SweepGradient, Transform,
};

use crate::adapters::{NativeWindow, RwhPlatformWindow};
use crate::display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GradientStop,
    LineCap, LineJoin, PathSegment, PatternKey, Rect, TextureFilter, TextureId,
};

use crate::fonts::GlyphAtlas;
use crate::renderer::{RenderError, TextureStore};

/// A clip being drawn: its children go to a pixmap over just the clip's pixels.
struct ClipFrame {
    mask: Mask,
    below: Pixmap,
    /// Where the clip's pixmap sits in `below`.
    at: [usize; 2],
    prev_transform: Affine2D,
    prev_origin: [i32; 2],
}

/// What the first `at` commands of a frame drew: the pixmaps and stacks as they were then.
/// When the next frame starts with the same commands it starts from here: snow falling over
/// a still hub redrew the whole window on every frame.
struct Snapshot {
    at: usize,
    /// Pixmap width, height and scale it was drawn at.
    key: (u32, u32, u64),
    /// Versions of the textures the first `at` commands draw.
    textures: Vec<(TextureId, u64)>,
    pixmap: Pixmap,
    clips: Vec<ClipFrame>,
    layers: Vec<LayerFrame>,
    transform: Affine2D,
    origin: [i32; 2],
}

struct LayerFrame {
    /// `None`: an opaque layer, drawn straight onto the pixmap below it.
    prev_pixmap: Option<Pixmap>,
    prev_transform: Affine2D,
    opacity: f32,
    transform: Affine2D,
}

enum Presenter {
    Headless,
    Softbuffer {
        _context: softbuffer::Context<Arc<RwhPlatformWindow>>,
        surface: softbuffer::Surface<Arc<RwhPlatformWindow>, Arc<RwhPlatformWindow>>,
        size: (u32, u32),
    },
    #[cfg(target_os = "linux")]
    X11 {
        window: u32,
        conn: Option<Box<x11rb::rust_connection::RustConnection>>,
        gc: Option<u32>,
        /// The frame in BGRA, kept between frames.
        bgra: Vec<u8>,
    },
}

pub struct CpuRenderer {
    window: NativeWindow,
    logical_width: u32,
    logical_height: u32,
    scale: f64,
    pixmap: Pixmap,
    presenter: Presenter,
    /// Buffers of the pixmaps and masks of clips and translucent layers: allocating them for
    /// every clip of every frame cost more than drawing into them. `release_scratch` frees them.
    scratch_pixmaps: Vec<Vec<u8>>,
    scratch_masks: Vec<Vec<u8>>,
    /// Where the pixmap drawn into now sits in the window (a clip's starts at the clip).
    origin: [i32; 2],
    /// The window's size in pixels while rendering.
    window_px: [i32; 2],
    /// Last frame's commands, and what the part the next frame likely repeats drew.
    prev_cmds: Vec<DisplayCommand>,
    snapshot: Option<Snapshot>,
    /// Keep a snapshot for the next frame (while something animates).
    reuse_frames: bool,
    pattern_tiles: FxHashMap<(PatternKey, u32, u32, u32), Pixmap>,
    /// Tinted copies of textures: (texture, tint) -> (texture version, pixels).
    tinted: FxHashMap<(TextureId, u32), (u64, Pixmap)>,
}

impl CpuRenderer {
    pub fn new(window: NativeWindow, width: u32, height: u32, scale: f64) -> Self {
        let scale = if scale.is_finite() {
            scale.clamp(0.5, 16.0)
        } else {
            1.0
        };
        let phys_w = ((width.max(1) as f64 * scale).ceil() as u32).max(1);
        let phys_h = ((height.max(1) as f64 * scale).ceil() as u32).max(1);
        let pixmap = Pixmap::new(phys_w, phys_h).expect("cpu pixmap alloc");
        let presenter = init_presenter(window);

        Self {
            window,
            logical_width: width.max(1),
            logical_height: height.max(1),
            scale,
            pixmap,
            presenter,
            scratch_pixmaps: Vec::new(),
            scratch_masks: Vec::new(),
            origin: [0, 0],
            window_px: [0, 0],
            prev_cmds: Vec::new(),
            snapshot: None,
            reuse_frames: false,
            pattern_tiles: FxHashMap::default(),
            tinted: FxHashMap::default(),
        }
    }

    /// Frees the clip and layer pixmaps kept for the next frame; `trim` also drops the cached pattern tiles and tinted textures.
    pub fn release_scratch(&mut self) {
        self.scratch_pixmaps = Vec::new();
        self.scratch_masks = Vec::new();
        self.snapshot = None;
    }

    /// While on, each frame keeps what its unchanged first commands drew for the next frame
    /// (memory for speed, for animations); off drops it.
    pub fn set_reuse_frames(&mut self, on: bool) {
        self.reuse_frames = on;
        if !on {
            self.snapshot = None;
        }
    }

    pub fn trim(&mut self) {
        self.release_scratch();
        self.pattern_tiles = FxHashMap::default();
        self.tinted = FxHashMap::default();
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f64) {
        self.logical_width = width.max(1);
        self.logical_height = height.max(1);
        self.scale = if scale.is_finite() {
            scale.clamp(0.5, 16.0)
        } else {
            1.0
        };
        let phys_w = ((self.logical_width as f64 * self.scale).ceil() as u32).max(1);
        let phys_h = ((self.logical_height as f64 * self.scale).ceil() as u32).max(1);
        if (self.pixmap.width() != phys_w || self.pixmap.height() != phys_h)
            && let Some(pm) = Pixmap::new(phys_w, phys_h)
        {
            self.pixmap = pm;
            self.release_scratch();
        }
    }

    pub fn window(&self) -> NativeWindow {
        self.window
    }

    pub fn pixmap(&self) -> &Pixmap {
        &self.pixmap
    }

    pub fn render_to_pixmap(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) {
        let scale_f = self.scale as f32;
        self.origin = [0, 0];
        self.window_px = [self.pixmap.width() as i32, self.pixmap.height() as i32];

        // Always empty: clips are layers (see PushClip), so every draw below runs unmasked.
        let clip_stack: Vec<Mask> = Vec::new();
        let mut clip_layers: Vec<ClipFrame> = Vec::new();
        let mut layer_stack: Vec<LayerFrame> = Vec::new();
        let mut current_transform = Affine2D::scale(scale_f, scale_f);

        let key = (self.pixmap.width(), self.pixmap.height(), self.scale.to_bits());
        let common = list
            .commands
            .iter()
            .zip(&self.prev_cmds)
            .take_while(|(a, b)| a == b)
            .count();
        let mut start = 0;
        let restorable = self.snapshot.as_ref().is_some_and(|snap| {
            snap.key == key
                && snap.at <= common
                && snap.textures.iter().all(|&(id, v)| textures.get(id).is_some_and(|t| t.version == v))
        });
        if let (true, Some(snap)) = (restorable, &self.snapshot) {
            let px = &mut self.scratch_pixmaps;
            let masks = &mut self.scratch_masks;
            let root = copy_pixmap(px, &snap.pixmap);
            clip_layers = snap.clips.iter().map(|f| copy_clip(px, masks, f)).collect();
            layer_stack = snap.layers.iter().map(|f| copy_layer(px, f)).collect();
            current_transform = snap.transform;
            self.origin = snap.origin;
            start = snap.at;
            let old_root = std::mem::replace(&mut self.pixmap, root);
            self.scratch_pixmaps.push(old_root.take());
        } else {
            self.pixmap.fill(Color::TRANSPARENT);
        }
        let save_at = (self.reuse_frames && common > start).then_some(common);

        for (i, cmd) in list.commands.iter().enumerate().skip(start) {
            if save_at == Some(i) {
                self.save_snapshot(i, key, list, textures, &clip_layers, &layer_stack, current_transform);
            }
            let window = self.window_in_target();
            match cmd {
                DisplayCommand::PushClip(shape) => {
                    // Children draw unclipped into their own pixmap and PopClip composites it
                    // through the mask: tiny-skia fills through a mask cost 2-3x as much, which
                    // held the open notch at ~12 fps on a 2x display. That pixmap covers only
                    // the clip's pixels: nothing outside them shows.
                    let ts = current_transform.to_tiny_skia();
                    let (cw, ch) = (self.pixmap.width(), self.pixmap.height());
                    let path = clip_path(shape);
                    let region = match &path {
                        Some(p) => {
                            let b = p.bounds();
                            let local = Rect::new(b.left(), b.top(), b.width(), b.height());
                            // One pixel more for anti-aliasing.
                            device_region(local, ts, 1.0, [0, 0, cw as i32, ch as i32])
                        }
                        // As before: an unbuildable clip inside a clip adds nothing, a lone one hides all.
                        None if clip_layers.is_empty() => None,
                        None => Some([0, 0, cw as i32, ch as i32]),
                    };
                    let [x0, y0, x1, y1] = region.unwrap_or([0, 0, 1, 1]).map(|v| v as usize);
                    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
                    let mut mask = take_mask(&mut self.scratch_masks, w, h);
                    match (&path, region) {
                        (Some(p), Some(_)) => mask.fill_path(
                            p,
                            FillRule::Winding,
                            true,
                            ts.post_translate(-(x0 as f32), -(y0 as f32)),
                        ),
                        (None, Some(_)) => mask.data_mut().fill(255),
                        _ => {}
                    }
                    let scratch = take_pixmap(&mut self.scratch_pixmaps, w, h);
                    let below = std::mem::replace(&mut self.pixmap, scratch);
                    clip_layers.push(ClipFrame {
                        mask,
                        below,
                        at: [x0, y0],
                        prev_transform: current_transform,
                        prev_origin: self.origin,
                    });
                    current_transform =
                        Affine2D::translate(-(x0 as f32), -(y0 as f32)) * current_transform;
                    self.origin = [self.origin[0] + x0 as i32, self.origin[1] + y0 as i32];
                }
                DisplayCommand::PopClip => {
                    if let Some(frame) = clip_layers.pop() {
                        current_transform = frame.prev_transform;
                        self.pop_clip(frame);
                    }
                }
                DisplayCommand::PushLayer { opacity, transform } => {
                    // A full-window pixmap per layer cost ~9 ms a frame each on a 2x display;
                    // an opaque layer composites to the same pixels drawn in place.
                    let prev_pixmap = (*opacity < 0.999).then(|| {
                        let (w, h) = (self.pixmap.width(), self.pixmap.height());
                        let scratch = take_pixmap(&mut self.scratch_pixmaps, w, h);
                        std::mem::replace(&mut self.pixmap, scratch)
                    });
                    layer_stack.push(LayerFrame {
                        prev_pixmap,
                        prev_transform: current_transform,
                        opacity: opacity.clamp(0.0, 1.0),
                        transform: *transform,
                    });
                    current_transform = current_transform * *transform;
                }
                DisplayCommand::PopLayer => {
                    if let Some(frame) = layer_stack.pop() {
                        current_transform = frame.prev_transform;
                        let _ = frame.transform;
                        let Some(prev_pixmap) = frame.prev_pixmap else {
                            continue;
                        };
                        let layer_pixmap = std::mem::replace(&mut self.pixmap, prev_pixmap);
                        composite_layer(
                            &mut self.pixmap,
                            &layer_pixmap,
                            frame.opacity,
                            clip_stack.last(),
                            [0, 0],
                        );
                        self.scratch_pixmaps.push(layer_pixmap.take());
                    }
                }
                DisplayCommand::FillRoundedRect {
                    rect,
                    radii,
                    brush,
                    shadow,
                } => {
                    if let Some(sh) = shadow {
                        draw_box_shadow(
                            &mut self.pixmap,
                            window,
                            *rect,
                            *radii,
                            *sh,
                            current_transform.to_tiny_skia(),
                            clip_stack.last(),
                        );
                    }
                    if let Some(path) = build_rounded_rect_path(*rect, *radii) {
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.fill_path_with_brush(&path, *rect, brush, FillRule::Winding, ts, mask);
                    }
                }
                DisplayCommand::StrokeRoundedRect {
                    rect,
                    radii,
                    brush,
                    width,
                } => {
                    if width.is_finite()
                        && *width > 0.0
                        && let Some(path) = build_rounded_rect_path(*rect, *radii)
                    {
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.stroke_path_with_brush(
                            &path,
                            *rect,
                            brush,
                            *width,
                            LineCap::Butt,
                            LineJoin::Miter,
                            None,
                            ts,
                            mask,
                        );
                    }
                }
                DisplayCommand::FillEllipse {
                    center,
                    rx,
                    ry,
                    brush,
                } => {
                    if fill_soft_radial_ellipse(
                        &mut self.pixmap,
                        *center,
                        *rx,
                        *ry,
                        brush,
                        current_transform.m,
                    ) {
                        // drawn by the fast path
                    } else if let Some(path) = build_ellipse_path(*center, *rx, *ry) {
                        let bounds = Rect::new(center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0);
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.fill_path_with_brush(&path, bounds, brush, FillRule::Winding, ts, mask);
                    }
                }
                DisplayCommand::StrokeEllipse {
                    center,
                    rx,
                    ry,
                    brush,
                    width,
                } => {
                    if width.is_finite()
                        && *width > 0.0
                        && let Some(path) = build_ellipse_path(*center, *rx, *ry)
                    {
                        let bounds = Rect::new(center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0);
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.stroke_path_with_brush(
                            &path,
                            bounds,
                            brush,
                            *width,
                            LineCap::Butt,
                            LineJoin::Miter,
                            None,
                            ts,
                            mask,
                        );
                    }
                }
                DisplayCommand::DrawLine {
                    p0,
                    p1,
                    brush,
                    width,
                    cap,
                } => {
                    if width.is_finite() && *width > 0.0 {
                        let mut pb = PathBuilder::new();
                        pb.move_to(p0[0], p0[1]);
                        pb.line_to(p1[0], p1[1]);
                        if let Some(path) = pb.finish() {
                            let min_x = p0[0].min(p1[0]);
                            let min_y = p0[1].min(p1[1]);
                            let bounds = Rect::new(
                                min_x,
                                min_y,
                                (p0[0] - p1[0]).abs().max(1.0),
                                (p0[1] - p1[1]).abs().max(1.0),
                            );
                            let ts = current_transform.to_tiny_skia();
                            let mask = clip_stack.last();
                            self.stroke_path_with_brush(
                                &path,
                                bounds,
                                brush,
                                *width,
                                *cap,
                                LineJoin::Miter,
                                None,
                                ts,
                                mask,
                            );
                        }
                    }
                }
                DisplayCommand::FillPath {
                    path,
                    brush,
                    even_odd,
                } => {
                    if let Some(sk_path) = vector_path_to_tiny_skia(path) {
                        let rule = if *even_odd {
                            FillRule::EvenOdd
                        } else {
                            FillRule::Winding
                        };
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.fill_path_with_brush(&sk_path, path.bounds(), brush, rule, ts, mask);
                    }
                }
                DisplayCommand::StrokePath {
                    path,
                    brush,
                    width,
                    cap,
                    join,
                    glow,
                } => {
                    if width.is_finite()
                        && *width > 0.0
                        && let Some(sk_path) = vector_path_to_tiny_skia(path)
                    {
                        let ts = current_transform.to_tiny_skia();
                        let mask = clip_stack.last();
                        self.stroke_path_with_brush(
                            &sk_path,
                            path.bounds(),
                            brush,
                            *width,
                            *cap,
                            *join,
                            *glow,
                            ts,
                            mask,
                        );
                    }
                }
                DisplayCommand::DrawTexturedQuad {
                    dst,
                    uv,
                    texture,
                    tint,
                    filter,
                    radii,
                } => {
                    if let Some(tex) = textures.get(*texture) {
                        draw_textured_quad(
                            &mut self.pixmap,
                            &mut self.tinted,
                            *texture,
                            tex,
                            *dst,
                            *uv,
                            *tint,
                            *filter,
                            *radii,
                            current_transform.to_tiny_skia(),
                            clip_stack.last(),
                        );
                    }
                }
                DisplayCommand::DrawGlyphRun { color, glyphs } => {
                    draw_glyph_run(
                        &mut self.pixmap,
                        atlas,
                        *color,
                        glyphs,
                        current_transform,
                        clip_stack.last(),
                    );
                }
            }
        }
        if save_at == Some(list.commands.len()) {
            let at = list.commands.len();
            self.save_snapshot(at, key, list, textures, &clip_layers, &layer_stack, current_transform);
        }
        self.prev_cmds.clone_from(&list.commands);
        // A list that ends inside a clip or layer still shows what was drawn below it.
        while let Some(frame) = clip_layers.pop() {
            self.pop_clip(frame);
        }
        while let Some(frame) = layer_stack.pop() {
            if let Some(below) = frame.prev_pixmap {
                let layer = std::mem::replace(&mut self.pixmap, below);
                composite_layer(&mut self.pixmap, &layer, frame.opacity, None, [0, 0]);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn save_snapshot(
        &mut self,
        at: usize,
        key: (u32, u32, u64),
        list: &DisplayList,
        textures: &TextureStore,
        clips: &[ClipFrame],
        layers: &[LayerFrame],
        transform: Affine2D,
    ) {
        if let Some(old) = self.snapshot.take() {
            self.scratch_pixmaps.push(old.pixmap.take());
            for f in old.clips {
                self.scratch_pixmaps.push(f.below.take());
                self.scratch_masks.push(f.mask.take());
            }
            for f in old.layers {
                self.scratch_pixmaps.extend(f.prev_pixmap.map(Pixmap::take));
            }
        }
        let textures = list.commands[..at]
            .iter()
            .filter_map(|c| match c {
                DisplayCommand::DrawTexturedQuad { texture, .. } => {
                    Some((*texture, textures.get(*texture).map_or(0, |t| t.version)))
                }
                _ => None,
            })
            .collect();
        let px = &mut self.scratch_pixmaps;
        let masks = &mut self.scratch_masks;
        self.snapshot = Some(Snapshot {
            at,
            key,
            textures,
            pixmap: copy_pixmap(px, &self.pixmap),
            clips: clips.iter().map(|f| copy_clip(px, masks, f)).collect(),
            layers: layers.iter().map(|f| copy_layer(px, f)).collect(),
            transform,
            origin: self.origin,
        });
    }

    /// The window in the coordinates of the pixmap drawn into now (blurs clamp to it).
    fn window_in_target(&self) -> [i32; 4] {
        let [ox, oy] = self.origin;
        [-ox, -oy, self.window_px[0] - ox, self.window_px[1] - oy]
    }

    /// Composites a clip's pixmap onto the one below it and keeps its buffers for the next.
    fn pop_clip(&mut self, frame: ClipFrame) {
        let clipped = std::mem::replace(&mut self.pixmap, frame.below);
        composite_layer(&mut self.pixmap, &clipped, 1.0, Some(&frame.mask), frame.at);
        self.origin = frame.prev_origin;
        self.scratch_pixmaps.push(clipped.take());
        self.scratch_masks.push(frame.mask.take());
    }

    pub fn render_and_present(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) -> Result<(), RenderError> {
        self.render_to_pixmap(list, atlas, textures);
        self.present()
    }

    pub fn present(&mut self) -> Result<(), RenderError> {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        match &mut self.presenter {
            Presenter::Headless => Ok(()),
            Presenter::Softbuffer { surface, size, .. } => {
                if *size != (w, h) {
                    let nz_w = NonZeroU32::new(w).ok_or(RenderError::InvalidSize(w, h))?;
                    let nz_h = NonZeroU32::new(h).ok_or(RenderError::InvalidSize(w, h))?;
                    surface
                        .resize(nz_w, nz_h)
                        .map_err(|e| RenderError::Present(e.to_string()))?;
                    *size = (w, h);
                }
                let mut buf = surface
                    .buffer_mut()
                    .map_err(|e| RenderError::Present(e.to_string()))?;
                for (dst, px) in buf.iter_mut().zip(self.pixmap.data().as_chunks::<4>().0.iter()) {
                    let r = px[0] as u32;
                    let g = px[1] as u32;
                    let b = px[2] as u32;
                    let a = px[3] as u32;
                    *dst = (a << 24) | (r << 16) | (g << 8) | b;
                }
                buf.present()
                    .map_err(|e| RenderError::Present(e.to_string()))
            }
            #[cfg(target_os = "linux")]
            Presenter::X11 {
                window,
                conn,
                gc,
                bgra,
            } => present_x11_argb(*window, conn, gc, bgra, w, h, self.pixmap.data()),
        }
    }

    /// Renders `list` at `scale` into an offscreen RGBA8888 PNG buffer (`HOLM_SELFTEST`),
    /// unpremultiplying `tiny-skia` premultiplied RGBA so transparent corners stay `(0,0,0,0)`.
    pub fn render_offscreen_png(
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<Vec<u8>, RenderError> {
        if width == 0 || height == 0 || !scale.is_finite() || scale <= 0.0 {
            return Err(RenderError::InvalidSize(width, height));
        }
        let mut renderer = Self::new(NativeWindow::Headless, width, height, scale);
        renderer.render_to_pixmap(list, atlas, textures);
        let phys_w = renderer.pixmap.width();
        let phys_h = renderer.pixmap.height();
        let straight = unpremultiply_rgba8(renderer.pixmap.data());

        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, phys_w, phys_h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| RenderError::Png(e.to_string()))?;
            writer
                .write_image_data(&straight)
                .map_err(|e| RenderError::Png(e.to_string()))?;
        }
        Ok(png_bytes)
    }

    fn fill_path_with_brush(
        &mut self,
        path: &Path,
        bounds: Rect,
        brush: &Brush,
        rule: FillRule,
        ts: Transform,
        mask: Option<&Mask>,
    ) {
        // A fully transparent fill changes nothing but still cost ~5 ms on a full-window rect.
        if matches!(brush, Brush::Solid(c) if c.a() == 0) {
            return;
        }
        let mut paint = Paint {
            anti_alias: true,
            ..Default::default()
        };
        match brush {
            Brush::PatternTile {
                key,
                width,
                height,
                color,
            } => {
                if !width.is_finite() || !height.is_finite() || *width <= 0.0 || *height <= 0.0 {
                    return;
                }
                let (tw, th) = match key {
                    PatternKey::BlueprintGrid => ((*width as u32).max(4), (*height as u32).max(4)),
                    PatternKey::DotMatrixDots => ((*width as u32).max(2), (*height as u32).max(2)),
                };
                if self.pattern_tiles.len() >= 16 {
                    self.pattern_tiles.clear();
                }
                let tile = self
                    .pattern_tiles
                    .entry((*key, tw, th, color.0))
                    .or_insert_with(|| match key {
                        PatternKey::BlueprintGrid => build_blueprint_tile_sized(tw, th, *color),
                        PatternKey::DotMatrixDots => build_dot_matrix_tile_sized(tw, th, *color),
                    });
                let pattern_ts = Transform::from_scale(
                    (*width / tile.width() as f32).max(0.01),
                    (*height / tile.height() as f32).max(0.01),
                )
                .post_translate(bounds.x, bounds.y);
                paint.shader = Pattern::new(
                    tile.as_ref(),
                    SpreadMode::Repeat,
                    FilterQuality::Nearest,
                    1.0,
                    pattern_ts,
                );
                self.pixmap.fill_path(path, &paint, rule, ts, mask);
            }
            _ => {
                if let Some(shader) = brush_to_tiny_skia_shader(brush, bounds) {
                    paint.shader = shader;
                    self.pixmap.fill_path(path, &paint, rule, ts, mask);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_path_with_brush(
        &mut self,
        path: &Path,
        bounds: Rect,
        brush: &Brush,
        width: f32,
        cap: LineCap,
        join: LineJoin,
        glow: Option<(Color32, f32)>,
        ts: Transform,
        mask: Option<&Mask>,
    ) {
        let stroke = Stroke {
            width,
            miter_limit: 4.0,
            line_cap: match cap {
                LineCap::Butt => SkiaCap::Butt,
                LineCap::Round => SkiaCap::Round,
                LineCap::Square => SkiaCap::Square,
            },
            line_join: match join {
                LineJoin::Miter => SkiaJoin::Miter,
                LineJoin::Round => SkiaJoin::Round,
                LineJoin::Bevel => SkiaJoin::Bevel,
            },
            dash: None,
        };

        if let Some((glow_color, blur_radius)) = glow
            && blur_radius > 0.0
            && glow_color.a() > 0
        {
            let mut g_paint = Paint {
                anti_alias: true,
                ..Default::default()
            };
            g_paint.set_color(glow_color.to_tiny_skia());
            let g_stroke = Stroke {
                width: width + 1.5,
                ..stroke.clone()
            };
            // Miter joins (limit 4) reach at most twice the stroke width past the path.
            let reach = g_stroke.width * 2.0 + 1.0;
            let b = path.bounds();
            let local = Rect::new(
                b.left() - reach,
                b.top() - reach,
                b.width() + reach * 2.0,
                b.height() + reach * 2.0,
            );
            if let Some((mut glow_pm, x0, y0)) = blur_scratch(self.window_in_target(), local, ts, blur_radius) {
                let to_scratch = ts.post_translate(-(x0 as f32), -(y0 as f32));
                glow_pm.stroke_path(path, &g_paint, &g_stroke, to_scratch, None);
                blur_pixmap_separable(&mut glow_pm, blur_radius);
                self.pixmap.draw_pixmap(
                    x0,
                    y0,
                    glow_pm.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    mask,
                );
            }
        }

        if let Some(shader) = brush_to_tiny_skia_shader(brush, bounds) {
            let paint = Paint {
                anti_alias: true,
                shader,
                ..Default::default()
            };
            self.pixmap.stroke_path(path, &paint, &stroke, ts, mask);
        }
    }
}

pub fn unpremultiply_rgba8(premul: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(premul.len());
    for px in premul.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(px);
        } else {
            let a_u = a as u32;
            let r = ((px[0] as u32 * 255 + a_u / 2) / a_u).min(255) as u8;
            let g = ((px[1] as u32 * 255 + a_u / 2) / a_u).min(255) as u8;
            let b = ((px[2] as u32 * 255 + a_u / 2) / a_u).min(255) as u8;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    out
}

fn init_presenter(window: NativeWindow) -> Presenter {
    match window {
        NativeWindow::Headless => Presenter::Headless,
        #[cfg(target_os = "linux")]
        NativeWindow::X11 { window, .. } => Presenter::X11 {
            window: window.get(),
            conn: None,
            gc: None,
            bgra: Vec::new(),
        },
        _ => {
            let arc_win = Arc::new(RwhPlatformWindow::new(window));
            match softbuffer::Context::new(arc_win.clone()) {
                Ok(ctx) => match softbuffer::Surface::new(&ctx, arc_win) {
                    Ok(surface) => Presenter::Softbuffer {
                        _context: ctx,
                        surface,
                        size: (0, 0),
                    },
                    Err(e) => {
                        tracing::warn!(error = %e, "softbuffer::Surface::new failed; falling back to headless buffer");
                        Presenter::Headless
                    }
                },
                Err(e) => {
                    tracing::warn!(error = %e, "softbuffer::Context::new failed; falling back to headless buffer");
                    Presenter::Headless
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn present_x11_argb(
    window: u32,
    conn_opt: &mut Option<Box<x11rb::rust_connection::RustConnection>>,
    gc_opt: &mut Option<u32>,
    bgra: &mut Vec<u8>,
    w: u32,
    h: u32,
    rgba_premul: &[u8],
) -> Result<(), RenderError> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, CreateGCAux, ImageFormat};

    if conn_opt.is_none() {
        let (conn, _screen) = x11rb::rust_connection::RustConnection::connect(None)
            .map_err(|e| RenderError::Present(e.to_string()))?;
        let gc = conn
            .generate_id()
            .map_err(|e| RenderError::Present(e.to_string()))?;
        conn.create_gc(gc, window, &CreateGCAux::new())
            .map_err(|e| RenderError::Present(e.to_string()))?;
        *conn_opt = Some(Box::new(conn));
        *gc_opt = Some(gc);
    }

    let conn = conn_opt.as_ref().unwrap();
    let gc = gc_opt.unwrap();

    // X11 ZPixmap expects BGRA bytes on little-endian 32-bit ARGB visuals.
    bgra.clear();
    for px in rgba_premul.as_chunks::<4>().0 {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }

    let width_u16 = u16::try_from(w).map_err(|_| RenderError::InvalidSize(w, h))?;
    let _height_u16 = u16::try_from(h).map_err(|_| RenderError::InvalidSize(w, h))?;
    let row_bytes = (w as usize) * 4;
    let max_rows = (65536usize / row_bytes.max(1)).max(1).min(h as usize);

    let mut y = 0usize;
    while y < h as usize {
        let rows = (h as usize - y).min(max_rows);
        let start = y * row_bytes;
        let end = start + rows * row_bytes;
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            window,
            gc,
            width_u16,
            rows as u16,
            0,
            y as i16,
            0,
            32,
            &bgra[start..end],
        )
        .map_err(|e| RenderError::Present(e.to_string()))?;
        y += rows;
    }
    conn.flush()
        .map_err(|e| RenderError::Present(e.to_string()))
}

fn brush_to_tiny_skia_shader(brush: &Brush, bounds: Rect) -> Option<tiny_skia::Shader<'static>> {
    match brush {
        Brush::Solid(c) => Some(tiny_skia::Shader::SolidColor(c.to_tiny_skia())),
        Brush::LinearGradient { start, end, stops } => {
            let sk_stops = to_skia_stops(stops)?;
            let p0 = tiny_skia::Point::from_xy(
                bounds.x + start[0] * bounds.width,
                bounds.y + start[1] * bounds.height,
            );
            let p1 = tiny_skia::Point::from_xy(
                bounds.x + end[0] * bounds.width,
                bounds.y + end[1] * bounds.height,
            );
            LinearGradient::new(p0, p1, sk_stops, SpreadMode::Pad, Transform::identity())
        }
        Brush::RadialGradient {
            center,
            origin,
            radius,
            stops,
        } => {
            let sk_stops = to_skia_stops(stops)?;
            let rx = (radius[0] * bounds.width).max(0.01);
            let ry = (radius[1] * bounds.height).max(0.01);
            let cx = bounds.x + center[0] * bounds.width;
            let cy = bounds.y + center[1] * bounds.height;
            let ox = bounds.x + origin[0] * bounds.width;
            let oy = bounds.y + origin[1] * bounds.height;
            if (rx - ry).abs() < 0.01 {
                RadialGradient::new(
                    tiny_skia::Point::from_xy(ox, oy),
                    0.0,
                    tiny_skia::Point::from_xy(cx, cy),
                    rx,
                    sk_stops,
                    SpreadMode::Pad,
                    Transform::identity(),
                )
            } else {
                let ts = Transform::from_translate(cx, cy)
                    .pre_scale(rx, ry);
                let local_ox = (ox - cx) / rx;
                let local_oy = (oy - cy) / ry;
                RadialGradient::new(
                    tiny_skia::Point::from_xy(local_ox, local_oy),
                    0.0,
                    tiny_skia::Point::from_xy(0.0, 0.0),
                    1.0,
                    sk_stops,
                    SpreadMode::Pad,
                    ts,
                )
            }
        }
        Brush::ConicGradient {
            center,
            angle_deg,
            stops,
        } => {
            let sk_stops = to_skia_stops(stops)?;
            let cx = bounds.x + center[0] * bounds.width;
            let cy = bounds.y + center[1] * bounds.height;
            // Avalonia ConicGradient angle=0 points straight up (-Y), while tiny-skia SweepGradient
            // starts at +X (3 o'clock). Rotate by (angle_deg - 90) around (cx, cy).
            let ts = Transform::from_rotate_at(*angle_deg - 90.0, cx, cy);
            SweepGradient::new(
                tiny_skia::Point::from_xy(cx, cy),
                0.0,
                360.0,
                sk_stops,
                SpreadMode::Pad,
                ts,
            )
        }
        Brush::PatternTile { color, .. } => {
            Some(tiny_skia::Shader::SolidColor(color.to_tiny_skia()))
        }
    }
}

fn to_skia_stops(stops: &[GradientStop]) -> Option<Vec<SkiaStop>> {
    if stops.is_empty() {
        return None;
    }
    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| {
        a.offset
            .partial_cmp(&b.offset)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Some(
        sorted
            .iter()
            .map(|s| SkiaStop::new(s.offset.clamp(0.0, 1.0), s.color.to_tiny_skia()))
            .collect(),
    )
}

/// An empty buffer from `pool` for `n` bytes: the smallest that holds them, else one that grows.
fn pick_buf(pool: &mut Vec<Vec<u8>>, n: usize) -> Vec<u8> {
    let fits = pool
        .iter()
        .enumerate()
        .filter(|(_, b)| b.capacity() >= n)
        .min_by_key(|(_, b)| b.capacity())
        .map(|(i, _)| i);
    let mut buf = fits.or(pool.len().checked_sub(1)).map(|i| pool.swap_remove(i)).unwrap_or_default();
    buf.clear();
    buf
}

/// A zeroed buffer of `n` bytes from `pool`.
fn take_buf(pool: &mut Vec<Vec<u8>>, n: usize) -> Vec<u8> {
    let mut buf = pick_buf(pool, n);
    buf.resize(n, 0);
    buf
}

fn copy_pixmap(pool: &mut Vec<Vec<u8>>, src: &Pixmap) -> Pixmap {
    let mut buf = pick_buf(pool, src.data().len());
    buf.extend_from_slice(src.data());
    let size = IntSize::from_wh(src.width(), src.height()).expect("pixmap size");
    Pixmap::from_vec(buf, size).expect("pixmap copy")
}

fn copy_clip(px: &mut Vec<Vec<u8>>, masks: &mut Vec<Vec<u8>>, f: &ClipFrame) -> ClipFrame {
    let mut buf = pick_buf(masks, f.mask.data().len());
    buf.extend_from_slice(f.mask.data());
    let size = IntSize::from_wh(f.mask.width(), f.mask.height()).expect("mask size");
    ClipFrame {
        mask: Mask::from_vec(buf, size).expect("mask copy"),
        below: copy_pixmap(px, &f.below),
        at: f.at,
        prev_transform: f.prev_transform,
        prev_origin: f.prev_origin,
    }
}

fn copy_layer(px: &mut Vec<Vec<u8>>, f: &LayerFrame) -> LayerFrame {
    LayerFrame {
        prev_pixmap: f.prev_pixmap.as_ref().map(|p| copy_pixmap(px, p)),
        prev_transform: f.prev_transform,
        opacity: f.opacity,
        transform: f.transform,
    }
}

fn take_pixmap(pool: &mut Vec<Vec<u8>>, w: u32, h: u32) -> Pixmap {
    let size = IntSize::from_wh(w, h).expect("scratch size");
    Pixmap::from_vec(take_buf(pool, w as usize * h as usize * 4), size).expect("scratch pixmap")
}

fn take_mask(pool: &mut Vec<Vec<u8>>, w: u32, h: u32) -> Mask {
    let size = IntSize::from_wh(w, h).expect("scratch size");
    Mask::from_vec(take_buf(pool, w as usize * h as usize), size).expect("scratch mask")
}

/// The pixels `local` covers under `ts`, grown by `margin` and kept inside `bounds`
/// (`[x0, y0, x1, y1]`); `None` when nothing is left.
fn device_region(local: Rect, ts: Transform, margin: f32, bounds: [i32; 4]) -> Option<[i32; 4]> {
    let mut pts = [
        tiny_skia::Point::from_xy(local.x, local.y),
        tiny_skia::Point::from_xy(local.right(), local.y),
        tiny_skia::Point::from_xy(local.x, local.bottom()),
        tiny_skia::Point::from_xy(local.right(), local.bottom()),
    ];
    ts.map_points(&mut pts);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        if !p.x.is_finite() || !p.y.is_finite() {
            return None;
        }
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let clamp = |v: f32, lo: i32, hi: i32| v.clamp(lo as f32, hi as f32) as i32;
    let r = [
        clamp((x0 - margin).floor(), bounds[0], bounds[2]),
        clamp((y0 - margin).floor(), bounds[1], bounds[3]),
        clamp((x1 + margin).ceil(), bounds[0], bounds[2]),
        clamp((y1 + margin).ceil(), bounds[1], bounds[3]),
    ];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

/// An empty pixmap over the part of the window (`window`, in the target's coordinates) a blur
/// of what is drawn inside `local` can reach, with its offset in the target. Past three box
/// radii a full-window blur stays at zero, so blurring only this part gives the same pixels.
fn blur_scratch(
    window: [i32; 4],
    local: Rect,
    ts: Transform,
    blur_radius: f32,
) -> Option<(Pixmap, i32, i32)> {
    let margin = (3 * blur_box_radius(blur_radius) + 2) as f32;
    let [x0, y0, x1, y1] = device_region(local, ts, margin, window)?;
    let pm = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32)?;
    Some((pm, x0, y0))
}

fn clip_path(shape: &ClipShape) -> Option<Path> {
    match shape {
        ClipShape::Rect(r) => tiny_skia::Rect::from_xywh(r.x, r.y, r.width, r.height)
            .map(PathBuilder::from_rect),
        ClipShape::RoundedRect { rect, radii } => build_rounded_rect_path(*rect, *radii),
        ClipShape::NotchOutline { x, y, w, h, r, ear } => {
            let vp = ClipShape::notch_outline_path(*x, *y, *w, *h, *r, *ear);
            vector_path_to_tiny_skia(&vp)
        }
        ClipShape::Path(vp) => vector_path_to_tiny_skia(vp),
    }
}

/// Source-over of a premultiplied layer at `opacity`, through `mask` (the layer's size), onto
/// `dst` with the layer's top left at `at`. tiny-skia's `draw_pixmap` took ~8 ms for a full 2x
/// notch window; this skips empty pixels.
fn composite_layer(
    dst: &mut Pixmap,
    src: &Pixmap,
    opacity: f32,
    mask: Option<&Mask>,
    at: [usize; 2],
) {
    let op = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let mask = mask.map(|m| m.data());
    let (dw, dh) = (dst.width() as usize, dst.height() as usize);
    let sw = src.width() as usize;
    let w = sw.min(dw.saturating_sub(at[0]));
    let h = (src.height() as usize).min(dh.saturating_sub(at[1]));
    let dst_px = dst.data_mut().as_chunks_mut::<4>().0;
    let src_px = src.data().as_chunks::<4>().0;
    for y in 0..h {
        let d_row = (y + at[1]) * dw + at[0];
        for x in 0..w {
            let i = y * sw + x;
            let s = &src_px[i];
            if s[3] == 0 {
                continue;
            }
            // Coverage 0..=255 of this pixel: layer opacity times clip mask.
            let k = match mask {
                Some(m) => div255(op * m[i] as u32),
                None => op,
            };
            if k == 0 {
                continue;
            }
            let d = &mut dst_px[d_row + x];
            if k == 255 && s[3] == 255 {
                *d = *s;
                continue;
            }
            let inv = 255 - div255(s[3] as u32 * k);
            let (sp, dp) = (u32::from_le_bytes(*s), u32::from_le_bytes(*d));
            let rb = div255_lanes((sp & LANES) * k + (dp & LANES) * inv);
            let ag = div255_lanes(((sp >> 8) & LANES) * k + ((dp >> 8) & LANES) * inv);
            *d = (rb | (ag << 8)).to_le_bytes();
        }
    }
}

/// Two 8-bit channels in one `u32`, 16 bits apart.
const LANES: u32 = 0x00FF_00FF;

/// `div255` on both 16-bit halves at once (each half at most `255 * 255 + 127`).
#[inline]
fn div255_lanes(v: u32) -> u32 {
    let t = v + 0x0080_0080;
    ((t + ((t >> 8) & LANES)) >> 8) & LANES
}

/// Rounded `x / 255` for `x <= 255 * 255 * 2`, without a division.
#[inline]
fn div255(x: u32) -> u32 {
    let x = x + 128;
    (x + (x >> 8)) >> 8
}

/// The album wash: an ellipse filled with a centred radial gradient that fades to nothing at
/// its edge. tiny-skia took ~10 ms for each on a 2x display, a third of the opening frame; a
/// table over the squared radius does it in about 2 ms. Returns false for anything else.
fn fill_soft_radial_ellipse(
    dst: &mut Pixmap,
    center: [f32; 2],
    rx: f32,
    ry: f32,
    brush: &Brush,
    m: [f32; 6],
) -> bool {
    let Brush::RadialGradient {
        center: c,
        origin: o,
        radius: r,
        stops,
    } = brush
    else {
        return false;
    };
    let half = [0.5_f32, 0.5];
    // Only the plain case: gradient centred on the ellipse and ending on its edge with alpha 0
    // (so the edge needs no anti-aliasing), under a scale-and-move transform.
    if *c != half || *o != half || *r != half || m[1] != 0.0 || m[2] != 0.0 {
        return false;
    }
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return false;
    };
    // tiny-skia clamps offsets to 0..=1; outside that the fade would not end on the edge.
    if last.color.a() != 0
        || first.offset < 0.0
        || last.offset > 1.0
        || stops.windows(2).any(|w| w[1].offset < w[0].offset)
    {
        return false;
    }
    let (cx, cy) = (m[0] * center[0] + m[4], m[3] * center[1] + m[5]);
    let (rx, ry) = ((m[0] * rx).abs(), (m[3] * ry).abs());
    if !(rx.is_finite() && ry.is_finite() && cx.is_finite() && cy.is_finite()) || rx < 1.0 || ry < 1.0 {
        return false;
    }

    // Premultiplied colour for each step of the squared radius.
    const N: usize = 4096;
    let rgba = |c: Color32| [c.r() as f32, c.g() as f32, c.b() as f32, c.a() as f32];
    let mut lut = vec![0u32; N];
    for (i, out) in lut.iter_mut().enumerate() {
        let t = (i as f32 / (N - 1) as f32).sqrt();
        let col = if t <= first.offset {
            rgba(first.color)
        } else if let Some(w) = stops.windows(2).find(|w| t <= w[1].offset) {
            let span = w[1].offset - w[0].offset;
            let f = if span > 0.0 { (t - w[0].offset) / span } else { 1.0 };
            let (a, b) = (rgba(w[0].color), rgba(w[1].color));
            [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * f)
        } else {
            rgba(last.color)
        };
        let alpha = col[3] / 255.0;
        *out = u32::from_le_bytes([
            (col[0] * alpha).round() as u8,
            (col[1] * alpha).round() as u8,
            (col[2] * alpha).round() as u8,
            col[3].round() as u8,
        ]);
    }

    let (w, h) = (dst.width() as usize, dst.height() as usize);
    let y0 = (cy - ry).floor().max(0.0) as usize;
    let y1 = ((cy + ry).ceil().max(0.0) as usize).min(h);
    let data = dst.data_mut();
    for y in y0..y1 {
        let ny = (y as f32 + 0.5 - cy) / ry;
        let ny2 = ny * ny;
        if ny2 >= 1.0 {
            continue;
        }
        let half_w = rx * (1.0 - ny2).sqrt();
        let x0 = (cx - half_w).floor().max(0.0) as usize;
        let x1 = ((cx + half_w).ceil().max(0.0) as usize).min(w);
        if x0 >= x1 {
            continue;
        }
        for (x, d) in data[(y * w + x0) * 4..(y * w + x1) * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let nx = ((x0 + x) as f32 + 0.5 - cx) / rx;
            let t2 = nx * nx + ny2;
            if t2 >= 1.0 {
                continue;
            }
            let s = lut[(t2 * (N - 1) as f32) as usize];
            let inv = 255 - (s >> 24);
            if inv == 255 {
                continue;
            }
            // Premultiplied source over: no channel can pass 255, so the halves never carry.
            let dp = u32::from_le_bytes(*d);
            let rb = div255_lanes((dp & LANES) * inv);
            let ag = div255_lanes(((dp >> 8) & LANES) * inv);
            *d = (s + (rb | (ag << 8))).to_le_bytes();
        }
    }
    true
}

pub(crate) fn build_rounded_rect_path(rect: Rect, radii: [f32; 4]) -> Option<Path> {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    let max_r = (rect.width * 0.5).min(rect.height * 0.5);
    let [tl, tr, br, bl] = [
        radii[0].clamp(0.0, max_r),
        radii[1].clamp(0.0, max_r),
        radii[2].clamp(0.0, max_r),
        radii[3].clamp(0.0, max_r),
    ];
    if tl <= 0.0 && tr <= 0.0 && br <= 0.0 && bl <= 0.0 {
        let r = tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.width, rect.height)?;
        return Some(PathBuilder::from_rect(r));
    }

    const KAPPA: f32 = 0.552_284_8;
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.right();
    let y1 = rect.bottom();

    let mut pb = PathBuilder::new();
    pb.move_to(x0 + tl, y0);
    pb.line_to(x1 - tr, y0);
    if tr > 0.0 {
        let k = tr * KAPPA;
        pb.cubic_to(x1 - tr + k, y0, x1, y0 + tr - k, x1, y0 + tr);
    }
    pb.line_to(x1, y1 - br);
    if br > 0.0 {
        let k = br * KAPPA;
        pb.cubic_to(x1, y1 - br + k, x1 - br + k, y1, x1 - br, y1);
    }
    pb.line_to(x0 + bl, y1);
    if bl > 0.0 {
        let k = bl * KAPPA;
        pb.cubic_to(x0 + bl - k, y1, x0, y1 - bl + k, x0, y1 - bl);
    }
    pb.line_to(x0, y0 + tl);
    if tl > 0.0 {
        let k = tl * KAPPA;
        pb.cubic_to(x0, y0 + tl - k, x0 + tl - k, y0, x0 + tl, y0);
    }
    pb.close();
    pb.finish()
}

pub(crate) fn build_ellipse_path(center: [f32; 2], rx: f32, ry: f32) -> Option<Path> {
    if rx <= 0.0 || ry <= 0.0 {
        return None;
    }
    const KAPPA: f32 = 0.552_284_8;
    let [cx, cy] = center;
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - ry);
    pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    pb.close();
    pb.finish()
}

pub(crate) fn vector_path_to_tiny_skia(vp: &crate::display_list::VectorPath) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mut cur = [0.0f32, 0.0f32];
    let mut start = [0.0f32, 0.0f32];
    for &seg in &vp.segments {
        match seg {
            PathSegment::MoveTo(p) => {
                pb.move_to(p[0], p[1]);
                cur = p;
                start = p;
            }
            PathSegment::LineTo(p) => {
                pb.line_to(p[0], p[1]);
                cur = p;
            }
            PathSegment::QuadTo(c, p) => {
                pb.quad_to(c[0], c[1], p[0], p[1]);
                cur = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                pb.cubic_to(c1[0], c1[1], c2[0], c2[1], p[0], p[1]);
                cur = p;
            }
            PathSegment::ArcTo {
                rx,
                ry,
                x_rot_deg,
                large_arc,
                sweep_cw,
                end,
            } => {
                svg_arc_to_cubics(cur, rx, ry, x_rot_deg, large_arc, sweep_cw, end, |c1, c2, p| {
                    pb.cubic_to(c1[0], c1[1], c2[0], c2[1], p[0], p[1]);
                });
                cur = end;
            }
            PathSegment::Close => {
                pb.close();
                cur = start;
            }
        }
    }
    pb.finish()
}

/// Converts an SVG elliptical arc segment into cubic Bezier curves.
#[allow(clippy::too_many_arguments)]
pub(crate) fn svg_arc_to_cubics(
    start: [f32; 2],
    rx_in: f32,
    ry_in: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep_cw: bool,
    end: [f32; 2],
    mut emit_cubic: impl FnMut([f32; 2], [f32; 2], [f32; 2]),
) {
    if (start[0] - end[0]).abs() < 1e-6 && (start[1] - end[1]).abs() < 1e-6 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-6 || ry < 1e-6 {
        emit_cubic(start, end, end);
        return;
    }

    let phi = x_rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();

    let dx2 = (start[0] - end[0]) * 0.5;
    let dy2 = (start[1] - end[1]) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let x1p_sq = x1p * x1p;
    let y1p_sq = y1p * y1p;

    let lambda = x1p_sq / rx_sq + y1p_sq / ry_sq;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx_sq = rx * rx;
    let ry_sq = ry * ry;
    let num = (rx_sq * ry_sq - rx_sq * y1p_sq - ry_sq * x1p_sq).max(0.0);
    let den = (rx_sq * y1p_sq + ry_sq * x1p_sq).max(1e-12);
    let coef = (num / den).sqrt() * if large_arc == sweep_cw { -1.0 } else { 1.0 };

    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);

    let cx = cos_phi * cxp - sin_phi * cyp + (start[0] + end[0]) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (start[1] + end[1]) * 0.5;

    let vec_angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-12);
        let arg = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 { -arg } else { arg }
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = vec_angle(1.0, 0.0, ux, uy);
    let mut dtheta = vec_angle(ux, uy, vx, vy);
    if !sweep_cw && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep_cw && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let segs = ((dtheta.abs() / (std::f32::consts::FRAC_PI_2)).ceil() as usize).max(1);
    let delta = dtheta / segs as f32;
    let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

    for i in 0..segs {
        let t1 = theta1 + delta * i as f32;
        let t2 = t1 + delta;
        let (s1, c1) = t1.sin_cos();
        let (s2, c2) = t2.sin_cos();

        let p1x = c1 - alpha * s1;
        let p1y = s1 + alpha * c1;
        let p2x = c2 + alpha * s2;
        let p2y = s2 - alpha * c2;

        let map_pt = |px: f32, py: f32| -> [f32; 2] {
            let ex = rx * px;
            let ey = ry * py;
            [
                cos_phi * ex - sin_phi * ey + cx,
                sin_phi * ex + cos_phi * ey + cy,
            ]
        };

        let c_pt1 = map_pt(p1x, p1y);
        let c_pt2 = map_pt(p2x, p2y);
        let e_pt = if i + 1 == segs { end } else { map_pt(c2, s2) };
        emit_cubic(c_pt1, c_pt2, e_pt);
    }
}

fn draw_box_shadow(
    dst: &mut Pixmap,
    window: [i32; 4],
    rect: Rect,
    radii: [f32; 4],
    shadow: BoxShadow,
    ts: Transform,
    mask: Option<&Mask>,
) {
    if shadow.color.a() == 0 {
        return;
    }
    let sh_rect = rect.outset(shadow.spread);
    let shifted = Rect::new(
        sh_rect.x + shadow.offset[0],
        sh_rect.y + shadow.offset[1],
        sh_rect.width,
        sh_rect.height,
    );
    let Some(path) = build_rounded_rect_path(shifted, radii) else {
        return;
    };

    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color(shadow.color.to_tiny_skia());

    if shadow.blur_radius <= 0.05 {
        dst.fill_path(&path, &paint, FillRule::Winding, ts, mask);
        return;
    }

    let local = Rect::new(shifted.x - 1.0, shifted.y - 1.0, shifted.width + 2.0, shifted.height + 2.0);
    if let Some((mut shadow_pm, x0, y0)) = blur_scratch(window, local, ts, shadow.blur_radius) {
        let to_scratch = ts.post_translate(-(x0 as f32), -(y0 as f32));
        shadow_pm.fill_path(&path, &paint, FillRule::Winding, to_scratch, None);
        blur_pixmap_separable(&mut shadow_pm, shadow.blur_radius);
        let pp = PixmapPaint::default();
        dst.draw_pixmap(x0, y0, shadow_pm.as_ref(), &pp, Transform::identity(), mask);
    }
}

/// Radius of each of the three box passes of `blur_pixmap_separable`.
fn blur_box_radius(blur_radius: f32) -> usize {
    let r = (blur_radius.ceil() as usize).clamp(1, 24);
    ((r as f32) * 0.55).round().max(1.0) as usize
}

/// 3-pass integer box blur approximating a Gaussian, edges clamped.
fn blur_pixmap_separable(pm: &mut Pixmap, blur_radius: f32) {
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let box_r = blur_box_radius(blur_radius);
    let data = pm.data_mut();
    let mut temp = vec![0u8; data.len()];
    for _ in 0..3 {
        for y in 0..h {
            box_line(&data[y * w * 4..], &mut temp[y * w * 4..], w, 4, box_r);
        }
        for x in 0..w {
            box_line(&temp[x * 4..], &mut data[x * 4..], h, w * 4, box_r);
        }
    }
}

/// One line of `n` RGBA pixels `stride` bytes apart: each the truncated mean of the
/// `2 * r + 1` around it, with the end pixels repeated. A running sum, same results as summing.
fn box_line(src: &[u8], dst: &mut [u8], n: usize, stride: usize, r: usize) {
    let kernel = (2 * r + 1) as u32;
    let at = |i: usize, c: usize| src[i.min(n - 1) * stride + c] as u32;
    let mut acc = [0u32; 4];
    for (c, a) in acc.iter_mut().enumerate() {
        *a = at(0, c) * (r as u32 + 1) + (1..=r).map(|d| at(d, c)).sum::<u32>();
    }
    for x in 0..n {
        for (c, a) in acc.iter_mut().enumerate() {
            dst[x * stride + c] = (*a / kernel) as u8;
            *a = *a + at(x + r + 1, c) - at(x.saturating_sub(r), c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_textured_quad(
    dst: &mut Pixmap,
    tinted: &mut FxHashMap<(TextureId, u32), (u64, Pixmap)>,
    texture: TextureId,
    tex: &crate::renderer::UploadedTexture,
    dst_rect: Rect,
    uv: Rect,
    tint: Color32,
    filter: TextureFilter,
    radii: [f32; 4],
    ts: Transform,
    clip_mask: Option<&Mask>,
) {
    if dst_rect.is_empty() || tex.width == 0 || tex.height == 0 || tint.a() == 0 {
        return;
    }
    let Some(src_size) = IntSize::from_wh(tex.width, tex.height) else {
        return;
    };
    let src_pm: PixmapRef<'_> = if tint == Color32::WHITE {
        let Some(pm) = PixmapRef::from_bytes(&tex.rgba_premul, tex.width, tex.height) else {
            return;
        };
        pm
    } else {
        let key = (texture, tint.0);
        if !tinted.get(&key).is_some_and(|(v, _)| *v == tex.version) {
            // shortcut: dropped whole when full; an LRU only if many tints show up at once.
            if tinted.len() >= 32 {
                tinted.clear();
            }
            let mut src_bytes = tex.rgba_premul.clone();
            let [tr, tg, tb, ta] =
                [tint.r() as u32, tint.g() as u32, tint.b() as u32, tint.a() as u32];
            for px in src_bytes.as_chunks_mut::<4>().0 {
                px[0] = ((px[0] as u32 * tr * ta + 32512) / 65025) as u8;
                px[1] = ((px[1] as u32 * tg * ta + 32512) / 65025) as u8;
                px[2] = ((px[2] as u32 * tb * ta + 32512) / 65025) as u8;
                px[3] = ((px[3] as u32 * ta + 127) / 255) as u8;
            }
            let Some(pm) = Pixmap::from_vec(src_bytes, src_size) else {
                return;
            };
            tinted.insert(key, (tex.version, pm));
        }
        tinted[&key].1.as_ref()
    };

    let uv_x = (uv.x * tex.width as f32).max(0.0);
    let uv_y = (uv.y * tex.height as f32).max(0.0);
    let uv_w = (uv.width * tex.width as f32).max(0.001);
    let uv_h = (uv.height * tex.height as f32).max(0.001);

    let sx = dst_rect.width / uv_w;
    let sy = dst_rect.height / uv_h;
    let pattern_ts = Transform::from_translate(-uv_x, -uv_y)
        .post_scale(sx, sy)
        .post_translate(dst_rect.x, dst_rect.y);

    let quality = match filter {
        TextureFilter::Linear => FilterQuality::Bilinear,
        TextureFilter::Nearest => FilterQuality::Nearest,
    };

    let Some(path) = build_rounded_rect_path(dst_rect, radii) else {
        return;
    };
    let paint = Paint {
        anti_alias: true,
        shader: Pattern::new(
            src_pm,
            SpreadMode::Pad,
            quality,
            1.0,
            pattern_ts,
        ),
        ..Default::default()
    };
    dst.fill_path(&path, &paint, FillRule::Winding, ts, clip_mask);
}

fn draw_glyph_run(
    dst: &mut Pixmap,
    atlas: &GlyphAtlas,
    color: Color32,
    glyphs: &[crate::display_list::PositionedGlyph],
    transform: Affine2D,
    clip_mask: Option<&Mask>,
) {
    if color.a() == 0 || glyphs.is_empty() || atlas.width == 0 || atlas.height == 0 {
        return;
    }
    let dst_w = dst.width() as i32;
    let dst_h = dst.height() as i32;
    let [sr, sg, sb, sa] = color.to_premul_rgba_f32();
    let mask_data = clip_mask.map(|m| m.data());
    let dst_data = dst.data_mut();
    let atlas_w = atlas.width as usize;
    let atlas_h = atlas.height as usize;

    for g in glyphs {
        if !g.x.is_finite() || !g.y.is_finite() {
            continue;
        }
        let Some(entry) = atlas.get(&g.glyph_key) else {
            continue;
        };
        if entry.width == 0 || entry.height == 0 {
            continue;
        }
        let entry_x = entry.x as usize;
        let entry_y = entry.y as usize;
        let ew = entry.width as usize;
        let eh = entry.height as usize;
        if entry_x + ew > atlas_w || entry_y + eh > atlas_h {
            continue;
        }

        // The atlas entry is in device pixels; the run's coordinates are logical.
        let rs = g.glyph_key.raster_scale();
        let gx = ((g.x * rs).floor() + entry.left as f32) / rs;
        let gy = ((g.y * rs).floor() - entry.top as f32) / rs;
        let gw = entry.width as f32 / rs;
        let gh = entry.height as f32 / rs;

        let glyph_to_phys = transform * Affine2D::translate(gx, gy);
        let Some(phys_to_glyph) = glyph_to_phys.inverse() else {
            continue;
        };
        if !phys_to_glyph.m.iter().all(|v| v.is_finite()) {
            continue;
        }

        let corners = [
            glyph_to_phys.transform_point(0.0, 0.0),
            glyph_to_phys.transform_point(gw, 0.0),
            glyph_to_phys.transform_point(0.0, gh),
            glyph_to_phys.transform_point(gw, gh),
        ];
        if !corners
            .iter()
            .all(|c| c[0].is_finite() && c[1].is_finite())
        {
            continue;
        }

        let min_x_f = corners.iter().map(|c| c[0]).fold(f32::INFINITY, f32::min);
        let max_x_f = corners.iter().map(|c| c[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y_f = corners.iter().map(|c| c[1]).fold(f32::INFINITY, f32::min);
        let max_y_f = corners.iter().map(|c| c[1]).fold(f32::NEG_INFINITY, f32::max);

        let min_x = min_x_f.floor().clamp(0.0, dst_w as f32) as i32;
        let max_x = max_x_f.ceil().clamp(0.0, dst_w as f32) as i32;
        let min_y = min_y_f.floor().clamp(0.0, dst_h as f32) as i32;
        let max_y = max_y_f.ceil().clamp(0.0, dst_h as f32) as i32;
        if min_x >= max_x || min_y >= max_y {
            continue;
        }

        for py in min_y..max_y {
            let dst_row = py as usize * dst_w as usize;
            let py_c = py as f32 + 0.5;
            for px in min_x..max_x {
                let [lx, ly] = phys_to_glyph.transform_point(px as f32 + 0.5, py_c);
                if lx < 0.0 || lx >= gw || ly < 0.0 || ly >= gh {
                    continue;
                }
                let col = ((lx * rs).floor().max(0.0) as usize).min(ew - 1);
                let row = ((ly * rs).floor().max(0.0) as usize).min(eh - 1);

                let mut cov =
                    atlas.pixels[(entry_y + row) * atlas_w + entry_x + col] as f32 / 255.0;
                if cov <= 0.0 {
                    continue;
                }
                if let Some(m) = mask_data {
                    cov *= m[dst_row + px as usize] as f32 / 255.0;
                    if cov <= 0.0 {
                        continue;
                    }
                }

                let idx = (dst_row + px as usize) * 4;
                let src_a = sa * cov;
                let inv_a = 1.0 - src_a;
                let dr = dst_data[idx] as f32 / 255.0;
                let dg = dst_data[idx + 1] as f32 / 255.0;
                let db = dst_data[idx + 2] as f32 / 255.0;
                let da = dst_data[idx + 3] as f32 / 255.0;

                dst_data[idx] = ((sr * cov + dr * inv_a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                dst_data[idx + 1] = ((sg * cov + dg * inv_a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                dst_data[idx + 2] = ((sb * cov + db * inv_a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                dst_data[idx + 3] = ((src_a + da * inv_a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }
}

pub(crate) fn build_blueprint_tile_sized(w: u32, h: u32, color: Color32) -> Pixmap {
    let mut pm = Pixmap::new(w.max(2), h.max(2)).expect("blueprint tile");
    pm.fill(Color::TRANSPARENT);
    let pw = pm.width() as usize;
    let ph = pm.height() as usize;
    let data = pm.data_mut();

    let premul_rgba = |c: Color32| -> [u8; 4] {
        let a = c.a();
        let r = ((c.r() as u16 * a as u16 + 127) / 255) as u8;
        let g = ((c.g() as u16 * a as u16 + 127) / 255) as u8;
        let b = ((c.b() as u16 * a as u16 + 127) / 255) as u8;
        [r, g, b, a]
    };

    let major = premul_rgba(color);
    let minor_a = ((color.a() as u32 * 0x0E + 0x12) / 0x25).min(255) as u8;
    let minor = premul_rgba(color.with_alpha(minor_a));

    // Subdivide into 4 equal cells (8px spacing on a 32x32 tile) matching DesignDetail.cs:56-61.
    let step_x = (pw / 4).max(1);
    let step_y = (ph / 4).max(1);
    for gy in (0..ph).step_by(step_y) {
        let px = if gy == 0 { major } else { minor };
        for x in 0..pw {
            let idx = (gy * pw + x) * 4;
            data[idx..idx + 4].copy_from_slice(&px);
        }
    }
    for gx in (0..pw).step_by(step_x) {
        let px = if gx == 0 { major } else { minor };
        for y in 0..ph {
            if y % step_y == 0 {
                continue;
            }
            let idx = (y * pw + gx) * 4;
            data[idx..idx + 4].copy_from_slice(&px);
        }
    }
    pm
}

pub(crate) fn build_dot_matrix_tile_sized(w: u32, h: u32, color: Color32) -> Pixmap {
    let mut pm = Pixmap::new(w.max(2), h.max(2)).expect("dot tile");
    pm.fill(Color::TRANSPARENT);
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    paint.set_color(color.to_tiny_skia());
    if let Some(p) = PathBuilder::from_circle(pm.width() as f32 * 0.5, pm.height() as f32 * 0.5, 0.9) {
        pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
    pm
}


#[cfg(test)]
mod composite_layer_tests {
    use super::*;
    use tiny_skia::BlendMode;

    #[test]
    fn matches_tiny_skia_source_over() {
        let mut layer = Pixmap::new(8, 8).unwrap();
        layer.fill(Color::from_rgba8(200, 40, 10, 180));
        let mut mask = Mask::new(8, 8).unwrap();
        for (i, m) in mask.data_mut().iter_mut().enumerate() {
            *m = (i * 4) as u8;
        }
        let mut ours = Pixmap::new(8, 8).unwrap();
        ours.fill(Color::from_rgba8(10, 90, 220, 255));
        let mut theirs = ours.clone();
        composite_layer(&mut ours, &layer, 0.6, Some(&mask), [0, 0]);
        let paint = PixmapPaint {
            opacity: 0.6,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        theirs.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), Some(&mask));
        for (a, b) in ours.data().iter().zip(theirs.data()) {
            assert!(a.abs_diff(*b) <= 2, "{a} vs {b}");
        }
    }

    /// The blur as it was: each output pixel summed over its whole box.
    fn blur_by_summing(pm: &mut Pixmap, blur_radius: f32) {
        let (w, h) = (pm.width() as isize, pm.height() as isize);
        let r = blur_box_radius(blur_radius) as isize;
        let kernel = (2 * r + 1) as u32;
        for _ in 0..3 {
            for horizontal in [true, false] {
                let s = pm.data().to_vec();
                let out = pm.data_mut();
                for y in 0..h {
                    for x in 0..w {
                        for c in 0..4 {
                            let sum: u32 = (-r..=r)
                                .map(|k| {
                                    let (sx, sy) = if horizontal {
                                        ((x + k).clamp(0, w - 1), y)
                                    } else {
                                        (x, (y + k).clamp(0, h - 1))
                                    };
                                    s[((sy * w + sx) * 4) as usize + c] as u32
                                })
                                .sum();
                            out[((y * w + x) * 4) as usize + c] = (sum / kernel) as u8;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn running_sum_blur_matches_summing() {
        let mut pm = Pixmap::new(37, 23).unwrap();
        for (i, b) in pm.data_mut().iter_mut().enumerate() {
            *b = ((i * 2_654_435_761) >> 7) as u8;
        }
        for radius in [1.0, 3.0, 6.5, 30.0] {
            let mut ours = pm.clone();
            let mut theirs = pm.clone();
            blur_pixmap_separable(&mut ours, radius);
            blur_by_summing(&mut theirs, radius);
            assert_eq!(ours.data(), theirs.data(), "radius {radius}");
        }
    }

    #[test]
    fn shadow_in_its_own_region_matches_a_full_window_one() {
        let shadow = BoxShadow {
            color: Color32::from_argb(140, 0, 0, 0),
            blur_radius: 12.0,
            spread: 2.0,
            offset: [0.0, 4.0],
        };
        // One near the window edge (clamped there) and one inside it.
        for rect in [Rect::new(-6.0, -10.0, 80.0, 40.0), Rect::new(40.0, 30.0, 60.0, 30.0)] {
            let ts = Transform::from_scale(2.0, 2.0);
            let mut ours = Pixmap::new(300, 200).unwrap();
            draw_box_shadow(&mut ours, [0, 0, 300, 200], rect, [8.0; 4], shadow, ts, None);

            let path = build_rounded_rect_path(
                Rect::new(rect.x - 2.0, rect.y + 2.0, rect.width + 4.0, rect.height + 4.0),
                [8.0; 4],
            )
            .unwrap();
            let mut paint = Paint { anti_alias: true, ..Default::default() };
            paint.set_color(shadow.color.to_tiny_skia());
            let mut full = Pixmap::new(300, 200).unwrap();
            full.fill_path(&path, &paint, FillRule::Winding, ts, None);
            blur_by_summing(&mut full, shadow.blur_radius);
            let mut theirs = Pixmap::new(300, 200).unwrap();
            theirs.draw_pixmap(0, 0, full.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            assert_eq!(ours.data(), theirs.data());
        }
    }

    #[test]
    fn a_frame_started_from_the_last_one_draws_the_same() {
        let card = DisplayCommand::FillRoundedRect {
            rect: Rect::new(10.0, 10.0, 120.0, 80.0),
            radii: [12.0; 4],
            brush: Brush::Solid(Color32::from_argb(255, 30, 30, 40)),
            shadow: Some(BoxShadow {
                offset: [0.0, 4.0],
                blur_radius: 10.0,
                spread: 0.0,
                color: Color32::from_argb(120, 0, 0, 0),
            }),
        };
        let dot = |x: f32, a: u8| DisplayCommand::FillEllipse {
            center: [x, 40.0],
            rx: 6.0,
            ry: 6.0,
            brush: Brush::Solid(Color32::from_argb(a, 255, 255, 255)),
        };
        let frame = |x: f32| DisplayList {
            commands: vec![
                card.clone(),
                DisplayCommand::PushClip(ClipShape::RoundedRect {
                    rect: Rect::new(10.0, 10.0, 120.0, 80.0),
                    radii: [12.0; 4],
                }),
                DisplayCommand::PushLayer { opacity: 0.5, transform: Affine2D::IDENTITY },
                dot(20.0, 255),
                DisplayCommand::PopLayer,
                dot(x, 200),
                DisplayCommand::PopClip,
                dot(x + 30.0, 255),
            ],
        };
        let atlas = GlyphAtlas::default();
        let textures = TextureStore::new();
        let mut reused = CpuRenderer::new(NativeWindow::Headless, 160, 120, 2.0);
        reused.set_reuse_frames(true);
        for x in [30.0, 40.0, 50.0, 50.0, 60.0] {
            reused.render_to_pixmap(&frame(x), &atlas, &textures);
            let mut fresh = CpuRenderer::new(NativeWindow::Headless, 160, 120, 2.0);
            fresh.render_to_pixmap(&frame(x), &atlas, &textures);
            assert_eq!(reused.pixmap().data(), fresh.pixmap().data(), "x {x}");
        }
        assert_eq!(reused.snapshot.as_ref().map(|s| s.at), Some(5));
    }

    #[test]
    fn soft_radial_ellipse_matches_tiny_skia() {
        let stops = vec![
            GradientStop { offset: 0.0, color: Color32::from_argb(117, 47, 134, 255) },
            GradientStop { offset: 0.45, color: Color32::from_argb(53, 47, 134, 255) },
            GradientStop { offset: 0.75, color: Color32::from_argb(14, 47, 134, 255) },
            GradientStop { offset: 1.0, color: Color32::from_argb(0, 47, 134, 255) },
        ];
        let brush = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops,
        };
        let (center, rx, ry) = ([40.0_f32, 10.0], 60.0_f32, 45.0_f32);
        let ts = Affine2D::scale(2.0, 2.0);
        let mut ours = Pixmap::new(200, 140).unwrap();
        ours.fill(Color::from_rgba8(17, 17, 18, 255));
        let mut theirs = ours.clone();
        assert!(fill_soft_radial_ellipse(&mut ours, center, rx, ry, &brush, ts.m));

        let bounds = Rect::new(center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0);
        let mut paint = Paint { anti_alias: true, ..Default::default() };
        paint.shader = brush_to_tiny_skia_shader(&brush, bounds).unwrap();
        let path = build_ellipse_path(center, rx, ry).unwrap();
        theirs.fill_path(&path, &paint, FillRule::Winding, ts.to_tiny_skia(), None);
        for (a, b) in ours.data().iter().zip(theirs.data()) {
            assert!(a.abs_diff(*b) <= 3, "{a} vs {b}");
        }

        // Anything but the plain case is left to tiny-skia.
        let hard_edge = Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.5, 0.5],
            radius: [0.5, 0.5],
            stops: vec![GradientStop { offset: 1.0, color: Color32::from_argb(255, 1, 2, 3) }],
        };
        assert!(!fill_soft_radial_ellipse(&mut ours, center, rx, ry, &hard_edge, ts.m));
    }
}

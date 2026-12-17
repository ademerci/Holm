//! Cross-OS identical unhinted text shaping & layout over `parley` + `fontique`,
//! supporting design font stacks (`sans`, `plex`, `spectral`, `mono`, `serif`, `icons`),
//! `CharacterEllipsis` trimming, and cluster hit-testing.

use std::borrow::Cow;

use parley::style::{FontFamily, FontFamilyName, FontStyle as ParleyFontStyle, FontWeight};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cluster, ClusterSide, Cursor, Layout, LayoutContext,
    PositionedLayoutItem, Selection, StyleProperty,
};

use crate::display_list::{Color32, GlyphCacheKey, PositionedGlyph, Rect};
use crate::fonts::{FontRegistry, GlyphAtlas};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextTrimming {
    #[default]
    None,
    CharacterEllipsis,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub font_family: String,
    pub font_size: f32,
    pub weight: u16,
    pub italic: bool,
    pub line_height: Option<f32>,
    pub color: Color32,
    pub align: TextAlign,
    pub max_lines: Option<usize>,
    pub trimming: TextTrimming,
    pub letter_spacing: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: "sans".to_string(),
            font_size: 13.0,
            weight: 400,
            italic: false,
            line_height: None,
            color: Color32::WHITE,
            align: TextAlign::Start,
            max_lines: None,
            trimming: TextTrimming::None,
            letter_spacing: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GlyphRunBatch {
    pub color: Color32,
    pub glyphs: Vec<PositionedGlyph>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextHitResult {
    pub byte_index: usize,
    pub trailing: bool,
}

/// Shaped and laid-out text paragraph with unaligned baseline coordinates and cached glyph keys.
#[derive(Clone, Debug)]
pub struct TextLayout {
    pub text: String,
    pub width: f32,
    pub height: f32,
    pub line_count: usize,
    pub trimmed: bool,
    pub runs: Vec<GlyphRunBatch>,
    parley_layout: Layout<Color32>,
}

impl TextLayout {
    /// The paragraph runs right to left.
    pub fn is_rtl(&self) -> bool {
        self.parley_layout.is_rtl()
    }

    pub fn hit_test_point(&self, x: f32, y: f32) -> Option<TextHitResult> {
        let (cluster, side) = Cluster::from_point(&self.parley_layout, x, y)?;
        let range = cluster.text_range();
        let (byte_index, trailing) = match side {
            ClusterSide::Left => (range.start, false),
            ClusterSide::Right => (range.end, true),
        };
        Some(TextHitResult {
            byte_index: byte_index.min(self.text.len()),
            trailing,
        })
    }

    /// The caret at byte `index` in layout space, on the line it is drawn on (wrapped lines
    /// included): `Rect` of `width`, as tall as that line.
    pub fn caret_rect(&self, index: usize, width: f32) -> Rect {
        let c = Cursor::from_byte_index(&self.parley_layout, index.min(self.text.len()), Affinity::Downstream);
        let b = c.geometry(&self.parley_layout, width);
        Rect::new(b.x0 as f32, b.y0 as f32, (b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32)
    }

    /// One rectangle per laid-out line the byte range `start..end` covers.
    pub fn selection_rects(&self, start: usize, end: usize) -> Vec<Rect> {
        let len = self.text.len();
        let sel = Selection::new(
            Cursor::from_byte_index(&self.parley_layout, start.min(len), Affinity::Downstream),
            Cursor::from_byte_index(&self.parley_layout, end.min(len), Affinity::Upstream),
        );
        sel.geometry(&self.parley_layout)
            .into_iter()
            .map(|(b, _)| Rect::new(b.x0 as f32, b.y0 as f32, (b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32))
            .collect()
    }

    /// The byte index `lines` laid-out lines above (negative) or below `index`, keeping the
    /// caret's x as well as the lines allow. Stays put past the first or last line.
    pub fn move_lines(&self, index: usize, lines: isize) -> usize {
        Selection::from_byte_index(&self.parley_layout, index.min(self.text.len()), Affinity::Downstream)
            .move_lines(&self.parley_layout, lines, false)
            .focus()
            .index()
    }

    /// The byte range of the word under the point (double click).
    pub fn word_range_at(&self, x: f32, y: f32) -> (usize, usize) {
        let r = Selection::word_from_point(&self.parley_layout, x, y).text_range();
        (r.start, r.end)
    }

    /// The byte range of the paragraph under the point (triple click), without its line break.
    pub fn line_range_at(&self, x: f32, y: f32) -> (usize, usize) {
        let r = Selection::hard_line_from_point(&self.parley_layout, x, y).text_range();
        let end = if self.text[..r.end.min(self.text.len())].ends_with('\n') { r.end - 1 } else { r.end };
        (r.start, end.max(r.start))
    }

    pub fn hit_test_exact(&self, x: f32, y: f32) -> Option<TextHitResult> {
        let (cluster, side) = Cluster::from_point_exact(&self.parley_layout, x, y)?;
        let range = cluster.text_range();
        let (byte_index, trailing) = match side {
            ClusterSide::Left => (range.start, false),
            ClusterSide::Right => (range.end, true),
        };
        Some(TextHitResult {
            byte_index: byte_index.min(self.text.len()),
            trailing,
        })
    }
}

/// Resolves a design font key (`Look.cs:58-65`) to a prioritized family list.
pub fn resolve_font_families(key: &str) -> Vec<&str> {
    match key {
        "plex" | "IBM Plex Mono" => vec!["IBM Plex Mono", "Inter"],
        "spectral" | "Spectral" => vec!["Spectral", "Inter"],
        "mono" => vec![
            "Cascadia Mono",
            "Consolas",
            "Menlo",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "IBM Plex Mono",
            "Inter",
        ],
        "serif" => vec![
            "Georgia",
            "Cambria",
            "DejaVu Serif",
            "Liberation Serif",
            "Spectral",
            "Inter",
        ],
        "icons" | "Holm Icons" => vec!["Holm Icons"],
        "sans" | "Inter" | "" => vec!["Inter"],
        custom => vec![custom, "Inter"],
    }
}

pub struct TextEngine {
    pub registry: FontRegistry,
    pub atlas: GlyphAtlas,
    layout_cx: LayoutContext<Color32>,
    /// Sizes already measured: views measure the same labels on every frame.
    measured: rustc_hash::FxHashMap<MeasureKey, (f32, f32)>,
    /// Glyph runs of icons: (codepoint, size bits, colour, raster scale) -> runs.
    icons: rustc_hash::FxHashMap<(char, u32, u32, u8), Vec<GlyphRunBatch>>,
}

/// Everything that changes a measured size (colour and alignment do not).
#[derive(Clone, PartialEq, Eq, Hash)]
struct MeasureKey {
    text: String,
    family: String,
    size: u32,
    weight: u16,
    italic: bool,
    line_height: Option<u32>,
    max_lines: Option<usize>,
    letter_spacing: u32,
    max_width: Option<u32>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new(true)
    }
}

impl TextEngine {
    /// Puts back every glyph of `list` that is not in the atlas (it starts over when full,
    /// while laid-out text keeps its glyph keys). A hash lookup per glyph when nothing is missing.
    pub fn ensure_glyphs(&mut self, list: &crate::display_list::DisplayList) {
        for cmd in &list.commands {
            if let crate::display_list::DisplayCommand::DrawGlyphRun { glyphs, .. } = cmd {
                for g in glyphs {
                    if self.atlas.get(&g.glyph_key).is_none() {
                        let _ = self.atlas.get_or_rasterize(&self.registry, g.glyph_key);
                    }
                }
            }
        }
    }

    pub fn new(load_system_fonts: bool) -> Self {
        Self {
            registry: FontRegistry::new(load_system_fonts),
            atlas: GlyphAtlas::default(),
            layout_cx: LayoutContext::new(),
            measured: rustc_hash::FxHashMap::default(),
            icons: rustc_hash::FxHashMap::default(),
        }
    }

    /// The glyph runs of an icon of the icon font, shaped once per codepoint, size and colour
    /// (an icon node is painted on every frame of an animation).
    pub fn icon_runs(&mut self, codepoint: char, size: f32, color: Color32) -> &[GlyphRunBatch] {
        let key = (codepoint, size.to_bits(), color.0, GlyphAtlas::raster_scale_q2());
        if !self.icons.contains_key(&key) {
            if self.icons.len() >= 1024 {
                self.icons.clear();
            }
            let style = TextStyle {
                font_family: "icons".to_string(),
                font_size: size,
                color,
                ..TextStyle::default()
            };
            let laid = self.layout_text_verbatim(codepoint.encode_utf8(&mut [0; 4]), &style, None);
            self.icons.insert(key, laid.runs);
        }
        &self.icons[&key]
    }

    /// Drops the glyph atlas, the cached sizes and icons and the unused font files: all come
    /// back when needed.
    pub fn trim(&mut self) {
        self.atlas.reset();
        self.measured = rustc_hash::FxHashMap::default();
        self.icons = rustc_hash::FxHashMap::default();
        self.registry.font_cx.source_cache.prune(0, false);
    }

    pub fn layout_text(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> TextLayout {
        // Every UI text that exactly equals a catalog key is shown translated, so the UI follows
        // the Language setting without touching each call site. A person's own text (inputs,
        // names, messages) goes through `layout_text_verbatim` instead.
        let text = crate::l10n::t(text);
        self.layout_text_verbatim(&text, style, max_width)
    }

    /// Lays out `text` exactly as given, never translated.
    pub fn layout_text_verbatim(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> TextLayout {
        let max_advance = max_width.filter(|w| w.is_finite() && *w >= 0.0);
        let mut layout = self.build_parley_layout(text, style, max_advance);
        let mut final_text = text.to_string();
        let mut trimmed = false;

        if style.trimming == TextTrimming::CharacterEllipsis {
            if let Some(limit_w) = max_advance {
                let max_lines = style.max_lines.unwrap_or(usize::MAX);
                let needs_trim =
                    layout.len() > max_lines || (layout.width() > limit_w + 0.01 && !text.is_empty());

                if needs_trim {
                    final_text = self.trim_with_ellipsis(text, style, limit_w, max_lines);
                    layout = self.build_parley_layout(&final_text, style, Some(limit_w));
                    trimmed = final_text != text;
                }
            }
        } else if let Some(max_lines) = style.max_lines
            && layout.len() > max_lines
        {
            let cutoff = layout
                .get(max_lines.saturating_sub(1))
                .map(|l| l.text_range().end)
                .unwrap_or(0);
            final_text = text[..cutoff.min(text.len())].to_string();
            layout = self.build_parley_layout(&final_text, style, max_advance);
            trimmed = final_text != text;
        }

        let runs = self.extract_and_rasterize_runs(&layout);

        TextLayout {
            text: final_text,
            width: layout.width(),
            height: layout.height(),
            line_count: layout.len(),
            trimmed,
            runs,
            parley_layout: layout,
        }
    }

    pub fn measure_text(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        // Measure what `layout_text` draws: the translated text.
        let text = crate::l10n::t(text);
        self.measure_text_verbatim(&text, style, max_width)
    }

    /// Measures what `layout_text_verbatim` draws.
    pub fn measure_text_verbatim(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let max_advance = max_width.filter(|w| w.is_finite() && *w >= 0.0);
        let key = MeasureKey {
            text: text.to_owned(),
            family: style.font_family.clone(),
            size: style.font_size.to_bits(),
            weight: style.weight,
            italic: style.italic,
            line_height: style.line_height.map(f32::to_bits),
            max_lines: style.max_lines,
            letter_spacing: style.letter_spacing.to_bits(),
            max_width: max_advance.map(f32::to_bits),
        };
        if let Some(size) = self.measured.get(&key) {
            return *size;
        }
        let layout = self.build_parley_layout(text, style, max_advance);
        let height = if let Some(max_lines) = style.max_lines {
            layout
                .lines()
                .take(max_lines)
                .map(|l| l.metrics().line_height)
                .sum::<f32>()
                .max(0.0)
        } else {
            layout.height()
        };
        // shortcut: dropped whole when full; an LRU only if typing long notes shows up in profiles.
        if self.measured.len() >= 4096 {
            self.measured.clear();
        }
        self.measured.insert(key, (layout.width(), height));
        (layout.width(), height)
    }

    fn build_parley_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
    ) -> Layout<Color32> {
        // `quantize = false` enforces `BaselinePixelAlignment.Unaligned` across Windows & Linux.
        let mut builder =
            self.layout_cx
                .ranged_builder(&mut self.registry.font_cx, text, 1.0, false);

        let families: Vec<FontFamilyName<'_>> = resolve_font_families(&style.font_family)
            .into_iter()
            .map(FontFamilyName::named)
            .collect();
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            families,
        ))));
        builder.push_default(StyleProperty::FontSize(style.font_size.max(1.0)));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(
            style.weight as f32,
        )));
        if style.italic {
            builder.push_default(StyleProperty::FontStyle(ParleyFontStyle::Italic));
        }
        if let Some(lh) = style.line_height {
            builder.push_default(StyleProperty::LineHeight(parley::LineHeight::Absolute(lh)));
        }
        if style.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        }
        builder.push_default(StyleProperty::Brush(style.color));

        let mut layout = builder.build(text);
        let parley_align = match style.align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
        };
        layout.set_alignment(parley_align, AlignmentOptions::default());
        layout.break_all_lines(max_advance);
        layout
    }

    fn trim_with_ellipsis(
        &mut self,
        text: &str,
        style: &TextStyle,
        limit_w: f32,
        max_lines: usize,
    ) -> String {
        if max_lines == 0 {
            return String::new();
        }
        let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())).collect();
        if boundaries.len() <= 1 {
            return String::new();
        }

        let mut lo = 0usize;
        let mut hi = boundaries.len() - 1;
        let mut best = String::from("…");

        while lo <= hi {
            let mid = (lo + hi) / 2;
            let byte_end = boundaries[mid];
            let candidate = if byte_end == text.len() {
                text.to_string()
            } else {
                let mut s = text[..byte_end].trim_end().to_string();
                s.push('…');
                s
            };
            let probed = self.build_parley_layout(&candidate, style, Some(limit_w));
            let fits = probed.len() <= max_lines && probed.width() <= limit_w + 0.01;
            if fits {
                best = candidate;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        best
    }

    fn extract_and_rasterize_runs(&mut self, layout: &Layout<Color32>) -> Vec<GlyphRunBatch> {
        let mut batches: Vec<GlyphRunBatch> = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let color = glyph_run.style().brush;
                let run = glyph_run.run();
                let font_id = self.registry.intern_font_data(run.font());
                let size_q4 = GlyphAtlas::quantize_size_q4(run.font_size());
                let scale_q2 = GlyphAtlas::raster_scale_q2();
                let raster_scale = f32::from(scale_q2) * 0.25;

                let mut glyphs = Vec::new();
                for g in glyph_run.positioned_glyphs() {
                    let gid = u16::try_from(g.id).unwrap_or(0);
                    let subpixel_x_q2 = GlyphAtlas::quantize_subpixel_x_q2(g.x * raster_scale);
                    let glyph_key = GlyphCacheKey {
                        font_id,
                        glyph_id: gid,
                        size_q4,
                        subpixel_x_q2,
                        scale_q2,
                    };
                    let _ = self.atlas.get_or_rasterize(&self.registry, glyph_key);
                    glyphs.push(PositionedGlyph {
                        glyph_key,
                        x: g.x,
                        y: g.y,
                    });
                }

                if !glyphs.is_empty() {
                    if let Some(last) = batches.last_mut().filter(|b| b.color == color) {
                        last.glyphs.extend(glyphs);
                    } else {
                        batches.push(GlyphRunBatch { color, glyphs });
                    }
                }
            }
        }
        batches
    }
}

#[cfg(test)]
mod measure_cache_tests {
    use super::{TextEngine, TextStyle};

    #[test]
    fn a_cached_size_equals_a_fresh_one_and_style_changes_miss() {
        let mut engine = TextEngine::new(false);
        let style = TextStyle {
            font_size: 13.0,
            ..TextStyle::default()
        };
        let first = engine.measure_text("Timer 05:00", &style, None);
        assert_eq!(engine.measure_text("Timer 05:00", &style, None), first);
        assert_eq!(engine.measured.len(), 1);
        let bigger = TextStyle {
            font_size: 26.0,
            ..style.clone()
        };
        let second = engine.measure_text("Timer 05:00", &bigger, None);
        assert!(second.0 > first.0);
        assert_eq!(engine.measured.len(), 2);
        let _ = engine.measure_text("Timer 05:00", &style, Some(20.0));
        assert_eq!(engine.measured.len(), 3);
    }
}

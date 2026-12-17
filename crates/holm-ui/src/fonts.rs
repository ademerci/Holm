//! Embedded font families (`Inter`, `Holm Icons`, `IBM Plex Mono`, `Spectral`),
//! OpenType `nameId 16` typographic family resolution, and unhinted greyscale A8
//! glyph rasterization & atlas packing (`swash`, `hint = false`, `Format::Alpha`).

use std::sync::Arc;

use fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::FontContext;
use rustc_hash::FxHashMap;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::{Format, Vector};
use swash::{FontRef, GlyphId};

use crate::display_list::GlyphCacheKey;

pub const INTER_THIN: &[u8] = include_bytes!("../assets/Inter/Inter-Thin.ttf");
pub const INTER_LIGHT: &[u8] = include_bytes!("../assets/Inter/Inter-Light.ttf");
pub const INTER_REGULAR: &[u8] = include_bytes!("../assets/Inter/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../assets/Inter/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter/Inter-SemiBold.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../assets/Inter/Inter-Bold.ttf");

pub const HOLM_ICONS: &[u8] = include_bytes!("../assets/HolmIcons.ttf");

pub const IBM_PLEX_MONO_REGULAR: &[u8] =
    include_bytes!("../assets/IBMPlexMono/IBMPlexMono-Regular.ttf");
pub const IBM_PLEX_MONO_SEMIBOLD: &[u8] =
    include_bytes!("../assets/IBMPlexMono/IBMPlexMono-SemiBold.ttf");

pub const SPECTRAL_REGULAR: &[u8] = include_bytes!("../assets/Spectral/Spectral-Regular.ttf");
pub const SPECTRAL_SEMIBOLD: &[u8] = include_bytes!("../assets/Spectral/Spectral-SemiBold.ttf");

/// Default text font stack key matching `Fonts.Text` (`Inter`).
pub const FONT_TEXT: &str = "sans";
/// Display font stack key matching `Fonts.Display` (`Inter`).
pub const FONT_DISPLAY: &str = "sans";
/// Icon font stack key matching `Fonts.Icons` (`HolmIcons.ttf`).
pub const FONT_ICONS: &str = "icons";
/// Monospace code font stack key matching `Fonts.Mono` (`IBM Plex Mono`).
pub const FONT_MONO: &str = "plex";

pub const AI_CHATGPT_PNG: &[u8] = include_bytes!("../assets/AiLauncher/chatgpt.png");
pub const AI_CLAUDE_PNG: &[u8] = include_bytes!("../assets/AiLauncher/claude.png");
pub const AI_COPILOT_PNG: &[u8] = include_bytes!("../assets/AiLauncher/copilot.png");
pub const AI_GEMINI_PNG: &[u8] = include_bytes!("../assets/AiLauncher/gemini.png");
pub const AI_GITHUB_COPILOT_PNG: &[u8] = include_bytes!("../assets/AiLauncher/github-copilot.png");

pub fn ai_launcher_png(id: &str) -> Option<&'static [u8]> {
    match id {
        "chatgpt" => Some(AI_CHATGPT_PNG),
        "claude" => Some(AI_CLAUDE_PNG),
        "copilot" => Some(AI_COPILOT_PNG),
        "gemini" => Some(AI_GEMINI_PNG),
        "github-copilot" => Some(AI_GITHUB_COPILOT_PNG),
        _ => None,
    }
}

pub const BUNDLED_FONT_BLOBS: &[(&str, &[u8])] = &[
    ("Inter-Thin", INTER_THIN),
    ("Inter-Light", INTER_LIGHT),
    ("Inter-Regular", INTER_REGULAR),
    ("Inter-Medium", INTER_MEDIUM),
    ("Inter-SemiBold", INTER_SEMIBOLD),
    ("Inter-Bold", INTER_BOLD),
    ("HolmIcons", HOLM_ICONS),
    ("IBMPlexMono-Regular", IBM_PLEX_MONO_REGULAR),
    ("IBMPlexMono-SemiBold", IBM_PLEX_MONO_SEMIBOLD),
    ("Spectral-Regular", SPECTRAL_REGULAR),
    ("Spectral-SemiBold", SPECTRAL_SEMIBOLD),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontMetadata {
    /// Typographic family (`nameId 16`), falling back to legacy `nameId 1`.
    pub family: String,
    /// Typographic subfamily (`nameId 17`), falling back to legacy `nameId 2`.
    pub subfamily: String,
    /// Legacy `nameId 1` family string.
    pub legacy_family: String,
    /// `OS/2` `usWeightClass` (100..=900).
    pub weight: u16,
}

/// Parses OpenType `name` (`nameId 16`/`17` with `1`/`2` fallback) and `OS/2` weight.
pub fn parse_font_metadata(bytes: &[u8]) -> Option<FontMetadata> {
    if bytes.len() < 12 {
        return None;
    }
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    if bytes.len() < 12 + num_tables * 16 {
        return None;
    }

    let mut name_table: Option<&[u8]> = None;
    let mut os2_table: Option<&[u8]> = None;

    for i in 0..num_tables {
        let off = 12 + i * 16;
        let tag = &bytes[off..off + 4];
        let table_off = u32::from_be_bytes([
            bytes[off + 8],
            bytes[off + 9],
            bytes[off + 10],
            bytes[off + 11],
        ]) as usize;
        let table_len = u32::from_be_bytes([
            bytes[off + 12],
            bytes[off + 13],
            bytes[off + 14],
            bytes[off + 15],
        ]) as usize;
        let end = table_off.checked_add(table_len)?;
        if end > bytes.len() {
            return None;
        }
        if tag == b"name" {
            name_table = Some(&bytes[table_off..end]);
        } else if tag == b"OS/2" {
            os2_table = Some(&bytes[table_off..end]);
        }
    }

    let weight = os2_table
        .and_then(|t| (t.len() >= 6).then(|| u16::from_be_bytes([t[4], t[5]])))
        .unwrap_or(400);

    let name_bytes = name_table?;
    if name_bytes.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([name_bytes[2], name_bytes[3]]) as usize;
    let string_offset = u16::from_be_bytes([name_bytes[4], name_bytes[5]]) as usize;
    if name_bytes.len() < 6 + count * 12 || string_offset > name_bytes.len() {
        return None;
    }

    let mut id1: Option<String> = None;
    let mut id2: Option<String> = None;
    let mut id16: Option<String> = None;
    let mut id17: Option<String> = None;

    for i in 0..count {
        let r = 6 + i * 12;
        let platform_id = u16::from_be_bytes([name_bytes[r], name_bytes[r + 1]]);
        let encoding_id = u16::from_be_bytes([name_bytes[r + 2], name_bytes[r + 3]]);
        let name_id = u16::from_be_bytes([name_bytes[r + 6], name_bytes[r + 7]]);
        let len = u16::from_be_bytes([name_bytes[r + 8], name_bytes[r + 9]]) as usize;
        let off = u16::from_be_bytes([name_bytes[r + 10], name_bytes[r + 11]]) as usize;
        if !matches!(name_id, 1 | 2 | 16 | 17) {
            continue;
        }
        let s_start = string_offset.checked_add(off)?;
        let s_end = s_start.checked_add(len)?;
        if s_end > name_bytes.len() {
            continue;
        }
        let raw = &name_bytes[s_start..s_end];
        let decoded = decode_name_string(platform_id, encoding_id, raw);
        let Some(text) = decoded else { continue };
        let target = match name_id {
            1 => &mut id1,
            2 => &mut id2,
            16 => &mut id16,
            17 => &mut id17,
            _ => unreachable!(),
        };
        // Prefer Windows Unicode (platform 3) or Unicode (platform 0) over MacRoman.
        if target.is_none() || platform_id == 3 || platform_id == 0 {
            *target = Some(text);
        }
    }

    let legacy_family = id1.unwrap_or_default();
    let family = id16.unwrap_or_else(|| legacy_family.clone());
    let subfamily = id17.or(id2).unwrap_or_else(|| "Regular".to_string());
    if family.is_empty() {
        return None;
    }
    Some(FontMetadata {
        family,
        subfamily,
        legacy_family,
        weight,
    })
}

fn decode_name_string(platform_id: u16, encoding_id: u16, raw: &[u8]) -> Option<String> {
    if platform_id == 3 || platform_id == 0 || (platform_id == 2 && encoding_id == 1) {
        if !raw.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).ok()
    } else if platform_id == 1 && encoding_id == 0 {
        Some(raw.iter().map(|&b| b as char).collect())
    } else {
        None
    }
}

#[derive(Clone)]
struct FontBlobEntry {
    data: Blob<u8>,
    index: u32,
}

/// Manages `parley::FontContext` + bundled font blobs and maps `font_id` -> `swash::FontRef`.
pub struct FontRegistry {
    pub font_cx: FontContext,
    fonts_by_id: FxHashMap<u32, FontBlobEntry>,
    id_by_blob_and_index: FxHashMap<(u64, u32), u32>,
    next_font_id: u32,
}

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new(true)
    }
}

impl FontRegistry {
    pub fn new(load_system_fonts: bool) -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: load_system_fonts,
        });

        let mut fonts_by_id = FxHashMap::default();
        let mut id_by_blob_and_index = FxHashMap::default();
        let mut next_font_id = 1u32;

        for &(_label, bytes) in BUNDLED_FONT_BLOBS {
            // The bytes are in the executable already: no heap copy.
            let blob = Blob::new(Arc::new(bytes));
            let blob_id = blob.id();
            collection.register_fonts(blob.clone(), None);
            let font_id = next_font_id;
            next_font_id += 1;
            fonts_by_id.insert(
                font_id,
                FontBlobEntry {
                    data: blob,
                    index: 0,
                },
            );
            id_by_blob_and_index.insert((blob_id, 0), font_id);
        }

        Self {
            font_cx: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            fonts_by_id,
            id_by_blob_and_index,
            next_font_id,
        }
    }

    pub fn intern_font_data(&mut self, font: &parley::FontData) -> u32 {
        let key = (font.data.id(), font.index);
        if let Some(&id) = self.id_by_blob_and_index.get(&key) {
            return id;
        }
        let id = self.next_font_id;
        self.next_font_id += 1;
        self.fonts_by_id.insert(
            id,
            FontBlobEntry {
                data: font.data.clone(),
                index: font.index,
            },
        );
        self.id_by_blob_and_index.insert(key, id);
        id
    }

    pub fn font_ref(&self, font_id: u32) -> Option<FontRef<'_>> {
        let entry = self.fonts_by_id.get(&font_id)?;
        FontRef::from_index(entry.data.data(), entry.index as usize)
    }

    /// Checks whether a bundled or registered font file covers a given Unicode codepoint.
    pub fn bundled_has_glyph(bytes: &[u8], ch: char) -> bool {
        FontRef::from_index(bytes, 0)
            .map(|f| f.charmap().map(ch) != 0)
            .unwrap_or(false)
    }

    pub fn bundled_glyph_id(bytes: &[u8], ch: char) -> Option<GlyphId> {
        let f = FontRef::from_index(bytes, 0)?;
        let gid = f.charmap().map(ch);
        (gid != 0).then_some(gid)
    }

    pub const fn mono_family() -> &'static str {
        FONT_MONO
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasEntry {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    /// Horizontal bearing offset from glyph origin in pixels.
    pub left: i16,
    /// Vertical bearing offset upward from baseline in pixels (`placement.top`).
    pub top: i16,
}

static RASTER_SCALE_Q2: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(4);

/// CPU-backed 8-bit greyscale A8 glyph atlas (`R8Unorm`) enforcing strictly unhinted
/// greyscale rasterization (`hint = false`, `Format::Alpha`) with `1/4`-px horizontal
/// subpixel quantization.
pub struct GlyphAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub version: u64,
    /// Changes when glyphs already placed move or go (grow, clear): a GPU copy must then be
    /// uploaded whole; otherwise `added` says what is new since its version.
    pub layout_version: u64,
    /// `(version, [x, y, width, height])` of each glyph placed since `layout_version` changed
    /// (the newest few hundred).
    pub added: Vec<(u64, [u32; 4])>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    entries: FxHashMap<GlyphCacheKey, AtlasEntry>,
    scale_cx: ScaleContext,
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new(512, 512)
    }
}

impl GlyphAtlas {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(64);
        let h = height.max(64);
        Self {
            width: w,
            height: h,
            pixels: vec![0; (w * h) as usize],
            version: 1,
            layout_version: 1,
            added: Vec::new(),
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            entries: FxHashMap::default(),
            scale_cx: ScaleContext::new(),
        }
    }

    #[inline]
    pub fn quantize_size_q4(size_px: f32) -> u16 {
        (size_px.max(0.25) * 4.0).round().clamp(1.0, 65535.0) as u16
    }

    #[inline]
    /// Device scale new glyphs are rasterized at (see `GlyphCacheKey::scale_q2`).
    pub fn set_raster_scale(scale: f64) {
        let q = (scale.clamp(0.5, 16.0) * 4.0).round() as u8;
        RASTER_SCALE_Q2.store(q, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn raster_scale_q2() -> u8 {
        RASTER_SCALE_Q2.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn quantize_subpixel_x_q2(x: f32) -> u8 {
        ((x.rem_euclid(1.0) * 4.0).floor() as u8).min(3)
    }

    pub fn get(&self, key: &GlyphCacheKey) -> Option<AtlasEntry> {
        self.entries.get(key).copied()
    }

    /// Rasterizes (if missing) using `swash` with `hint(false)` and `Format::Alpha` (strictly
    /// unhinted greyscale, zero LCD subpixel filtering).
    pub fn get_or_rasterize(
        &mut self,
        registry: &FontRegistry,
        key: GlyphCacheKey,
    ) -> Option<AtlasEntry> {
        if let Some(entry) = self.entries.get(&key).copied() {
            return Some(entry);
        }

        let font = registry.font_ref(key.font_id)?;
        let size_px = (key.size_q4 as f32) * 0.25 * key.raster_scale();
        let subpixel_x = (key.subpixel_x_q2 as f32) * 0.25;

        let mut scaler = self
            .scale_cx
            .builder(font)
            .size(size_px)
            .hint(false)
            .build();

        let image = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(subpixel_x, 0.0))
            .render(&mut scaler, key.glyph_id)?;

        let gw = image.placement.width;
        let gh = image.placement.height;
        let left = image.placement.left as i16;
        let top = image.placement.top as i16;

        if gw == 0 || gh == 0 {
            let empty = AtlasEntry {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                left,
                top,
            };
            self.entries.insert(key, empty);
            return Some(empty);
        }

        let (ax, ay) = match self.allocate_rect(gw, gh) {
            Some(at) => at,
            None => {
                // Full at the largest size (many sizes, scales and languages over a long run):
                // start over rather than stop drawing new text. Glyphs still needed come back.
                self.clear();
                self.allocate_rect(gw, gh)?
            }
        };
        for row in 0..gh {
            let src_start = (row * gw) as usize;
            let src_end = src_start + gw as usize;
            let dst_start = ((ay + row) * self.width + ax) as usize;
            self.pixels[dst_start..dst_start + gw as usize]
                .copy_from_slice(&image.data[src_start..src_end]);
        }

        self.version += 1;
        if self.added.len() >= 512 {
            self.added.drain(..256);
        }
        self.added.push((self.version, [ax, ay, gw, gh]));
        let entry = AtlasEntry {
            x: ax as u16,
            y: ay as u16,
            width: gw as u16,
            height: gh as u16,
            left,
            top,
        };
        self.entries.insert(key, entry);
        Some(entry)
    }

    fn allocate_rect(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let pad_w = w + 1;
        let pad_h = h + 1;
        if pad_w + 1 > self.width {
            self.grow_to((self.width * 2).max(pad_w + 2), self.height)?;
        }
        if self.cursor_x + pad_w > self.width {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 1;
            self.row_height = 0;
        }
        while self.cursor_y + pad_h > self.height {
            self.grow_to(self.width, (self.height * 2).max(self.cursor_y + pad_h + 1))?;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += pad_w;
        self.row_height = self.row_height.max(h);
        Some((x, y))
    }

    /// Drops every glyph and shrinks back to the starting size; glyphs still drawn come back
    /// through `TextEngine::ensure_glyphs`.
    pub fn reset(&mut self) {
        let (version, layout_version) = (self.version, self.layout_version);
        *self = Self::default();
        self.version = version + 1;
        self.layout_version = layout_version + 1;
    }

    /// Drops every glyph, keeping the current size (the renderer uploads it again).
    fn clear(&mut self) {
        self.pixels.fill(0);
        self.entries.clear();
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_height = 0;
        self.version += 1;
        self.layout_version += 1;
        self.added.clear();
    }

    fn grow_to(&mut self, new_w: u32, new_h: u32) -> Option<()> {
        const MAX_ATLAS_DIM: u32 = 4096;
        if new_w > MAX_ATLAS_DIM || new_h > MAX_ATLAS_DIM {
            return None;
        }
        let mut new_pixels = vec![0u8; (new_w * new_h) as usize];
        for row in 0..self.height {
            let src = (row * self.width) as usize;
            let dst = (row * new_w) as usize;
            new_pixels[dst..dst + self.width as usize]
                .copy_from_slice(&self.pixels[src..src + self.width as usize]);
        }
        self.width = new_w;
        self.height = new_h;
        self.pixels = new_pixels;
        self.version += 1;
        self.layout_version += 1;
        self.added.clear();
        Some(())
    }
}

#[cfg(test)]
mod atlas_tests {
    use super::GlyphAtlas;

    #[test]
    fn a_full_atlas_starts_over_instead_of_refusing_glyphs() {
        let mut atlas = GlyphAtlas::new(64, 64);
        let mut placed = 0;
        while atlas.allocate_rect(1000, 1000).is_some() {
            placed += 1;
            assert!(placed < 100, "the atlas never fills");
        }
        let version = atlas.version;
        atlas.clear();
        assert!(atlas.version > version);
        assert_eq!(atlas.allocate_rect(1000, 1000), Some((1, 1)));
    }

    #[test]
    fn added_glyphs_are_listed_until_the_layout_changes() {
        let registry = super::FontRegistry::new(false);
        let mut atlas = GlyphAtlas::default();
        let key = |glyph_id| crate::display_list::GlyphCacheKey {
            font_id: 1,
            glyph_id,
            size_q4: 52,
            subpixel_x_q2: 0,
            scale_q2: 4,
        };
        let layout = atlas.layout_version;
        for g in 40..44 {
            atlas.get_or_rasterize(&registry, key(g));
        }
        assert_eq!(atlas.layout_version, layout);
        assert!(!atlas.added.is_empty());
        assert_eq!(atlas.added.last().map(|a| a.0), Some(atlas.version));
        for (_, [x, y, w, h]) in &atlas.added {
            let e = atlas.entries.values().find(|e| (e.x as u32, e.y as u32) == (*x, *y)).unwrap();
            assert_eq!((e.width as u32, e.height as u32), (*w, *h));
        }
        atlas.reset();
        assert!(atlas.layout_version > layout && atlas.added.is_empty());
    }
}

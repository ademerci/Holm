//! Fonts (step 5): the built-in files, registered before any system font, and text laid out by `parley`.
//! Fallback for a character the chosen font lacks goes to the system's fonts (`fontique`).

use std::borrow::Cow;

use parley::fontique::Blob;
use parley::{
    FontContext, FontFamilyName, Layout, LayoutContext, PositionedLayoutItem, StyleProperty,
};

/// Built-in files, byte for byte from tag `v2.10.1` (`assets/fonts/`).
// shortcut: Inter (`sans`) is not in yet, files of the v3.19 release; add them with step 5's family table.
pub const BUILT_IN: &[(&str, &[u8])] = &[
    (
        "IBMPlexMono-Regular.ttf",
        include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf"),
    ),
    (
        "IBMPlexMono-SemiBold.ttf",
        include_bytes!("../../../assets/fonts/IBMPlexMono-SemiBold.ttf"),
    ),
    (
        "Spectral-Regular.ttf",
        include_bytes!("../../../assets/fonts/Spectral-Regular.ttf"),
    ),
    (
        "Spectral-SemiBold.ttf",
        include_bytes!("../../../assets/fonts/Spectral-SemiBold.ttf"),
    ),
    (
        "HolmIcons.ttf",
        include_bytes!("../../../assets/fonts/HolmIcons.ttf"),
    ),
];

/// Family names of the built-in fonts, asked in this order after the chosen one (5.4).
pub const BUILT_IN_FAMILIES: &[&str] = &["IBM Plex Mono", "Spectral", "Holm Icons"];

/// The font database: built-in files first, then the system's fonts.
pub struct Fonts {
    pub font: FontContext,
    pub layout: LayoutContext<()>,
}

impl Default for Fonts {
    fn default() -> Self {
        let mut font = FontContext::new();
        for (_, bytes) in BUILT_IN {
            font.collection
                .register_fonts(Blob::new(std::sync::Arc::new(*bytes)), None);
        }
        Self {
            font,
            layout: LayoutContext::new(),
        }
    }
}

/// One placed glyph: the font file's bytes it came from and its glyph id (0 is the missing-glyph box).
pub struct Shaped<'a> {
    pub font: &'a [u8],
    pub glyph: u32,
}

impl Fonts {
    /// Lays out `text` in `family` at `size` px, built-in families behind it, then system fallback.
    pub fn layout(&mut self, text: &str, family: &str, size: f32) -> Layout<()> {
        let mut stack = vec![FontFamilyName::Named(Cow::Borrowed(family))];
        stack.extend(
            BUILT_IN_FAMILIES
                .iter()
                .filter(|f| **f != family)
                .map(|f| FontFamilyName::Named(Cow::Borrowed(*f))),
        );
        let mut b = self.layout.ranged_builder(&mut self.font, text, 1.0, true);
        b.push_default(StyleProperty::FontSize(size));
        b.push_default(StyleProperty::from(&stack[..]));
        let mut l = b.build(text);
        l.break_all_lines(None);
        l
    }
}

/// Every glyph of a layout with the file it was taken from.
pub fn glyphs(l: &Layout<()>) -> Vec<Shaped<'_>> {
    let mut out = Vec::new();
    for line in l.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                let font = run.run().font().data.data();
                out.extend(run.glyphs().map(|g| Shaped { font, glyph: g.id }));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T12, first part: Plex is drawn from the built-in file, whether or not the system has Plex installed.
    #[test]
    fn t12_plex_is_built_in() {
        let mut f = Fonts::default();
        let l = f.layout("123 456", "IBM Plex Mono", 16.0);
        let g = glyphs(&l);
        assert!(!g.is_empty());
        let plex = BUILT_IN[0].1;
        for s in &g {
            assert!(
                s.font == plex,
                "a code digit came from a file that is not the built-in Plex"
            );
            assert_ne!(s.glyph, 0);
        }
    }

    /// T12, second part: a name with Cyrillic and emoji shows no box for any character the system can show (5.4).
    /// Cyrillic is in every system's font list (Segoe UI, DejaVu); an emoji font may be missing on Linux (table, row 5).
    #[test]
    fn t12_cyrillic_and_emoji_show_no_box() {
        let mut f = Fonts::default();
        let cyr = f.layout("Наташа", "IBM Plex Mono", 16.0);
        assert!(
            glyphs(&cyr).iter().all(|s| s.glyph != 0),
            "Cyrillic drew a box"
        );
        let emoji_font = has_emoji_font(&mut f);
        let l = f.layout("Наташа 🎉", "IBM Plex Mono", 16.0);
        let boxes = glyphs(&l).iter().filter(|s| s.glyph == 0).count();
        if emoji_font {
            assert_eq!(
                boxes, 0,
                "emoji drew a box although the system has an emoji font"
            );
        } else {
            assert!(boxes <= 1, "more than the emoji drew a box");
        }
    }

    /// T15, Arabic part: Arabic text is laid out right to left inside a left-to-right line, in logical order.
    #[test]
    fn t15_arabic_keeps_its_order() {
        let mut f = Fonts::default();
        let text = "Holm مرحبا";
        let l = f.layout(text, "IBM Plex Mono", 16.0);
        let mut runs = Vec::new();
        for line in l.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(g) = item {
                    let r = g.run();
                    runs.push((r.is_rtl(), r.text_range()));
                }
            }
        }
        let arabic = text.find('م').unwrap();
        assert!(
            runs.iter().any(|(rtl, r)| *rtl && r.start >= arabic),
            "{runs:?}"
        );
        assert!(
            runs.iter().any(|(rtl, r)| !*rtl && r.start == 0),
            "{runs:?}"
        );
        // Visual order: the Latin run stands left of the Arabic one.
        let first = runs.first().unwrap();
        assert!(!first.0);
    }

    /// An emoji font the system has installed (Windows always has Segoe UI Emoji, 5.7).
    fn has_emoji_font(f: &mut Fonts) -> bool {
        let known = [
            "Segoe UI Emoji",
            "Noto Color Emoji",
            "Twemoji",
            "JoyPixels",
            "Symbola",
        ];
        let found = known
            .iter()
            .any(|n| f.font.collection.family_by_name(n).is_some());
        assert!(found || !cfg!(windows), "Windows without Segoe UI Emoji");
        found
    }
}

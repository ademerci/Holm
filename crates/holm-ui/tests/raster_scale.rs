//! Glyphs are rasterized at the display scale (own test binary: the scale is process-wide).

use holm_ui::fonts::GlyphAtlas;
use holm_ui::{TextEngine, TextStyle};

#[test]
fn glyphs_are_rasterized_at_the_display_scale() {
    let mut engine = TextEngine::new(false);
    let style = TextStyle {
        font_size: 20.0,
        ..TextStyle::default()
    };
    let height_at = |engine: &mut TextEngine, scale: f64| {
        GlyphAtlas::set_raster_scale(scale);
        let layout = engine.layout_text("H", &style, None);
        let glyph = layout.runs[0].glyphs[0];
        assert_eq!(f64::from(glyph.glyph_key.raster_scale()), scale);
        (
            engine.atlas.get(&glyph.glyph_key).unwrap().height,
            layout.width,
        )
    };
    let (h1, w1) = height_at(&mut engine, 1.0);
    let (h2, w2) = height_at(&mut engine, 2.0);
    // Twice the pixels, same logical size.
    assert!((i32::from(h2) - 2 * i32::from(h1)).abs() <= 1, "{h1} -> {h2}");
    assert_eq!(w1, w2);
}

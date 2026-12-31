//! `DotMatrix` 5×7 dot font (50 glyphs) + 6×6 dot grid and `DotTextBlock`
//! (`Holm.App/Controls/DotMatrix.cs`).

use holm_core::design::Designs;
use taffy::AvailableSpace;

use crate::display_list::{
    Brush, Color32, DisplayCommand, DisplayList, PatternKey, PositionedGlyph, Rect,
};
use crate::scene::CustomControl;
use crate::text::{TextEngine, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DotGlyph {
    pub rows: [&'static str; 7],
    pub first: usize,
    pub width: usize,
}

pub struct DotMatrix;

impl DotMatrix {
    pub const DESIGN_ID: &'static str = "dotmatrix";
    pub const ROWS: usize = 7;
    pub const GLYPH_COUNT: usize = 50;

    pub fn raw_glyph(c: char) -> Option<[&'static str; 7]> {
        let rows = match c {
            '0' => [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
            '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
            '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
            '3' => ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."],
            '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
            '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
            '6' => ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
            '7' => ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
            '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
            '9' => [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
            'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
            'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
            'C' => [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
            'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
            'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
            'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
            'G' => [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".####"],
            'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
            'I' => [".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###."],
            'J' => ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
            'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
            'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
            'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
            'N' => ["#...#", "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#"],
            'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
            'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
            'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
            'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
            'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
            'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
            'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
            'V' => ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
            'W' => ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "#.#.#", ".#.#."],
            'X' => ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"],
            'Y' => ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
            'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
            ':' => [".....", ".....", "..#..", ".....", "..#..", ".....", "....."],
            '.' => [".....", ".....", ".....", ".....", ".....", ".....", "..#.."],
            ',' => [".....", ".....", ".....", ".....", ".....", "..#..", ".#..."],
            '-' => [".....", ".....", ".....", ".###.", ".....", ".....", "....."],
            '+' => [".....", "..#..", "..#..", "#####", "..#..", "..#..", "....."],
            '/' => ["....#", "....#", "...#.", "..#..", ".#...", "#....", "#...."],
            '%' => ["##..#", "##..#", "...#.", "..#..", ".#...", "#..##", "#..##"],
            '°' => [".#...", "#.#..", ".#...", ".....", ".....", ".....", "....."],
            '!' => ["..#..", "..#..", "..#..", "..#..", "..#..", ".....", "..#.."],
            '?' => [".###.", "#...#", "....#", "...#.", "..#..", ".....", "..#.."],
            '\'' => ["..#..", "..#..", ".....", ".....", ".....", ".....", "....."],
            '(' => ["...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#."],
            ')' => [".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#..."],
            '·' => [".....", ".....", ".....", "..#..", ".....", ".....", "....."],
            _ => return None,
        };
        Some(rows)
    }

    pub const ALL_SUPPORTED_CHARS: &'static [char] = &[
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H',
        'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z',
        ':', '.', ',', '-', '+', '/', '%', '°', '!', '?', '\'', '(', ')', '·',
    ];

    fn col_empty(rows: &[&str; 7], col: usize) -> bool {
        rows.iter().all(|r| r.as_bytes()[col] == b'.')
    }

    pub fn try_layout(text: &str) -> Option<Vec<Option<DotGlyph>>> {
        let mut out = Vec::with_capacity(text.chars().count());
        for raw in text.chars() {
            let folded = match raw {
                '–' | '—' => '-',
                '•' => '·',
                '\u{2009}' | '\u{202F}' | '\u{00A0}' => ' ',
                other => other,
            };
            let mut upper = folded.to_uppercase();
            let c = upper.next().unwrap_or(folded);
            if upper.next().is_some() {
                return None;
            }
            if c == ' ' {
                out.push(None);
                continue;
            }
            let rows = Self::raw_glyph(c)?;
            let mut first = 0usize;
            let mut last = 4usize;
            if !c.is_ascii_digit() {
                while first < 4 && Self::col_empty(&rows, first) {
                    first += 1;
                }
                while last > first && Self::col_empty(&rows, last) {
                    last -= 1;
                }
            }
            out.push(Some(DotGlyph {
                rows,
                first,
                width: last - first + 1,
            }));
        }
        Some(out)
    }

    pub fn columns(glyphs: &[Option<DotGlyph>]) -> usize {
        let mut columns = 0usize;
        for (i, g) in glyphs.iter().enumerate() {
            let w = g.map(|d| d.width).unwrap_or(3);
            columns += w + if i > 0 { 1 } else { 0 };
        }
        columns
    }

    pub fn grid(ink: u32, alpha: u8, pitch: f32) -> Brush {
        Brush::PatternTile {
            key: PatternKey::DotMatrixDots,
            width: pitch,
            height: pitch,
            color: Color32(Designs::with_alpha(ink, alpha)),
        }
    }
}

/// Text block that renders in 5×7 dot-matrix glyphs when `design_id == "dotmatrix"` and
/// all characters are supported, falling back to `TextEngine` otherwise (`DotTextBlock`).
#[derive(Clone, Debug)]
pub struct DotTextBlock {
    pub text: String,
    pub style: TextStyle,
    pub padding: [f32; 4],
    pub enabled: bool,
}

impl DotTextBlock {
    pub fn new(text: impl Into<String>, style: TextStyle, design_id: &str) -> Self {
        Self {
            text: text.into(),
            style,
            padding: [0.0; 4],
            enabled: design_id == DotMatrix::DESIGN_ID,
        }
    }

    #[inline]
    pub fn pitch(&self) -> f32 {
        (self.style.font_size * 0.74 / DotMatrix::ROWS as f32).max(1.8)
    }

    pub fn uses_dots(&self) -> Option<Vec<Option<DotGlyph>>> {
        if !self.enabled || self.text.is_empty() {
            return None;
        }
        DotMatrix::try_layout(&self.text)
    }

    pub fn measure_size(&self, text_engine: &mut TextEngine) -> (f32, f32) {
        if let Some(glyphs) = self.uses_dots() {
            let pitch = self.pitch();
            let w = DotMatrix::columns(&glyphs) as f32 * pitch + self.padding[0] + self.padding[2];
            let h =
                (DotMatrix::ROWS + 2) as f32 * pitch + self.padding[1] + self.padding[3];
            return (w, h);
        }
        let (w, h) = text_engine.measure_text(&self.text, &self.style, None);
        (
            w + self.padding[0] + self.padding[2],
            h + self.padding[1] + self.padding[3],
        )
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList, text_engine: &mut TextEngine) {
        if let Some(glyphs) = self.uses_dots() {
            let pitch = self.pitch();
            let radius = pitch * 0.42;
            let height = bounds.height - self.padding[1] - self.padding[3];
            let mut x = bounds.x + self.padding[0] + pitch * 0.5;
            let y = bounds.y
                + self.padding[1]
                + (height - DotMatrix::ROWS as f32 * pitch) * 0.5
                + pitch * 0.5;
            let brush = Brush::Solid(self.style.color);

            for g_opt in glyphs {
                let Some(g) = g_opt else {
                    x += 4.0 * pitch;
                    continue;
                };
                for row in 0..DotMatrix::ROWS {
                    let row_bytes = g.rows[row].as_bytes();
                    for col in 0..g.width {
                        if row_bytes[g.first + col] == b'#' {
                            list.push(DisplayCommand::FillEllipse {
                                center: [x + col as f32 * pitch, y + row as f32 * pitch],
                                rx: radius,
                                ry: radius,
                                brush: brush.clone(),
                            });
                        }
                    }
                }
                x += (g.width + 1) as f32 * pitch;
            }
            return;
        }

        let content_w = (bounds.width - self.padding[0] - self.padding[2]).max(0.0);
        let laid = text_engine.layout_text(&self.text, &self.style, Some(content_w));
        for batch in &laid.runs {
            let glyphs = batch
                .glyphs
                .iter()
                .map(|gl| PositionedGlyph {
                    glyph_key: gl.glyph_key,
                    x: bounds.x + self.padding[0] + gl.x,
                    y: bounds.y + self.padding[1] + gl.y,
                })
                .collect();
            list.push(DisplayCommand::DrawGlyphRun {
                color: batch.color,
                glyphs,
            });
        }
    }
}

impl CustomControl for DotTextBlock {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let (w, h) = self.measure_size(text);
        taffy::Size {
            width: known.width.unwrap_or(w),
            height: known.height.unwrap_or(h),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        DotTextBlock::paint(self, bounds, list, text);
    }
}

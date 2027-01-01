//! OCR image sizing and line formatting (`ScreenText.cs`).

pub struct OcrText;

impl OcrText {
    pub fn fit(width: u32, height: u32, max: u32) -> (u32, u32) {
        if width <= max && height <= max {
            return (width, height);
        }
        if max == 0 {
            return (1, 1);
        }
        let largest = width.max(height);
        if largest == 0 {
            return (width, height);
        }
        let scale = (max as f64) / (largest as f64);
        let w = ((width as f64) * scale).round_ties_even().max(1.0) as u32;
        let h = ((height as f64) * scale).round_ties_even().max(1.0) as u32;
        (w, h)
    }

    pub fn join<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
        lines
            .into_iter()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    pub fn count(text: &str) -> String {
        let lines = if text.is_empty() {
            0
        } else {
            text.split("\r\n").count()
        };
        if lines == 1 {
            "1 line".to_string()
        } else {
            format!("{lines} lines")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_text_fit_join_and_count() {
        assert_eq!(OcrText::fit(800, 600, 1000), (800, 600));
        assert_eq!(OcrText::fit(2000, 1000, 1000), (1000, 500));
        assert_eq!(OcrText::fit(1000, 2000, 1000), (500, 1000));
        assert_eq!(OcrText::fit(4000, 1, 100), (100, 1));
        assert_eq!(OcrText::fit(100, 100, 0), (1, 1));
        // Ties-to-even rounding: 2500/5000 * 5 = 2.5 -> 2 (even), 1500/5000 * 5 = 1.5 -> 2 (even)
        assert_eq!(OcrText::fit(5000, 2500, 5), (5, 2));

        let joined = OcrText::join(["  hello ", "", "  ", "\tworld\t", "last"]);
        assert_eq!(joined, "hello\r\nworld\r\nlast");
        assert_eq!(OcrText::count(&joined), "3 lines");
        assert_eq!(OcrText::count("single"), "1 line");
        assert_eq!(OcrText::count(""), "0 lines");
    }
}

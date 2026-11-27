/// The note's rules: how long it may be, and the line the idle notch shows of it.
pub struct Notepad;

impl Notepad {
    pub const MAX_LENGTH: usize = 4000;
    pub const DEFAULT_PREVIEW_MAX: usize = 80;

    /// Clamps `text` to at most `MAX_LENGTH` UTF-16 code units without splitting UTF-8 codepoints.
    pub fn clamp(text: &str) -> &str {
        let mut utf16_len = 0usize;
        for (byte_idx, ch) in text.char_indices() {
            let next = utf16_len + ch.len_utf16();
            if next > Self::MAX_LENGTH {
                return &text[..byte_idx];
            }
            utf16_len = next;
        }
        text
    }

    /// The first line with something on it, shortened for a preview; `""` when the note is empty.
    pub fn preview(note: Option<&str>, max: usize) -> String {
        let note = note.unwrap_or("");
        for line in note.split('\n') {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().count() > max {
                    let prefix: String = trimmed.chars().take(max).collect();
                    return format!("{}…", prefix.trim_end());
                }
                return trimmed.to_string();
            }
        }
        String::new()
    }

    /// Convenience wrapper using the default preview length (`80`).
    pub fn preview_default(note: Option<&str>) -> String {
        Self::preview(note, Self::DEFAULT_PREVIEW_MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    #[test]
    fn the_preview_is_the_first_line_with_something_on_it() {
        let cases = [
            ("", ""),
            ("\n  \r\n", ""),
            ("Buy oat milk", "Buy oat milk"),
            ("\n\n  Call Lena  \nBuy milk", "Call Lena"),
            ("Line one\r\nLine two", "Line one"),
        ];
        for (note, expected) in cases {
            assert_eq!(Notepad::preview_default(Some(note)), expected);
        }
    }

    #[test]
    fn a_long_first_line_is_shortened() {
        let long = "x".repeat(200);
        let preview = Notepad::preview(Some(&long), 20);
        assert_eq!(preview, format!("{}…", "x".repeat(20)));
    }

    #[test]
    fn notes_are_limited_in_length() {
        let over = "a".repeat(Notepad::MAX_LENGTH + 50);
        assert_eq!(Notepad::clamp(&over).len(), Notepad::MAX_LENGTH);
        assert_eq!(Notepad::clamp("short"), "short");
    }

    #[test]
    fn the_note_survives_a_restart_through_the_settings_file() {
        let mut settings: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(settings.notes);
        assert_eq!(settings.note_text, "");

        settings.note_text = "Book the train\nfor Friday".to_string();
        let json = serde_json::to_string(&settings).unwrap();
        let again: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(again.note_text, "Book the train\nfor Friday");
    }

    #[test]
    fn settings_from_before_notes_still_load() {
        let old: AppSettings =
            serde_json::from_str(r#"{"Animations":false,"TeamsMessages":true,"Scale":1.15}"#)
                .unwrap();
        assert!(!old.animations);
        assert!(old.notes);
        assert!(old.sleep_timer);
        assert!(old.pause_for_calls);
        assert_eq!(old.note_text, "");
    }

    #[test]
    fn preview_edge_cases_and_multibyte_clamp() {
        assert_eq!(Notepad::preview_default(None), "");
        assert_eq!(Notepad::preview(Some("hello   world"), 7), "hello…");

        // Multi-byte UTF-8 boundary: 3999 'a's + 1 emoji (2 UTF-16 units) exceeds 4000 UTF-16 units.
        let mut text = "a".repeat(Notepad::MAX_LENGTH - 1);
        text.push('😀');
        let clamped = Notepad::clamp(&text);
        assert_eq!(clamped.len(), Notepad::MAX_LENGTH - 1);

        // 2-byte UTF-8 characters fit 4000 codepoints cleanly.
        let umlauts = "ä".repeat(Notepad::MAX_LENGTH + 10);
        let clamped_umlauts = Notepad::clamp(&umlauts);
        assert_eq!(clamped_umlauts.chars().count(), Notepad::MAX_LENGTH);
    }
}

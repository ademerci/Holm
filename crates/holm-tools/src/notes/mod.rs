//! The note (`tools.md` A3, TLA-003) and its today card (H2, TLA-032).

use crate::common::units;
use unicode_segmentation::UnicodeSegmentation;

/// Longest note, in UTF-16 code units.
pub const MAX_NOTE: usize = 4000;
/// Save delay after the last edit, ms.
pub const SAVE_DELAY: i64 = 800;

/// Cuts at the last whole character (extended grapheme cluster) within `max` UTF-16 code units.
pub fn cut(text: &str, max: usize) -> &str {
    if units(text) <= max {
        return text;
    }
    let mut n = 0;
    let mut end = 0;
    for (i, g) in text.grapheme_indices(true) {
        n += units(g);
        if n > max {
            break;
        }
        end = i + g.len();
    }
    &text[..end]
}

/// `NoteEdited(text)`: the text the note keeps.
pub fn edited(text: &str) -> &str {
    cut(text, MAX_NOTE)
}

/// The note card of H2; the core writes "Notes" / "Jot something down" and "Your note".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteCard {
    Empty,
    One(String),
    /// First line, second line, how many more.
    Two(String, String, usize),
}

pub fn card(note: &str) -> NoteCard {
    let lines: Vec<&str> = note
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    match lines.as_slice() {
        [] => NoteCard::Empty,
        [a] => NoteCard::One((*a).into()),
        [a, b, rest @ ..] => NoteCard::Two((*a).into(), (*b).into(), rest.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_at_whole_characters() {
        let long = "a".repeat(4050);
        assert_eq!(units(edited(&long)), 4000);
        let emoji = format!("{}😀", "a".repeat(3999));
        assert_eq!(edited(&emoji), "a".repeat(3999));
        let fits = format!("{}😀", "a".repeat(3998));
        assert_eq!(edited(&fits), fits);
        // A family emoji is one character: never split.
        let fam = format!("{}👨‍👩‍👧", "a".repeat(3995));
        assert_eq!(edited(&fam), "a".repeat(3995));
    }

    #[test]
    fn note_cards() {
        assert_eq!(
            card("Call Lena\nBuy oat milk\nBook the train\nPack"),
            NoteCard::Two("Call Lena".into(), "Buy oat milk".into(), 2)
        );
        assert_eq!(
            card("Call Lena\n\n  Buy oat milk  "),
            NoteCard::Two("Call Lena".into(), "Buy oat milk".into(), 0)
        );
        assert_eq!(card(" \n\n \r\n"), NoteCard::Empty);
        assert_eq!(card("Call Lena"), NoteCard::One("Call Lena".into()));
    }
}

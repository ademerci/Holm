//! Password field (8.7): a string shown as one `•` per character; copy and cut do nothing; no input methods.

use holm_base::{FieldId, Zeroizing};

#[derive(Debug)]
pub struct PasswordField {
    pub id: FieldId,
    text: Zeroizing<Vec<char>>,
    caret: usize,
    /// Start of the selection; `Some(0)` with the caret at the end is the whole string.
    anchor: Option<usize>,
}

/// Keys the password field takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    SelectAll,
    Copy,
    Cut,
}

impl PasswordField {
    pub fn new(id: FieldId) -> Self {
        Self {
            id,
            text: Zeroizing::new(Vec::new()),
            caret: 0,
            anchor: None,
        }
    }

    /// What is drawn: one bullet per character.
    pub fn shown(&self) -> String {
        "•".repeat(self.text.len())
    }

    /// The reader never gets the value (widget table).
    pub fn reader_value(&self) -> Option<String> {
        None
    }

    /// Whether Cut and Copy of the right-click menu are enabled: never here.
    pub fn can_copy(&self) -> bool {
        false
    }

    /// The string, for the owner's unlock try.
    pub fn secret(&self) -> String {
        self.text.iter().collect()
    }

    fn take_selection(&mut self) -> bool {
        match self.anchor.take() {
            Some(a) if a != self.caret => {
                let (s, e) = (a.min(self.caret), a.max(self.caret));
                self.text.drain(s..e);
                self.caret = s;
                true
            }
            _ => false,
        }
    }

    /// Typed or pasted text at the caret (replaces a selection).
    pub fn insert(&mut self, s: &str) {
        self.take_selection();
        for ch in s.chars().filter(|c| !c.is_control()) {
            self.text.insert(self.caret, ch);
            self.caret += 1;
        }
    }

    /// A key; Copy and Cut never reach the clipboard.
    pub fn key(&mut self, k: Key) {
        match k {
            Key::Backspace if !self.take_selection() && self.caret > 0 => {
                self.caret -= 1;
                self.text.remove(self.caret);
            }
            Key::Delete if !self.take_selection() && self.caret < self.text.len() => {
                self.text.remove(self.caret);
            }
            Key::Left => (self.anchor, self.caret) = (None, self.caret.saturating_sub(1)),
            Key::Right => (self.anchor, self.caret) = (None, (self.caret + 1).min(self.text.len())),
            Key::Home => (self.anchor, self.caret) = (None, 0),
            Key::End => (self.anchor, self.caret) = (None, self.text.len()),
            Key::SelectAll => self.select_all(),
            _ => {}
        }
    }

    /// After a refused try on the lock screen the string is selected whole.
    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (Some(0), self.text.len());
    }

    /// Wiped when the try succeeds and when the page or window goes.
    pub fn wipe(&mut self) {
        *self = Self::new(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T16 (password part): shows bullets, copies nothing, paste inserts at the caret.
    #[test]
    fn t16_password_field() {
        let mut p = PasswordField::new(FieldId(7));
        p.insert("hunter");
        assert_eq!(p.shown(), "••••••");
        assert!(!p.can_copy());
        assert_eq!(p.reader_value(), None);
        p.key(Key::Home);
        p.key(Key::Right);
        p.insert("X\n");
        assert_eq!(p.secret(), "hXunter");
        p.key(Key::Copy);
        p.key(Key::Cut);
        assert_eq!(p.secret(), "hXunter");
        p.key(Key::Backspace);
        p.key(Key::Delete);
        assert_eq!(p.secret(), "hnter");
        p.select_all();
        p.insert("a");
        assert_eq!(p.secret(), "a");
        p.wipe();
        assert_eq!(p.shown(), "");
    }
}

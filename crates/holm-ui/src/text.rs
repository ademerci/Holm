//! Text field logic of step 8: undo history, the line-break rule, the clipboard path through the core, and
//! input-method composition (S3) kept out of the draft.
//!
//! shortcut: a `String` with a byte cursor stands in for `parley`'s `PlainEditor` (no layout, selection by
//! pointer, word movement or caret drawing); upgrade when `parley` is allowed into the tree (findings, gap 2).

use holm_base::FieldId;

use crate::compose::{Composition, Ev, Out};

/// Earlier states a field keeps for Ctrl+Z (8.1).
pub const UNDO_DEPTH: usize = 100;

/// What the field asks of the core (8.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// `Clipboard::Put(text)`.
    Put(String),
    /// `Clipboard::PasteInto(field)`.
    PasteInto(FieldId),
}

#[derive(Debug, Clone)]
pub struct TextField {
    pub id: FieldId,
    multiline: bool,
    text: String,
    cursor: usize,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    pub ime: Composition,
}

/// One-line rule (8.1): line breaks at both ends are removed, each run inside becomes one blank.
pub fn one_line(s: &str) -> String {
    let mut out = String::new();
    let mut in_break = false;
    for ch in s.trim_matches(['\r', '\n']).chars() {
        if ch == '\r' || ch == '\n' {
            in_break = true;
            continue;
        }
        if in_break {
            out.push(' ');
            in_break = false;
        }
        out.push(ch);
    }
    out
}

impl TextField {
    pub fn new(id: FieldId, multiline: bool) -> Self {
        Self {
            id,
            multiline,
            text: String::new(),
            cursor: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            ime: Composition::default(),
        }
    }

    /// The draft: never holds the composing text (8.3).
    pub fn draft(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, at: usize) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.cursor = at;
    }

    fn remember(&mut self) {
        if self.undo.len() == UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push((self.text.clone(), self.cursor));
        self.redo.clear();
    }

    /// Inserts at the cursor (a key, a commit or a paste): one undo state.
    pub fn insert(&mut self, s: &str) {
        let s = if self.multiline {
            s.to_string()
        } else {
            one_line(s)
        };
        if s.is_empty() {
            return;
        }
        self.remember();
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }

    pub fn backspace(&mut self) {
        if let Some(ch) = self.text[..self.cursor].chars().next_back() {
            self.remember();
            self.cursor -= ch.len_utf8();
            self.text.remove(self.cursor);
        }
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo
                .push((std::mem::take(&mut self.text), self.cursor));
            (self.text, self.cursor) = s;
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo
                .push((std::mem::take(&mut self.text), self.cursor));
            (self.text, self.cursor) = s;
        }
    }

    /// Copy of the whole text (selection is the editor's; see the module's shortcut).
    pub fn copy(&self) -> Ask {
        Ask::Put(self.text.clone())
    }

    /// Cut removes the text at once; it comes back with Ctrl+Z.
    pub fn cut(&mut self) -> Ask {
        self.remember();
        self.cursor = 0;
        Ask::Put(std::mem::take(&mut self.text))
    }

    pub fn paste(&self) -> Ask {
        Ask::PasteInto(self.id)
    }

    /// The core's answer `Pasted { field, text }`; inserted only if this field is still the focused one.
    pub fn pasted(&mut self, field: FieldId, text: &str, focused: Option<FieldId>) {
        if field == self.id && focused == Some(self.id) {
            self.insert(text);
        }
    }

    /// An input-method event (S3). Returns what the field must still do besides its own insert.
    pub fn ime_event(&mut self, e: Ev) -> Out {
        let out = self.ime.event(e);
        if let Out::Insert(t) = &out {
            self.insert(t);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> TextField {
        TextField::new(FieldId(3), false)
    }

    #[test]
    fn one_line_rule() {
        assert_eq!(one_line("\r\na\n\n\nb\r\nc\n"), "a b c");
        let mut m = TextField::new(FieldId(1), true);
        m.insert("a\n\nb");
        assert_eq!(m.draft(), "a\n\nb");
    }

    #[test]
    fn undo_keeps_a_hundred_states() {
        let mut f = field();
        for _ in 0..150 {
            f.insert("x");
        }
        for _ in 0..200 {
            f.undo();
        }
        assert_eq!(f.draft().len(), 50);
        f.redo();
        assert_eq!(f.draft().len(), 51);
        let mut f = field();
        f.insert("hello");
        assert_eq!(f.cut(), Ask::Put("hello".into()));
        assert_eq!(f.draft(), "");
        f.undo();
        assert_eq!(f.draft(), "hello");
    }

    #[test]
    fn t15_composing_text_is_not_the_draft() {
        // German dead key and Japanese kana: preedit never reaches the draft, the commit does.
        let mut f = field();
        f.insert("Gr");
        assert_eq!(f.ime_event(Ev::Preedit("´".into())), Out::Started);
        assert_eq!(f.draft(), "Gr");
        f.ime_event(Ev::Stop);
        f.insert("ü");
        assert_eq!(f.ime_event(Ev::Preedit("にほ".into())), Out::Started);
        f.ime_event(Ev::Preedit("にほん".into()));
        assert_eq!(f.draft(), "Grü");
        assert_eq!(
            f.ime_event(Ev::EnterOrEscape),
            Out::ToInputMethod,
            "Enter while composing is the input method's"
        );
        f.ime_event(Ev::Stop);
        assert_eq!(
            f.ime_event(Ev::Commit("日本".into())),
            Out::Insert("日本".into())
        );
        assert_eq!(f.draft(), "Grü日本");
        assert_eq!(
            f.ime_event(Ev::EnterOrEscape),
            Out::None,
            "Enter in the commit's turn does nothing"
        );
        // Arabic keeps its logical order in the draft; drawing it right to left is parley's (gap 2).
        let mut a = field();
        a.insert("مرحبا Holm");
        assert_eq!(a.draft(), "مرحبا Holm");
    }

    #[test]
    fn t16_paste_inserts_at_the_cursor_when_still_focused() {
        let mut f = field();
        f.insert("ac");
        f.set_cursor(1);
        assert_eq!(f.paste(), Ask::PasteInto(FieldId(3)));
        f.pasted(FieldId(3), "b\nb", Some(FieldId(4)));
        assert_eq!(f.draft(), "ac", "focus moved on: nothing");
        f.pasted(FieldId(3), "b\nb", Some(FieldId(3)));
        assert_eq!(f.draft(), "ab bc");
        assert_eq!(f.cursor(), 4);
        assert_eq!(f.copy(), Ask::Put("ab bc".into()));
    }
}

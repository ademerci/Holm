//! Text field of step 8: `parley`'s `PlainEditor` (caret, selection, word moves, lines), plus the undo history,
//! the line-break rule, the clipboard path through the core, and input-method composition (S3) kept out of the draft.

use holm_base::FieldId;
use parley::{BoundingBox, PlainEditor, PlainEditorDriver};

use crate::compose::{Composition, Ev, Out};
use crate::fonts::Fonts;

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

#[derive(Clone)]
pub struct TextField {
    pub id: FieldId,
    multiline: bool,
    editor: PlainEditor<()>,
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
    pub fn new(id: FieldId, multiline: bool, font_size: f32) -> Self {
        Self {
            id,
            multiline,
            editor: PlainEditor::new(font_size),
            undo: Vec::new(),
            redo: Vec::new(),
            ime: Composition::default(),
        }
    }

    /// Caret moves, selection by pointer, word moves, Up/Down, Home/End, Ctrl+A (8.1).
    /// Text changes go through this type's own methods, so they reach the undo history.
    pub fn driver<'a>(&'a mut self, fx: &'a mut Fonts) -> PlainEditorDriver<'a, ()> {
        self.editor.driver(&mut fx.font, &mut fx.layout)
    }

    pub fn editor(&self) -> &PlainEditor<()> {
        &self.editor
    }

    /// The draft: never holds the composing text (8.3).
    pub fn draft(&self) -> String {
        self.editor.text().chars().collect()
    }

    /// Caret byte offset in the draft.
    pub fn cursor(&self) -> usize {
        self.editor.raw_selection().focus().index()
    }

    fn remember(&mut self) {
        if self.undo.len() == UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push((self.draft(), self.cursor()));
        self.redo.clear();
    }

    fn restore(&mut self, fx: &mut Fonts, (text, at): (String, usize)) {
        self.editor.set_text(&text);
        self.driver(fx).move_to_byte(at);
    }

    /// Inserts at the cursor or over the selection (a key, a commit or a paste): one undo state.
    /// Keys that reach the field while composing do nothing (8.2).
    pub fn insert(&mut self, fx: &mut Fonts, s: &str) {
        let s = if self.multiline {
            s.to_string()
        } else {
            one_line(s)
        };
        if s.is_empty() || self.editor.is_composing() {
            return;
        }
        self.remember();
        self.driver(fx).insert_or_replace_selection(&s);
    }

    pub fn backspace(&mut self, fx: &mut Fonts) {
        if self.editor.is_composing()
            || (self.cursor() == 0 && self.editor.raw_selection().is_collapsed())
        {
            return;
        }
        self.remember();
        self.driver(fx).backdelete();
    }

    pub fn delete(&mut self, fx: &mut Fonts) {
        let end = self.cursor() == self.editor.raw_text().len();
        if self.editor.is_composing() || (end && self.editor.raw_selection().is_collapsed()) {
            return;
        }
        self.remember();
        self.driver(fx).delete();
    }

    pub fn undo(&mut self, fx: &mut Fonts) {
        if let Some(s) = self.undo.pop() {
            self.redo.push((self.draft(), self.cursor()));
            self.restore(fx, s);
        }
    }

    pub fn redo(&mut self, fx: &mut Fonts) {
        if let Some(s) = self.redo.pop() {
            self.undo.push((self.draft(), self.cursor()));
            self.restore(fx, s);
        }
    }

    /// Copy of the selection; nothing selected, nothing sent.
    pub fn copy(&self) -> Option<Ask> {
        self.editor.selected_text().map(|t| Ask::Put(t.to_string()))
    }

    /// Cut removes the selection at once; it comes back with Ctrl+Z.
    pub fn cut(&mut self, fx: &mut Fonts) -> Option<Ask> {
        let ask = self.copy()?;
        self.remember();
        self.driver(fx).delete_selection();
        Some(ask)
    }

    pub fn paste(&self) -> Ask {
        Ask::PasteInto(self.id)
    }

    /// The core's answer `Pasted { field, text }`; inserted only if this field is still the focused one.
    pub fn pasted(&mut self, fx: &mut Fonts, field: FieldId, text: &str, focused: Option<FieldId>) {
        if field == self.id && focused == Some(self.id) {
            self.insert(fx, text);
        }
    }

    /// An input-method event (S3). Returns what the field must still do besides its own edits.
    pub fn ime_event(&mut self, fx: &mut Fonts, e: Ev) -> Out {
        let out = self.ime.event(e.clone());
        match (&e, &out) {
            (Ev::Preedit(t), _) => self.driver(fx).set_compose(t, Some((t.len(), t.len()))),
            (_, Out::Insert(t)) => {
                self.driver(fx).clear_compose();
                self.insert(fx, t);
            }
            (Ev::Stop | Ev::FocusLost, _) => self.driver(fx).clear_compose(),
            _ => {}
        }
        out
    }

    /// Where the system puts the candidate window (`winit`'s `set_ime_cursor_area`), in the field's own pixels.
    pub fn ime_cursor_area(&mut self, fx: &mut Fonts) -> BoundingBox {
        self.driver(fx).refresh_layout();
        self.editor.ime_cursor_area()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> (TextField, Fonts) {
        (TextField::new(FieldId(3), false, 16.0), Fonts::default())
    }

    #[test]
    fn one_line_rule() {
        assert_eq!(one_line("\r\na\n\n\nb\r\nc\n"), "a b c");
        let (_, mut fx) = field();
        let mut m = TextField::new(FieldId(1), true, 16.0);
        m.insert(&mut fx, "a\n\nb");
        assert_eq!(m.draft(), "a\n\nb");
    }

    #[test]
    fn undo_keeps_a_hundred_states() {
        let (mut f, mut fx) = field();
        for _ in 0..150 {
            f.insert(&mut fx, "x");
        }
        for _ in 0..200 {
            f.undo(&mut fx);
        }
        assert_eq!(f.draft().len(), 50);
        f.redo(&mut fx);
        assert_eq!(f.draft().len(), 51);
        let (mut f, mut fx) = field();
        f.insert(&mut fx, "hello");
        assert_eq!(f.cut(&mut fx), None, "nothing selected");
        f.driver(&mut fx).select_all();
        assert_eq!(f.cut(&mut fx), Some(Ask::Put("hello".into())));
        assert_eq!(f.draft(), "");
        f.undo(&mut fx);
        assert_eq!(f.draft(), "hello");
        assert_eq!(f.cursor(), 5, "caret as it was before the cut");
    }

    #[test]
    fn word_moves_selection_and_deletes() {
        let (mut f, mut fx) = field();
        f.insert(&mut fx, "one two three");
        f.driver(&mut fx).move_to_text_start();
        f.driver(&mut fx).move_word_right();
        f.driver(&mut fx).select_word_right();
        let sel = f.copy();
        assert!(
            matches!(&sel, Some(Ask::Put(t)) if t.contains("two")),
            "{sel:?}"
        );
        f.insert(&mut fx, " 2");
        assert!(f.draft().starts_with("one 2"), "{}", f.draft());
        f.driver(&mut fx).move_to_text_end();
        f.backspace(&mut fx);
        f.driver(&mut fx).move_to_text_start();
        f.delete(&mut fx);
        assert!(
            f.draft().starts_with("ne 2") && f.draft().ends_with("thre"),
            "{}",
            f.draft()
        );
        f.backspace(&mut fx);
        assert_eq!(
            f.undo.len(),
            4,
            "backspace at the start changes nothing and keeps no state"
        );
    }

    #[test]
    fn t15_composing_text_is_not_the_draft() {
        // German dead key and Japanese kana: preedit never reaches the draft, the commit does.
        let (mut f, mut fx) = field();
        f.insert(&mut fx, "Gr");
        assert_eq!(f.ime_event(&mut fx, Ev::Preedit("´".into())), Out::Started);
        assert_eq!(f.draft(), "Gr");
        f.insert(&mut fx, "x");
        assert_eq!(f.draft(), "Gr", "keys while composing do nothing");
        f.ime_event(&mut fx, Ev::Stop);
        f.insert(&mut fx, "ü");
        assert_eq!(
            f.ime_event(&mut fx, Ev::Preedit("にほ".into())),
            Out::Started
        );
        f.ime_event(&mut fx, Ev::Preedit("にほん".into()));
        assert_eq!(f.draft(), "Grü");
        assert_eq!(f.editor().raw_text(), "Grüにほん", "shown in the field");
        assert_eq!(
            f.ime_event(&mut fx, Ev::EnterOrEscape),
            Out::ToInputMethod,
            "Enter while composing is the input method's"
        );
        f.ime_event(&mut fx, Ev::Stop);
        assert_eq!(
            f.ime_event(&mut fx, Ev::Commit("日本".into())),
            Out::Insert("日本".into())
        );
        assert_eq!(f.draft(), "Grü日本");
        assert_eq!(
            f.ime_event(&mut fx, Ev::EnterOrEscape),
            Out::None,
            "Enter in the commit's turn does nothing"
        );
        f.ime_event(&mut fx, Ev::Preedit("か".into()));
        assert_eq!(f.ime_event(&mut fx, Ev::FocusLost), Out::ResetInputMethod);
        assert_eq!(
            f.editor().raw_text(),
            "Grü日本",
            "focus lost: composition vanishes"
        );
        // Arabic keeps its logical order in the draft.
        let (mut a, mut fx) = field();
        a.insert(&mut fx, "مرحبا Holm");
        assert_eq!(a.draft(), "مرحبا Holm");
    }

    #[test]
    fn ime_cursor_area_follows_the_caret_and_the_composition() {
        let (mut f, mut fx) = field();
        let start = f.ime_cursor_area(&mut fx);
        f.insert(&mut fx, "Holm Holm");
        let end = f.ime_cursor_area(&mut fx);
        assert!(end.x0 > start.x0, "{start:?} {end:?}");
        f.ime_event(&mut fx, Ev::Preedit("にほん".into()));
        let comp = f.ime_cursor_area(&mut fx);
        assert!(
            comp.x0 >= end.x0 - 0.5 && comp.x1 > comp.x0,
            "bounds the preedit: {comp:?}"
        );
    }

    #[test]
    fn t16_paste_inserts_at_the_cursor_when_still_focused() {
        let (mut f, mut fx) = field();
        f.insert(&mut fx, "ac");
        f.driver(&mut fx).move_to_byte(1);
        assert_eq!(f.paste(), Ask::PasteInto(FieldId(3)));
        f.pasted(&mut fx, FieldId(3), "b\nb", Some(FieldId(4)));
        assert_eq!(f.draft(), "ac", "focus moved on: nothing");
        f.pasted(&mut fx, FieldId(3), "b\nb", Some(FieldId(3)));
        assert_eq!(f.draft(), "ab bc");
        assert_eq!(f.cursor(), 4);
    }
}

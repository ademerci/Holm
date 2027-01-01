//! Table S3: composition of a text field by an input method (step 8.2, 8.3).

/// Events I1..I5, mapped from `winit`'s `Ime` events as 8.2 says (`Enabled` maps to nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ev {
    /// I1: `Ime::Preedit` with a non-empty text.
    Preedit(String),
    /// I2: `Ime::Commit`.
    Commit(String),
    /// I3: `Ime::Preedit` with an empty text, or `Ime::Disabled`.
    Stop,
    /// I4: the field loses focus.
    FocusLost,
    /// I5: Enter or Escape.
    EnterOrEscape,
}

/// What the field does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    None,
    /// A composition starts (a notch field sends `Notch::FieldFocused { by_user: true }`).
    Started,
    /// Insert committed text at the cursor; counts as typing.
    Insert(String),
    /// Enter does the field's action, Escape the window's.
    Action,
    /// The key goes to the input method.
    ToInputMethod,
    /// The input method is told to reset.
    ResetInputMethod,
}

/// Composing text is shown underlined and is never part of the draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Composition {
    pub composing: Option<String>,
    committed_this_turn: bool,
}

impl Composition {
    /// A new turn of the event loop begins.
    pub fn new_turn(&mut self) {
        self.committed_this_turn = false;
    }

    pub fn event(&mut self, e: Ev) -> Out {
        let was = self.composing.take();
        match (was, e) {
            (None, Ev::Preedit(t)) => {
                self.composing = Some(t);
                Out::Started
            }
            (Some(_), Ev::Preedit(t)) => {
                self.composing = Some(t);
                Out::None
            }
            (_, Ev::Commit(t)) => {
                self.committed_this_turn = true;
                Out::Insert(t)
            }
            (_, Ev::Stop) | (None, Ev::FocusLost) => Out::None,
            (Some(_), Ev::FocusLost) => Out::ResetInputMethod,
            (None, Ev::EnterOrEscape) if self.committed_this_turn => Out::None,
            (None, Ev::EnterOrEscape) => Out::Action,
            (Some(t), Ev::EnterOrEscape) => {
                self.composing = Some(t);
                Out::ToInputMethod
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composing(t: &str) -> Composition {
        Composition {
            composing: Some(t.into()),
            committed_this_turn: false,
        }
    }

    /// T4: every cell of S3.
    #[test]
    fn t4_every_cell_of_s3() {
        let mut c = Composition::default();
        assert_eq!(c.event(Ev::Preedit("に".into())), Out::Started);
        assert_eq!(c.composing.as_deref(), Some("に"));
        let mut c = Composition::default();
        assert_eq!(c.event(Ev::Commit("a".into())), Out::Insert("a".into()));
        let mut c = Composition::default();
        assert_eq!(c.event(Ev::Stop), Out::None);
        assert_eq!(c.event(Ev::FocusLost), Out::None);
        assert_eq!(c.event(Ev::EnterOrEscape), Out::Action);
        assert_eq!(c, Composition::default());

        let mut c = composing("に");
        assert_eq!(c.event(Ev::Preedit("にほ".into())), Out::None);
        assert_eq!(c.composing.as_deref(), Some("にほ"));
        let mut c = composing("に");
        assert_eq!(
            c.event(Ev::Commit("日本".into())),
            Out::Insert("日本".into())
        );
        assert_eq!(c.composing, None);
        let mut c = composing("に");
        assert_eq!(c.event(Ev::Stop), Out::None);
        assert_eq!(c.composing, None);
        let mut c = composing("に");
        assert_eq!(c.event(Ev::FocusLost), Out::ResetInputMethod);
        assert_eq!(c.composing, None);
        let mut c = composing("に");
        assert_eq!(c.event(Ev::EnterOrEscape), Out::ToInputMethod);
        assert_eq!(c.composing.as_deref(), Some("に"));
    }

    #[test]
    fn enter_in_the_same_turn_as_a_commit_does_nothing() {
        let mut c = composing("に");
        c.event(Ev::Stop); // winit's empty preedit before the commit
        c.event(Ev::Commit("日".into()));
        assert_eq!(c.event(Ev::EnterOrEscape), Out::None);
        c.new_turn();
        assert_eq!(c.event(Ev::EnterOrEscape), Out::Action);
    }
}

//! Text fields and their drafts (view-models.md, step D2).

use std::collections::BTreeMap;

/// A live field (D2): the area holds the text and raises `text_rev` only when it changes it.
#[derive(Debug, Default)]
pub struct LiveField {
    text: String,
    rev: Option<u64>,
}

impl LiveField {
    /// A field just built is filled from the view whatever its number.
    pub fn built(text: &str, rev: u64) -> Self {
        Self {
            text: text.to_owned(),
            rev: Some(rev),
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// The user typed; the caller sends the area's intent with the returned text.
    pub fn typed(&mut self, text: &str) -> &str {
        self.text = text.to_owned();
        &self.text
    }
    /// A view arrived: its text replaces the field's only when the number rose.
    pub fn view(&mut self, text: &str, rev: u64) {
        if self.rev.is_none_or(|r| rev > r) {
            self.text = text.to_owned();
            self.rev = Some(rev);
        }
    }
}

/// A value field (D2): follows the view until typed in, then keeps the typed text.
#[derive(Debug, Default)]
pub struct ValueField {
    text: String,
    typed: bool,
}

impl ValueField {
    pub fn built(value: &str) -> Self {
        Self {
            text: value.to_owned(),
            typed: false,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn is_typed(&self) -> bool {
        self.typed
    }
    pub fn typed(&mut self, text: &str) {
        self.text = text.to_owned();
        self.typed = true;
    }
    pub fn view(&mut self, value: &str) {
        if !self.typed {
            self.text = value.to_owned();
        }
    }
    /// Committed (Apply, Enter, focus loss): shows `shown` and follows the view again.
    pub fn commit(&mut self, shown: &str) {
        self.text = shown.to_owned();
        self.typed = false;
    }
    /// D1: a view brought the typed value itself; the field counts as not typed in again.
    pub fn untype(&mut self) {
        self.typed = false;
    }
}

/// A field sent once that the area can refuse (D2.4) and the password fields (D2.6).
/// The text stays when sent; it is cleared only once the view says it was taken.
/// A password is never cleaned (intent rule 3).
/// shortcut: plain `String`, not wiped on drop; switch to `holm_base::Zeroizing` once
/// `zeroize` can enter the workspace (docs/findings-pkg-0-7.md, finding 5).
#[derive(Debug, Default)]
pub struct SentField {
    text: String,
    sent_at: Option<u64>,
}

impl SentField {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn typed(&mut self, text: &str) {
        self.text = text.to_owned();
    }
    /// Sends the text as typed, remembering the view's `taken` at that moment.
    pub fn send(&mut self, taken_now: u64) -> String {
        self.sent_at = Some(taken_now);
        self.text.clone()
    }
    /// A view arrived; `taken` above the value at sending (or the form closed) clears the field.
    pub fn view(&mut self, taken: u64, form_closed: bool) {
        if form_closed || self.sent_at.is_some_and(|s| taken > s) {
            *self = Self::default();
        }
    }
}

/// What the chat view says that the drafts follow (D2.2, D2.5).
#[derive(Debug, Clone)]
pub struct ChatFacts<'a, K, M> {
    /// The message being edited, with its text as it is.
    pub editing: Option<(K, M, &'a str)>,
    pub loaded: bool,
    /// Every row of the unfiltered list; `None` while the search field is not empty.
    pub known: Option<&'a [K]>,
}

/// The message drafts of the run (D2.1 to D2.5), keyed by conversation.
#[derive(Debug)]
pub struct ChatDrafts<K, M> {
    texts: BTreeMap<K, String>,
    open: Option<K>,
    edit: Option<(K, M, String)>,
}

impl<K, M> Default for ChatDrafts<K, M> {
    fn default() -> Self {
        Self {
            texts: BTreeMap::new(),
            open: None,
            edit: None,
        }
    }
}

impl<K: Ord + Clone, M: PartialEq + Clone> ChatDrafts<K, M> {
    /// What the box shows now.
    pub fn shown(&self) -> &str {
        if let Some((_, _, t)) = &self.edit {
            return t;
        }
        self.open
            .as_ref()
            .and_then(|k| self.texts.get(k))
            .map_or("", String::as_str)
    }

    pub fn draft(&self, key: &K) -> Option<&str> {
        self.texts.get(key).map(String::as_str)
    }

    pub fn editing(&self) -> Option<(&K, &M)> {
        self.edit.as_ref().map(|(k, m, _)| (k, m))
    }

    /// D2.1: a conversation opened. Returns the text for the one `Chat::Draft`.
    pub fn open(&mut self, key: K) -> &str {
        if self.edit.as_ref().is_some_and(|(k, _, _)| *k != key) {
            self.edit = None;
        }
        self.open = Some(key);
        self.shown()
    }

    /// The user typed; the edit draft changes while one is open.
    pub fn typed(&mut self, text: &str) {
        if let Some((_, _, t)) = &mut self.edit {
            *t = text.to_owned();
        } else if let Some(k) = &self.open {
            if text.is_empty() {
                self.texts.remove(k);
            } else {
                self.texts.insert(k.clone(), text.to_owned());
            }
        }
    }

    /// D2.3: `Chat::Send { chat, text }` from the message box, under the draft's own key.
    /// Nothing while the box is off, the text is only blanks, or an edit is open.
    pub fn send(&mut self, box_on: bool) -> Option<(K, String)> {
        if self.edit.is_some() || !box_on {
            return None;
        }
        let key = self.open.clone()?;
        if self.texts.get(&key)?.trim().is_empty() {
            return None;
        }
        self.texts.remove(&key).map(|t| (key, t))
    }

    /// A GIF click or "Say hi": its own text, the draft stays.
    pub fn send_own(&self, text: &str) -> Option<(K, String)> {
        self.open.clone().map(|k| (k, text.to_owned()))
    }

    /// A chat view arrived. Returns `true` when the box came to show another text
    /// without typing, so the caller sends `Chat::Draft` once (D2.1).
    pub fn view(&mut self, facts: &ChatFacts<'_, K, M>) -> bool {
        let before = self.shown().to_owned();
        match &facts.editing {
            Some((k, m, text)) => {
                let same = self
                    .edit
                    .as_ref()
                    .is_some_and(|(ek, em, _)| ek == k && em == m);
                if !same {
                    self.edit = Some((k.clone(), m.clone(), (*text).to_owned()));
                }
            }
            None => self.edit = None,
        }
        if facts.loaded
            && let Some(known) = facts.known
        {
            self.texts.retain(|k, _| known.contains(k));
            if self
                .edit
                .as_ref()
                .is_some_and(|(k, _, _)| !known.contains(k))
            {
                self.edit = None;
            }
        }
        before != self.shown()
    }
}

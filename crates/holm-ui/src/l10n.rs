//! Hook for the app's translation catalog, so text layout can show every catalog key translated.

use std::borrow::Cow;
use std::sync::OnceLock;

static TRANSLATOR: OnceLock<fn(&str) -> String> = OnceLock::new();

/// Set once at startup by the app (its `L10n::t`). Without it text stays as written.
pub fn set_translator(translate: fn(&str) -> String) {
    let _ = TRANSLATOR.set(translate);
}

pub fn t(text: &str) -> Cow<'_, str> {
    match TRANSLATOR.get() {
        Some(translate) => Cow::Owned(translate(text)),
        None => Cow::Borrowed(text),
    }
}

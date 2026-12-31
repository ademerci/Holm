//! `holm-base`: shared rules of `docs/design/formats-basics.md` and the shared message types of `events-and-effects.md`.

pub mod base64;
pub mod json;
pub mod msg;
pub mod number;
pub mod text;
pub mod time;

/// Wiped buffers for passwords and secret copies (crates.md, *Wiped buffers outside those crates*).
pub use zeroize::Zeroizing;

/// The id the UI gives every text field; the core only hands it back (view-models.md, *Field ids*).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldId(pub u32);

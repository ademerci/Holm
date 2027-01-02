//! `holm-base`: shared rules of `docs/design/formats-basics.md` and the shared message types of `events-and-effects.md`.

pub use errcode::ErrorCode;
pub use zeroize::Zeroizing;

pub mod base64;
pub mod errcode;
pub mod json;
pub mod msg;
pub mod number;
pub mod picture;
pub mod safety;
pub mod screen;
pub mod text;
pub mod time;
pub mod url;

/// The id the UI gives every text field; the core only hands it back (view-models.md, *Field ids*).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldId(pub u32);

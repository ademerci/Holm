//! `holm-wire`: the byte formats exchanged with another Holm or the relay. Package 2.1 of `docs/waves.md`
//! fills the sealed notes (`formats-notes.md`), the group list parts, the long friend code as a note reads it
//! (`formats-identity.md` 6.3) and the relay protocol (`formats-relay.md`). Package 2.5 adds the Beam formats
//! (`formats-transfer.md`, the greeting of `formats-channel.md` 5).

pub mod chat;
pub mod code;
pub mod focumon;
pub mod group;
pub mod note;
pub mod relay;
pub mod transfer;

/// For `holm-social`, which reaches `holm-crypto` only through this crate (`crates.md` conflict 2).
pub use holm_crypto::{KeyText, find_invite_code, sha256};

use holm_base::text::clusters;

/// Length in UTF-16 units, as old Holm counts "units".
pub(crate) fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// GUID "N" (`formats-notes.md` 6.5): 32 hex digits of either case after white space at both ends is skipped.
/// The id is kept as written, white space included.
pub(crate) fn guid_n(s: &str) -> bool {
    is_hex32(s.trim_matches(char::is_whitespace))
}

pub(crate) fn is_hex32(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Longest start of `s` that ends between whole grapheme clusters and passes `fits`.
pub(crate) fn cut_clusters(s: &str, fits: impl Fn(&str) -> bool) -> &str {
    let mut end = 0;
    for c in clusters(s) {
        if !fits(&s[..end + c.len()]) {
            break;
        }
        end += c.len();
    }
    &s[..end]
}

/// Another person's inbox name (`formats-identity.md` 4.2): 1 to 64 of `A-Z a-z 0-9 _ -`.
pub fn is_inbox_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The server check of `formats-identity.md` 6.4, given by the caller. It lives in `holm-net` for now
/// (`docs/findings-pkg-0-6.md`), which `holm-wire` may not call; see `docs/findings-pkg-2-1.md`.
pub type ServerCheck<'a> = &'a dyn Fn(&str) -> bool;

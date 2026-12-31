//! `holm-crypto`: every key, secret and seal of Holm (`docs/design/crypto.md`). The only crate that calls the
//! cryptography library (`aws-lc-rs`, `crypto.md` Limits); it keeps no state of its own.
//!
//! Key types implement neither `Debug` nor `Display`, so a secret cannot reach a log by formatting (I.2):
//!
//! ```compile_fail
//! let k = holm_crypto::LocalKey::from_bytes([0x42; 32]);
//! println!("{:?}", k);
//! ```
//!
//! ```compile_fail
//! let s = holm_crypto::ShareSecret::from_bytes([1; 16]);
//! println!("{}", s);
//! ```

mod account;
mod channel;
mod identity;
mod invite;
mod labels;
mod lower;
mod misc;
mod note;
mod prim;
mod seal;
mod secret;

pub use account::{
    AccountKeys, normalize_email, section_open, section_seal, vault_open, vault_seal,
};
pub use channel::{
    Channel, ChannelKeys, ChannelSecret, CheckCode, Nearby, ReconnectKind, Role, ShareSecret,
    channel_keys, find_beam_code, new_beam_code, reconnect_secret,
};
pub use identity::{Identity, KeyText, group_safety_number, inbox_of, safety_number};
pub use invite::{
    InviteKeys, find_invite_code, new_invite_code, open_card, proof_matches, seal_card,
};
pub use misc::{
    CursorKey, Sha256, TotpAlg, cursor_open, lock_hash, lock_is_damaged, lock_matches, sha256,
    totp, verify_release,
};
pub use note::{Suite, open_note, replay_id, seal_note};
pub use seal::{
    ChatFileKey, GifKey, LocalKey, Purpose, gif_key, open_chats, open_gif, open_local, seal_chats,
    seal_gif, seal_local,
};
pub use secret::{Secret, SecretBytes, new_key_bytes, random_bytes};

/// Every kind of failure (`crypto.md` *Inputs and outputs*, Errors). None carries input bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoError {
    /// Outside input did not pass; no detail, so no oracle.
    Refused,
    /// No random bytes.
    Random,
    /// The library failed on valid input.
    Library,
    TooLarge,
    NotForUs,
    Damaged,
    WrongKey,
    NoCard,
    BadAttempt,
    BadFrame,
    Io,
    Closed,
    BadKey,
    UnknownFormat,
    TooShort,
    CannotOpen,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}
impl std::error::Error for CryptoError {}

#[cfg(test)]
mod tests;

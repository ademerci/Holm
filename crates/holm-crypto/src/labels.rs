//! Every label, each with its contract section (I.5). Labels with `WinNotch` keep that name.

pub(crate) const PURPOSE_FRIENDS_KEY: &[u8] = b"WinNotch friends key"; // formats-identity 1.1, formats-files 4.1
pub(crate) const PURPOSE_ACCOUNT: &[u8] = b"Holm account"; // formats-files 4.1
pub(crate) const PURPOSE_TOTP: &[u8] = b"Holm TotpStore v1"; // formats-files 4.1
pub(crate) const TOKEN_V2: &[u8] = b"Holm relay read v2"; // formats-identity 4.1
pub(crate) const TOKEN_V1: &[u8] = b"Holm relay read v1\0"; // formats-identity 4.1
pub(crate) const INBOX_PREFIX: &str = "wnf-"; // formats-identity 4.2
pub(crate) const NOTE_KEY: &[u8] = b"WinNotch friends v1"; // formats-identity 5.1, formats-notes 3.1
pub(crate) const CHAT_STORE: &[u8] = b"Holm-ChatStore-v1"; // formats-identity 5.2, formats-files 6.1
pub(crate) const CHAT_FILE_MARK: &[u8] = b"HMC1\n"; // formats-files 6.1
pub(crate) const GIF_CACHE: &[u8] = b"Holm-GifCache-v1"; // crypto.md D.4, formats-files 10.2
pub(crate) const GIF_FILE_MARK: &[u8] = b"HMG1\n"; // crypto.md D.4
pub(crate) const INVITE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"; // formats-identity 7.1
pub(crate) const INVITE_SALT: &[u8] = b"Holm friend invite v2"; // formats-identity 7.2
pub(crate) const INVITE_INBOX_PREFIX: &str = "holm-inv-"; // formats-identity 7.2
pub(crate) const CARD_PREFIX: &str = "hinv1 "; // formats-identity 7.3
pub(crate) const LOWER_BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567"; // formats-identity 1.1
pub(crate) const SAFETY_TWO: &[u8] = b"Holm-E2E-v1|"; // formats-identity 8.1
pub(crate) const SAFETY_GROUP: &[u8] = b"Holm-GroupE2E-v1|"; // formats-identity 8.2
pub(crate) const NOTE_PREFIX: &str = "wnf1 "; // formats-notes 2
pub(crate) const CHANNEL_KEY: &[u8] = b"WinNotch transfer key v1"; // formats-channel 3
pub(crate) const MEETING_TOKEN: &[u8] = b"WinNotch relay token v1"; // formats-channel 3
pub(crate) const STREAM_RECONNECT: &str = "holm-stream-reconnect:"; // formats-channel 3.4
pub(crate) const CALL_RECONNECT: &str = "holm-call-reconnect:"; // formats-channel 3.4
pub(crate) const LAN_KEY: &[u8] = b"WinNotch LAN v1"; // formats-channel 6.2
pub(crate) const LAN_SAS: &[u8] = b"Holm LAN SAS v1"; // formats-channel 6.2
pub(crate) const ACCOUNT_SALT: &str = "holm-account-v1:"; // formats-account 2.2
pub(crate) const ACCOUNT_SIGN_IN: &[u8] = b"holm sign-in"; // formats-account 2.2
pub(crate) const ACCOUNT_VAULT: &[u8] = b"holm vault"; // formats-account 2.2
pub(crate) const ACCOUNT_MARK: &str = "v1."; // formats-account 3.1
pub(crate) const LOCK_MARK: &str = "v1:"; // formats-files 5.4

/// The 27 fixed bytes before X and Y of a P-256 SPKI (formats-identity 3, formats-channel 6.1).
pub(crate) const SPKI_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A,
    0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

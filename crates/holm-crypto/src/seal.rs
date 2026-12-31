//! Seals at rest: F9 (chat file and GIF cache) and F10 (Linux seal with `secret.key`); `crypto.md` D,
//! `formats-files.md` 4.3, 6.1 and 10.2, `formats-identity.md` 2.3 and 5.2.

use crate::identity::KeyText;
use crate::labels::*;
use crate::{CryptoError, Secret, SecretBytes, prim};
use holm_base::base64;

/// The Linux seal key D3, the 32 bytes of `secret.key`, handed over by `holm-data`.
pub struct LocalKey(Secret<32>);
impl LocalKey {
    pub fn from_bytes(b: [u8; 32]) -> Self {
        Self(Secret::from_bytes(b))
    }
}

/// The chat file key D7 (`formats-identity.md` 5.2).
pub struct ChatFileKey(Secret<32>);
impl ChatFileKey {
    pub(crate) fn derive(d: &[u8; 32], public: &KeyText) -> Result<Self, CryptoError> {
        let mut k = [0u8; 32];
        prim::hkdf(d, Some(CHAT_STORE), public.as_str().as_bytes(), &mut k)?;
        Ok(Self(Secret::from_bytes(k)))
    }
}

/// The GIF cache key D8 (D.4).
pub struct GifKey(Secret<32>);

/// The three purposes of `formats-files.md` 4.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    FriendsKey,
    Account,
    TotpStore,
}
impl Purpose {
    /// The purpose bytes, also handed to `Secrets::seal` on Windows.
    pub fn label(self) -> &'static [u8] {
        match self {
            Purpose::FriendsKey => PURPOSE_FRIENDS_KEY,
            Purpose::Account => PURPOSE_ACCOUNT,
            Purpose::TotpStore => PURPOSE_TOTP,
        }
    }
}

/// `nonce ‖ tag ‖ ciphertext` under AES-256-GCM, the tag before the text.
pub(crate) fn seal_ntc(
    key: &[u8; 32],
    nonce: [u8; 12],
    aad: &[u8],
    plain: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let mut ct = plain.to_vec();
    let tag = prim::gcm_seal(key, &nonce, aad, &mut ct)?;
    Ok([&nonce[..], &tag, &ct].concat())
}

/// Opens `nonce ‖ tag ‖ ciphertext`; the caller has checked the length (at least 28).
pub(crate) fn open_ntc(key: &[u8; 32], sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let nonce: [u8; 12] = sealed[..12].try_into().expect("12");
    let mut data = sealed[28..].to_vec();
    if prim::gcm_open(key, &nonce, aad, &sealed[12..28], &mut data)? {
        Ok(data)
    } else {
        Err(CryptoError::WrongKey)
    }
}

fn nonce() -> Result<[u8; 12], CryptoError> {
    crate::random_bytes::<12>()
}

pub(crate) fn seal_local_with(
    key: &LocalKey,
    purpose: Purpose,
    plain: &[u8],
    n: [u8; 12],
) -> Result<Vec<u8>, CryptoError> {
    Ok([
        &[1u8][..],
        &seal_ntc(key.0.expose(), n, purpose.label(), plain)?,
    ]
    .concat())
}

/// F10: `01 ‖ nonce ‖ tag ‖ ciphertext`, AAD = the purpose bytes (`formats-files.md` 4.3).
pub fn seal_local(key: &LocalKey, purpose: Purpose, plain: &[u8]) -> Result<Vec<u8>, CryptoError> {
    seal_local_with(key, purpose, plain, nonce()?)
}

/// F10 open: shorter than 29 bytes or first byte not `01` is `Damaged`; a tag that does not verify is `WrongKey`.
pub fn open_local(
    key: &LocalKey,
    purpose: Purpose,
    sealed: &[u8],
) -> Result<SecretBytes, CryptoError> {
    if sealed.len() < 29 || sealed[0] != 1 {
        return Err(CryptoError::Damaged);
    }
    open_ntc(key.0.expose(), &sealed[1..], purpose.label()).map(SecretBytes::new)
}

/// Tolerant reading of a file (I.3): a byte order mark and white space at both ends removed.
fn trim_file(b: &[u8]) -> &[u8] {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    b.trim_ascii()
}

pub(crate) fn seal_chats_with(
    key: &ChatFileKey,
    plain: &[u8],
    n: [u8; 12],
) -> Result<Vec<u8>, CryptoError> {
    let sealed = seal_ntc(key.0.expose(), n, CHAT_STORE, plain)?;
    Ok([CHAT_FILE_MARK, base64::encode(&sealed).as_bytes()].concat())
}

/// F9: the sealed `chats.json`: `HMC1` LF + Base64(nonce ‖ tag ‖ ciphertext), a new nonce each save.
pub fn seal_chats(key: &ChatFileKey, plain: &[u8]) -> Result<Vec<u8>, CryptoError> {
    seal_chats_with(key, plain, nonce()?)
}

/// F9 open: wrong form (no mark, bad Base64, below 28 bytes) is `Damaged`; a failed tag is `WrongKey`.
pub fn open_chats(key: &ChatFileKey, bytes: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let rest = trim_file(bytes)
        .strip_prefix(CHAT_FILE_MARK)
        .ok_or(CryptoError::Damaged)?;
    let text = std::str::from_utf8(rest).map_err(|_| CryptoError::Damaged)?;
    let sealed = base64::decode(text).ok_or(CryptoError::Damaged)?;
    if sealed.len() < 28 {
        return Err(CryptoError::Damaged);
    }
    open_ntc(key.0.expose(), &sealed, CHAT_STORE)
}

/// F8: the GIF cache key, HKDF-Expand(D7, `Holm-GifCache-v1`, 32) (D.4).
pub fn gif_key(chat: &ChatFileKey) -> GifKey {
    let mut k = [0u8; 32];
    prim::hkdf_expand(chat.0.expose(), GIF_CACHE, &mut k).expect("32 bytes");
    GifKey(Secret::from_bytes(k))
}

pub(crate) fn seal_gif_with(
    key: &GifKey,
    name: &str,
    bytes: &[u8],
    n: [u8; 12],
) -> Result<Vec<u8>, CryptoError> {
    Ok([
        GIF_FILE_MARK,
        &seal_ntc(key.0.expose(), n, name.as_bytes(), bytes)?,
    ]
    .concat())
}

/// F9: a sealed GIF cache file, AAD = the file's full name (`<32 hex>.gif`).
pub fn seal_gif(key: &GifKey, name: &str, bytes: &[u8]) -> Result<Vec<u8>, CryptoError> {
    seal_gif_with(key, name, bytes, nonce()?)
}

/// F9 open of a GIF file; a file without the `HMG1` LF mark is the caller's plain GIF (`Damaged` here).
pub fn open_gif(key: &GifKey, name: &str, bytes: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let sealed = bytes
        .strip_prefix(GIF_FILE_MARK)
        .ok_or(CryptoError::Damaged)?;
    if sealed.len() < 28 {
        return Err(CryptoError::Damaged);
    }
    open_ntc(key.0.expose(), sealed, name.as_bytes())
}

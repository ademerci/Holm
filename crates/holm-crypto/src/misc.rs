//! F19 (settings lock, TOTP, Cursor, release signature) and F20 (SHA-256); `crypto.md` *The parts*,
//! `formats-files.md` 5.4, `formats-neighbours.md` 5.2 and 9.11.

use crate::labels::LOCK_MARK;
use crate::{CryptoError, SecretBytes, prim};
use holm_base::base64;
use zeroize::Zeroizing;

const LOCK_ROUNDS: u32 = 600_000;

/// F20: SHA-256 of the parts; for checks, names and fingerprints, never to make a key.
pub fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    prim::sha256(parts)
}

/// F20, streaming form.
pub struct Sha256(prim::Sha256State);
impl Sha256 {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(prim::Sha256State::new())
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes)
    }
    pub fn finish(self) -> [u8; 32] {
        self.0.finish()
    }
}

fn lock_with(password: &str, salt: [u8; 16]) -> String {
    let mut hash = Zeroizing::new([0u8; 32]);
    prim::pbkdf2_sha256(password.as_bytes(), &salt, LOCK_ROUNDS, &mut *hash);
    format!(
        "{LOCK_MARK}{}:{}",
        base64::encode(&salt),
        base64::encode(&*hash)
    )
}

/// F19: `v1:` + Base64(16 random salt bytes) + `:` + Base64(PBKDF2, 600,000 rounds, 32 bytes). An empty password
/// is never hashed (`Refused`). Run it in a `Job`.
pub fn lock_hash(password: &str) -> Result<String, CryptoError> {
    if password.is_empty() {
        return Err(CryptoError::Refused);
    }
    Ok(lock_with(password, crate::random_bytes::<16>()?))
}

fn lock_parts(stored: &str) -> Option<([u8; 16], [u8; 32])> {
    let rest = stored.strip_prefix(LOCK_MARK)?;
    let parts: Vec<&str> = rest.split(':').collect();
    let [salt, hash] = parts[..] else { return None };
    Some((
        base64::decode(salt)?.try_into().ok()?,
        base64::decode(hash)?.try_into().ok()?,
    ))
}

/// F19: a stored value not in the form of `formats-files.md` 5.4 is damaged.
pub fn lock_is_damaged(stored: &str) -> bool {
    lock_parts(stored).is_none()
}

/// F19: whether the password matches the stored value; a damaged value or an empty password matches nothing.
pub fn lock_matches(stored: &str, password: &str) -> bool {
    let Some((salt, hash)) = lock_parts(stored) else {
        return false;
    };
    if password.is_empty() {
        return false;
    }
    let mut got = Zeroizing::new([0u8; 32]);
    prim::pbkdf2_sha256(password.as_bytes(), &salt, LOCK_ROUNDS, &mut *got);
    prim::ct_eq(&*got, &hash)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotpAlg {
    Sha1,
    Sha256,
    Sha512,
}

/// F19: the code of now and the next one (RFC 6238, `formats-neighbours.md` 5.2), digit strings without gaps.
/// `key` is the decoded secret; an empty key, digits outside 6 to 8 or a period outside 5 to 300 is `Refused`.
pub fn totp(
    key: &[u8],
    unix_seconds: u64,
    period: u32,
    alg: TotpAlg,
    digits: u32,
) -> Result<(String, String), CryptoError> {
    if key.is_empty() || !(6..=8).contains(&digits) || !(5..=300).contains(&period) {
        return Err(CryptoError::Refused);
    }
    let alg = match alg {
        TotpAlg::Sha1 => prim::Hash::Sha1,
        TotpAlg::Sha256 => prim::Hash::Sha256,
        TotpAlg::Sha512 => prim::Hash::Sha512,
    };
    let code = |counter: u64| {
        let mac = prim::hmac(alg, key, &counter.to_be_bytes());
        let off = (mac[mac.len() - 1] & 15) as usize;
        let v = u32::from_be_bytes(mac[off..off + 4].try_into().expect("4")) & 0x7FFF_FFFF;
        format!("{:0w$}", v % 10u32.pow(digits), w = digits as usize)
    };
    let c = unix_seconds / period as u64;
    Ok((code(c), code(c + 1)))
}

/// The key of a Cursor sign-in (`formats-neighbours.md` 9.11).
pub enum CursorKey {
    /// The 32 bytes of `Local State`, already opened by the foreign-seal call of `Secrets`.
    Windows(crate::Secret<32>),
    /// The fixed key of Linux `v10`.
    Linux,
}

/// PBKDF2-HMAC-SHA1(`peanuts`, `saltysalt`, 1 round, 16 bytes), a public constant (9.11).
const CURSOR_LINUX_KEY: [u8; 16] = [
    0xFD, 0x62, 0x1F, 0xE5, 0xA2, 0xB4, 0x02, 0x53, 0x9D, 0xFA, 0x14, 0x7C, 0xA9, 0x27, 0x27, 0x78,
];

/// F19: opens a Cursor value with its `v10` prefix; `v11` and anything else is `CannotOpen`.
pub fn cursor_open(value: &[u8], key: &CursorKey) -> Result<SecretBytes, CryptoError> {
    let body = value.strip_prefix(b"v10").ok_or(CryptoError::CannotOpen)?;
    match key {
        CursorKey::Windows(k) => {
            if body.len() < 28 {
                return Err(CryptoError::CannotOpen);
            }
            let nonce: [u8; 12] = body[..12].try_into().expect("12");
            let (ct, tag) = body[12..].split_at(body.len() - 28);
            let mut data = ct.to_vec();
            match prim::gcm_open(k.expose(), &nonce, &[], tag, &mut data)? {
                true => Ok(SecretBytes::new(data)),
                false => Err(CryptoError::CannotOpen),
            }
        }
        CursorKey::Linux => {
            let mut data = body.to_vec();
            let n = prim::cbc_open_pkcs7(&CURSOR_LINUX_KEY, &[0x20; 16], &mut data)
                .ok_or(CryptoError::CannotOpen)?;
            data.truncate(n);
            Ok(SecretBytes::new(data))
        }
    }
}

/// F19: the library's Ed25519 verify of a release (`update.md`); the public keys are `holm-update`'s.
pub fn verify_release(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    prim::ed25519_verify(public_key, message, signature)
}

#[cfg(test)]
pub(crate) fn lock_with_salt(password: &str, salt: [u8; 16]) -> String {
    lock_with(password, salt)
}
#[cfg(test)]
pub(crate) const CURSOR_KEY_FOR_TEST: [u8; 16] = CURSOR_LINUX_KEY;

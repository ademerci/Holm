//! Account keys, vault and sections: F18; `crypto.md` E and `formats-account.md` 2 and 3.

use crate::labels::*;
use crate::lower::LOWER;
use crate::seal::{open_ntc, seal_ntc};
use crate::{CryptoError, Secret, SecretBytes, prim};
use holm_base::base64;
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

/// `formats-account.md` 2.1: trim, NFC, then the simple invariant lower case of the table (U+0130 unchanged).
pub fn normalize_email(text: &str) -> String {
    text.trim()
        .nfc()
        .map(|c| match LOWER.binary_search_by_key(&(c as u32), |p| p.0) {
            Ok(i) => char::from_u32(LOWER[i].1).expect("table holds characters"),
            Err(_) => c,
        })
        .collect()
}

/// The sign-in secret (43 characters) and the vault key (D15).
pub struct AccountKeys {
    sign_in: Secret<43>,
    vault_key: Secret<32>,
}

impl AccountKeys {
    /// F18: PBKDF2 (600,000 rounds) and two expands (2.2); the master and the password bytes are wiped. Run it in
    /// a `Job`.
    pub fn derive(email: &str, password: &str) -> AccountKeys {
        let password = Zeroizing::new(password.nfc().collect::<String>());
        let salt = format!("{ACCOUNT_SALT}{}", normalize_email(email));
        let mut master = Zeroizing::new([0u8; 32]);
        prim::pbkdf2_sha256(password.as_bytes(), salt.as_bytes(), 600_000, &mut *master);
        let (mut sign_in, mut vault) = (Zeroizing::new([0u8; 32]), [0u8; 32]);
        prim::hkdf_expand(&*master, ACCOUNT_SIGN_IN, &mut *sign_in).expect("32 bytes");
        prim::hkdf_expand(&*master, ACCOUNT_VAULT, &mut vault).expect("32 bytes");
        let text = Zeroizing::new(base64::encode_url(&*sign_in));
        AccountKeys {
            sign_in: Secret::from_bytes(text.as_bytes().try_into().expect("43")),
            vault_key: Secret::from_bytes(vault),
        }
    }
    /// The sign-in secret, sent to the account service as the password.
    pub fn sign_in_secret(&self) -> &str {
        std::str::from_utf8(self.sign_in.expose()).expect("ASCII")
    }
    pub fn vault_key(&self) -> &Secret<32> {
        &self.vault_key
    }
}

pub(crate) fn seal_text(
    key: &[u8; 32],
    context: &str,
    plain: &[u8],
    nonce: [u8; 12],
) -> Result<String, CryptoError> {
    Ok(format!(
        "{ACCOUNT_MARK}{}",
        base64::encode_url(&seal_ntc(key, nonce, context.as_bytes(), plain)?)
    ))
}

/// Checks of 3.3 in their order.
fn open_text(key: &[u8; 32], context: &str, text: &str) -> Result<Vec<u8>, CryptoError> {
    let rest = text
        .strip_prefix(ACCOUNT_MARK)
        .ok_or(CryptoError::UnknownFormat)?;
    let sealed = base64::decode_url(rest).ok_or(CryptoError::Damaged)?;
    if sealed.len() < 28 {
        return Err(CryptoError::TooShort);
    }
    open_ntc(key, &sealed, context.as_bytes())
}

pub(crate) fn vault_seal_with(
    vault_key: &Secret<32>,
    uid: &str,
    data_key: &Secret<32>,
    n: [u8; 12],
) -> Result<String, CryptoError> {
    seal_text(
        vault_key.expose(),
        &format!("vault:{uid}"),
        data_key.expose(),
        n,
    )
}

/// F18: the vault, the data key sealed under the vault key with context `vault:<uid>`.
pub fn vault_seal(
    vault_key: &Secret<32>,
    uid: &str,
    data_key: &Secret<32>,
) -> Result<String, CryptoError> {
    vault_seal_with(vault_key, uid, data_key, crate::random_bytes::<12>()?)
}

/// F18: opens the vault; gives the data key (exactly 32 bytes, else `Damaged`).
pub fn vault_open(
    vault_key: &Secret<32>,
    uid: &str,
    text: &str,
) -> Result<Secret<32>, CryptoError> {
    let mut plain = open_text(vault_key.expose(), &format!("vault:{uid}"), text)?;
    let key = <[u8; 32]>::try_from(&plain[..]).map_err(|_| CryptoError::Damaged);
    plain.fill(0);
    key.map(Secret::from_bytes)
}

pub(crate) fn section_seal_with(
    data_key: &Secret<32>,
    uid: &str,
    section: &str,
    plain: &[u8],
    n: [u8; 12],
) -> Result<String, CryptoError> {
    seal_text(
        data_key.expose(),
        &format!("data:{uid}/{section}"),
        plain,
        n,
    )
}

/// F18: a section sealed with context `data:<uid>/<section>`.
pub fn section_seal(
    data_key: &Secret<32>,
    uid: &str,
    section: &str,
    plain: &[u8],
) -> Result<String, CryptoError> {
    section_seal_with(data_key, uid, section, plain, crate::random_bytes::<12>()?)
}

/// F18: opens a section.
pub fn section_open(
    data_key: &Secret<32>,
    uid: &str,
    section: &str,
    text: &str,
) -> Result<SecretBytes, CryptoError> {
    open_text(data_key.expose(), &format!("data:{uid}/{section}"), text).map(SecretBytes::new)
}

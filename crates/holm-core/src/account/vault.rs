use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use rand::Rng;
use thiserror::Error;
use zeroize::Zeroizing;

use super::keys::AccountKeys;
use crate::sharing::crypto::{base64url_decode, base64url_encode};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum VaultError {
    #[error("Unknown format.")]
    UnknownFormat,
    #[error("Damaged.")]
    Damaged,
    #[error("Too short.")]
    TooShort,
    #[error("Invalid key length.")]
    InvalidKeyLength,
    #[error("Decryption failed.")]
    AuthenticationFailed,
}

/// Sealing and opening account data with AES-256-GCM:
/// `"v1." + base64url(nonce[12] || tag[16] || ciphertext)`.
pub struct AccountVault;

impl AccountVault {
    pub const PREFIX: &'static str = "v1.";
    pub const NONCE_SIZE: usize = 12;
    pub const TAG_SIZE: usize = 16;

    pub fn new_data_key() -> Zeroizing<[u8; 32]> {
        let mut key = Zeroizing::new([0u8; 32]);
        rand::rng().fill_bytes(&mut *key);
        key
    }

    /// The data key, sealed with the vault key for this account (`uid`).
    pub fn wrap_data_key(
        keys: &AccountKeys,
        uid: &str,
        data_key: &[u8],
    ) -> Result<String, VaultError> {
        let context = format!("vault:{uid}");
        Self::seal(keys.vault_key(), data_key, &context)
    }

    pub fn unwrap_data_key(
        keys: &AccountKeys,
        uid: &str,
        wrapped: &str,
    ) -> Result<Zeroizing<[u8; 32]>, VaultError> {
        let context = format!("vault:{uid}");
        let plain = Self::open(keys.vault_key(), wrapped, &context)?;
        if plain.len() != 32 {
            return Err(VaultError::InvalidKeyLength);
        }
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(&plain);
        Ok(out)
    }

    /// One section of the account (`settings`, `friends`, ...), sealed for `uid` and `section` only.
    pub fn seal_section(
        data_key: &[u8; 32],
        uid: &str,
        section: &str,
        plain: &[u8],
    ) -> Result<String, VaultError> {
        let context = format!("data:{uid}/{section}");
        Self::seal(data_key, plain, &context)
    }

    pub fn open_section(
        data_key: &[u8; 32],
        uid: &str,
        section: &str,
        sealed_text: &str,
    ) -> Result<Vec<u8>, VaultError> {
        let context = format!("data:{uid}/{section}");
        Self::open(data_key, sealed_text, &context)
    }

    pub fn seal(key: &[u8], plain: &[u8], context: &str) -> Result<String, VaultError> {
        let mut nonce_bytes = [0u8; Self::NONCE_SIZE];
        rand::rng().fill_bytes(&mut nonce_bytes);
        Self::seal_with_nonce(key, plain, context, nonce_bytes)
    }

    pub fn seal_with_nonce(
        key: &[u8],
        plain: &[u8],
        context: &str,
        nonce_bytes: [u8; Self::NONCE_SIZE],
    ) -> Result<String, VaultError> {
        if key.len() != 32 {
            return Err(VaultError::InvalidKeyLength);
        }
        let unbound =
            UnboundKey::new(&AES_256_GCM, key).map_err(|_| VaultError::InvalidKeyLength)?;
        let aes = LessSafeKey::new(unbound);

        let mut sealed = vec![0u8; Self::NONCE_SIZE + Self::TAG_SIZE + plain.len()];
        sealed[..Self::NONCE_SIZE].copy_from_slice(&nonce_bytes);
        sealed[Self::NONCE_SIZE + Self::TAG_SIZE..].copy_from_slice(plain);

        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let tag = aes
            .seal_in_place_separate_tag(
                nonce,
                Aad::from(context.as_bytes()),
                &mut sealed[Self::NONCE_SIZE + Self::TAG_SIZE..],
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        sealed[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE].copy_from_slice(tag.as_ref());

        Ok(format!("{}{}", Self::PREFIX, base64url_encode(&sealed)))
    }

    pub fn open(key: &[u8], sealed_text: &str, context: &str) -> Result<Vec<u8>, VaultError> {
        let encoded = sealed_text
            .strip_prefix(Self::PREFIX)
            .ok_or(VaultError::UnknownFormat)?;
        let mut sealed = base64url_decode(encoded).map_err(|_| VaultError::Damaged)?;
        if sealed.len() < Self::NONCE_SIZE + Self::TAG_SIZE {
            return Err(VaultError::TooShort);
        }
        if key.len() != 32 {
            return Err(VaultError::InvalidKeyLength);
        }
        let unbound =
            UnboundKey::new(&AES_256_GCM, key).map_err(|_| VaultError::InvalidKeyLength)?;
        let aes = LessSafeKey::new(unbound);

        let mut nonce_bytes = [0u8; Self::NONCE_SIZE];
        nonce_bytes.copy_from_slice(&sealed[..Self::NONCE_SIZE]);
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);

        let (tag_and_head, ct) = sealed.split_at_mut(Self::NONCE_SIZE + Self::TAG_SIZE);
        let tag = &tag_and_head[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE];

        aes.open_in_place_separate_tag(nonce, Aad::from(context.as_bytes()), tag, ct)
            .map_err(|_| VaultError::AuthenticationFailed)?;

        Ok(ct.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::crypto::hex_decode;

    #[test]
    fn data_key_opens_only_with_right_password_and_account() {
        let keys = AccountKeys::derive("Lena@Example.com ", "correct horse battery");
        let data_key = AccountVault::new_data_key();
        let wrapped = AccountVault::wrap_data_key(&keys, "uid-1", &*data_key).unwrap();
        assert_eq!(
            AccountVault::unwrap_data_key(&keys, "uid-1", &wrapped).unwrap(),
            data_key
        );

        let wrong = AccountKeys::derive("lena@example.com", "wrong password!!");
        assert!(AccountVault::unwrap_data_key(&wrong, "uid-1", &wrapped).is_err());
        assert!(AccountVault::unwrap_data_key(&keys, "uid-2", &wrapped).is_err());
    }

    #[test]
    fn sections_are_sealed_for_their_account_and_name_and_detect_every_tampered_region() {
        let key = AccountVault::new_data_key();
        let plain = b"{\"Name\":\"Lena\"}";
        let sealed_text = AccountVault::seal_section(&key, "uid-1", "profile", plain).unwrap();
        assert!(sealed_text.starts_with("v1."));
        assert!(!sealed_text.contains("Lena"));
        assert_eq!(
            AccountVault::open_section(&key, "uid-1", "profile", &sealed_text).unwrap(),
            plain
        );

        // Wrong section, wrong uid, wrong key
        assert!(AccountVault::open_section(&key, "uid-1", "settings", &sealed_text).is_err());
        assert!(AccountVault::open_section(&key, "uid-2", "profile", &sealed_text).is_err());
        let other_key = AccountVault::new_data_key();
        assert!(AccountVault::open_section(&other_key, "uid-1", "profile", &sealed_text).is_err());

        // Tamper nonce[0], tag[12], ciphertext[28], and last byte
        let bytes = base64url_decode(&sealed_text[AccountVault::PREFIX.len()..]).unwrap();
        for at in [0, 12, 28, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[at] ^= 0x01;
            let tampered = format!("{}{}", AccountVault::PREFIX, base64url_encode(&changed));
            assert_eq!(
                AccountVault::open_section(&key, "uid-1", "profile", &tampered),
                Err(VaultError::AuthenticationFailed)
            );
        }

        // Format / length / damage edge cases
        assert_eq!(
            AccountVault::open(&*key, "v2.abcd", "ctx"),
            Err(VaultError::UnknownFormat)
        );
        assert_eq!(
            AccountVault::open(&*key, "v1.!!!", "ctx"),
            Err(VaultError::Damaged)
        );
        assert_eq!(
            AccountVault::open(&*key, &format!("v1.{}", base64url_encode(&[0u8; 27])), "ctx"),
            Err(VaultError::TooShort)
        );
        assert_eq!(
            AccountVault::seal(&[0u8; 16], b"x", "ctx"),
            Err(VaultError::InvalidKeyLength)
        );
    }

    #[test]
    fn golden_crypto_vector_vault_wrap_and_section_seal() {
        let json_text = include_str!("../../../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
        let root: serde_json::Value = serde_json::from_str(json_text).unwrap();
        let acc = &root["account"];

        let keys = AccountKeys::derive(
            acc["email_raw"].as_str().unwrap(),
            acc["password_nfd"].as_str().unwrap(),
        );
        let uid = acc["uid"].as_str().unwrap();
        let data_key_vec = hex_decode(acc["data_key_hex"].as_str().unwrap()).unwrap();
        let data_key: [u8; 32] = data_key_vec.try_into().unwrap();
        let vault_nonce: [u8; 12] = hex_decode(acc["vault_nonce_hex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let expected_wrapped = acc["wrapped_data_key"].as_str().unwrap();

        let wrapped = AccountVault::seal_with_nonce(
            keys.vault_key(),
            &data_key,
            &format!("vault:{uid}"),
            vault_nonce,
        )
        .unwrap();
        assert_eq!(wrapped, expected_wrapped);
        assert_eq!(
            *AccountVault::unwrap_data_key(&keys, uid, expected_wrapped).unwrap(),
            data_key
        );

        let section = acc["section"].as_str().unwrap();
        let section_nonce: [u8; 12] = hex_decode(acc["section_nonce_hex"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let section_plain = acc["section_plaintext_utf8"].as_str().unwrap().as_bytes();
        let expected_sealed = acc["sealed_section"].as_str().unwrap();

        let sealed = AccountVault::seal_with_nonce(
            &data_key,
            section_plain,
            &format!("data:{uid}/{section}"),
            section_nonce,
        )
        .unwrap();
        assert_eq!(sealed, expected_sealed);
        assert_eq!(
            AccountVault::open_section(&data_key, uid, section, expected_sealed).unwrap(),
            section_plain
        );
    }
}

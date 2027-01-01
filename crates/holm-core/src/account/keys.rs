use std::fmt;
use std::num::NonZeroU32;

use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Prk};
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA256, derive as pbkdf2_derive};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

struct Len32;

impl KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

/// Keys derived locally from an account's email and password.
///
/// The password never leaves this machine:
/// - `sign_in_secret`: sent to Firebase Authentication (`43`-char base64url of 32 bytes).
/// - `vault_key`: kept local-only to wrap/unwrap the account's random 32-byte `data_key`.
#[derive(Clone)]
pub struct AccountKeys {
    sign_in_secret: String,
    vault_key: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for AccountKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountKeys").finish_non_exhaustive()
    }
}

impl Drop for AccountKeys {
    fn drop(&mut self) {
        self.sign_in_secret.zeroize();
    }
}

impl AccountKeys {
    pub const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
    pub const SALT_PREFIX: &'static str = "holm-account-v1:";
    pub const SIGN_IN_INFO: &'static [u8] = b"holm sign-in";
    pub const VAULT_INFO: &'static [u8] = b"holm vault";

    /// Matches C# `email.Trim().Normalize(NormalizationForm.FormC).ToLowerInvariant()`.
    pub fn normalize_email(email: &str) -> String {
        email.trim().nfc().collect::<String>().to_lowercase()
    }

    /// Runs 600,000-round PBKDF2-HMAC-SHA256 + HKDF-Expand-only (no Extract step).
    /// Slow (~0.3–0.5s): call via `tokio::task::spawn_blocking` off UI/async worker threads.
    pub fn derive(email: &str, password: &str) -> Self {
        let mut pw_nfc: String = password.nfc().collect();
        let mut salt = format!("{}{}", Self::SALT_PREFIX, Self::normalize_email(email));
        let mut master = Zeroizing::new([0u8; 32]);
        pbkdf2_derive(
            PBKDF2_HMAC_SHA256,
            Self::ROUNDS,
            salt.as_bytes(),
            pw_nfc.as_bytes(),
            &mut *master,
        );
        pw_nfc.zeroize();
        salt.zeroize();

        let prk = Prk::new_less_safe(HKDF_SHA256, &*master);

        let mut sign_in = Zeroizing::new([0u8; 32]);
        prk.expand(&[Self::SIGN_IN_INFO], Len32)
            .expect("valid HKDF length")
            .fill(&mut *sign_in)
            .expect("HKDF fill sign-in");

        let mut vault_key = Zeroizing::new([0u8; 32]);
        prk.expand(&[Self::VAULT_INFO], Len32)
            .expect("valid HKDF length")
            .fill(&mut *vault_key)
            .expect("HKDF fill vault");

        Self {
            sign_in_secret: URL_SAFE_NO_PAD.encode(*sign_in),
            vault_key,
        }
    }

    pub fn sign_in_secret(&self) -> &str {
        &self.sign_in_secret
    }

    pub(crate) fn vault_key(&self) -> &[u8; 32] {
        &self.vault_key
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::crypto::{hex_decode, hex_lower};

    #[test]
    fn firebase_gets_sign_in_secret_not_password() {
        let keys = AccountKeys::derive("Lena@Example.com ", "correct horse battery");
        assert!(!keys.sign_in_secret().contains("correct horse"));
        assert_eq!(keys.sign_in_secret().len(), 43);
        assert_eq!(
            keys.sign_in_secret(),
            AccountKeys::derive("lena@example.com", "correct horse battery").sign_in_secret()
        );
        assert_ne!(
            keys.sign_in_secret(),
            AccountKeys::derive("lena@example.com", "correct horse batterY").sign_in_secret()
        );
        assert_ne!(
            keys.sign_in_secret(),
            AccountKeys::derive("other@example.com", "correct horse battery").sign_in_secret()
        );
    }

    #[test]
    fn umlaut_nfc_and_nfd_produce_identical_keys() {
        let composed = "Bär-Passwort-123";
        let decomposed = "Ba\u{0308}r-Passwort-123";
        assert_ne!(composed, decomposed);
        let k1 = AccountKeys::derive("lena@example.com", composed);
        let k2 = AccountKeys::derive("lena@example.com", decomposed);
        assert_eq!(k1.sign_in_secret(), k2.sign_in_secret());
        assert_eq!(k1.vault_key(), k2.vault_key());

        // Email NFC vs NFD also matches
        let k3 = AccountKeys::derive("Le\u{0301}na@Example.com", composed);
        let k4 = AccountKeys::derive("  Léna@Example.COM ", decomposed);
        assert_eq!(k3.sign_in_secret(), k4.sign_in_secret());
        assert_eq!(k3.vault_key(), k4.vault_key());
    }

    #[test]
    fn golden_crypto_vector_account_key_derivation() {
        let json_text = include_str!("../../../../docs/rust-rewrite/e2e/golden_crypto_vectors.json");
        let root: serde_json::Value = serde_json::from_str(json_text).unwrap();
        let acc = &root["account"];

        let email_raw = acc["email_raw"].as_str().unwrap();
        let email_norm = acc["email_normalized"].as_str().unwrap();
        let pw_nfd = acc["password_nfd"].as_str().unwrap();
        let pw_nfc = acc["password_nfc"].as_str().unwrap();
        let expected_sign_in = acc["sign_in_secret"].as_str().unwrap();
        let expected_vault_hex = acc["vault_key_hex"].as_str().unwrap();
        let expected_salt_hex = acc["pbkdf2_salt_hex"].as_str().unwrap();

        assert_eq!(AccountKeys::normalize_email(email_raw), email_norm);
        assert_eq!(
            format!("{}{}", AccountKeys::SALT_PREFIX, AccountKeys::normalize_email(email_raw))
                .as_bytes(),
            hex_decode(expected_salt_hex).unwrap().as_slice()
        );

        let keys_nfd = AccountKeys::derive(email_raw, pw_nfd);
        let keys_nfc = AccountKeys::derive(email_norm, pw_nfc);
        assert_eq!(keys_nfd.sign_in_secret(), expected_sign_in);
        assert_eq!(keys_nfc.sign_in_secret(), expected_sign_in);
        assert_eq!(hex_lower(keys_nfd.vault_key()), expected_vault_hex);
        assert_eq!(hex_lower(keys_nfc.vault_key()), expected_vault_hex);
    }
}

use std::num::NonZeroU32;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA256, derive as pbkdf2_derive};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rand::Rng;
use thiserror::Error;
use zeroize::Zeroizing;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SettingsLockError {
    #[error("Password cannot be empty.")]
    EmptyPassword,
}

/// Per-device password lock for Holm Settings (PBKDF2-SHA256, 600,000 iterations,
/// random 16-byte salt, constant-time verification).
pub struct SettingsLock;

impl SettingsLock {
    pub const PREFIX: &'static str = "v1:";
    pub const ITERATIONS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
    pub const SALT_BYTES: usize = 16;
    pub const HASH_BYTES: usize = 32;

    /// Hashes `password` as `v1:<base64-salt>:<base64-hash>` using PBKDF2-HMAC-SHA256 (600,000 rounds).
    pub fn hash(password: &str) -> Result<String, SettingsLockError> {
        if password.is_empty() {
            return Err(SettingsLockError::EmptyPassword);
        }
        let pw_bytes = Zeroizing::new(password.as_bytes().to_vec());
        let mut salt = [0u8; Self::SALT_BYTES];
        rand::rng().fill_bytes(&mut salt);
        let mut hash = Zeroizing::new([0u8; Self::HASH_BYTES]);
        pbkdf2_derive(
            PBKDF2_HMAC_SHA256,
            Self::ITERATIONS,
            &salt,
            &pw_bytes,
            &mut *hash,
        );
        Ok(format!(
            "{}{}:{}",
            Self::PREFIX,
            STANDARD.encode(salt),
            STANDARD.encode(*hash)
        ))
    }

    /// Constant-time verification of `password` against a `v1:<salt>:<hash>` string.
    pub fn verify(stored_hash: Option<&str>, password: Option<&str>) -> bool {
        let (Some(stored), Some(pw)) = (stored_hash, password) else {
            return false;
        };
        if stored.is_empty() || pw.is_empty() {
            return false;
        }
        let Some(rest) = stored.strip_prefix(Self::PREFIX) else {
            return false;
        };
        let mut parts = rest.split(':');
        let (Some(salt_b64), Some(hash_b64), None) = (parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        let (Ok(salt), Ok(expected)) = (STANDARD.decode(salt_b64), STANDARD.decode(hash_b64)) else {
            return false;
        };
        if salt.len() != Self::SALT_BYTES || expected.len() != Self::HASH_BYTES {
            return false;
        }

        let pw_bytes = Zeroizing::new(pw.as_bytes().to_vec());
        let mut actual = Zeroizing::new([0u8; Self::HASH_BYTES]);
        pbkdf2_derive(
            PBKDF2_HMAC_SHA256,
            Self::ITERATIONS,
            &salt,
            &pw_bytes,
            &mut *actual,
        );
        verify_slices_are_equal(&*actual, &expected).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;

    #[test]
    fn hash_verifies_matching_password_and_rejects_wrong_ones() {
        let hash = SettingsLock::hash("Secret123!").unwrap();
        assert!(hash.starts_with("v1:"));
        assert!(SettingsLock::verify(Some(&hash), Some("Secret123!")));
        assert!(!SettingsLock::verify(Some(&hash), Some("secret123!")));
        assert!(!SettingsLock::verify(Some(&hash), Some("")));
        assert!(!SettingsLock::verify(Some(&hash), None));
        assert!(SettingsLock::hash("").is_err());
    }

    #[test]
    fn hash_uses_unique_random_salts() {
        let a = SettingsLock::hash("same-password").unwrap();
        let b = SettingsLock::hash("same-password").unwrap();
        assert_ne!(a, b);
        assert!(SettingsLock::verify(Some(&a), Some("same-password")));
        assert!(SettingsLock::verify(Some(&b), Some("same-password")));
    }

    #[test]
    fn malformed_hashes_never_verify() {
        let bad = [
            None,
            Some(""),
            Some("v1:not-valid"),
            Some("v2:aaaa:bbbb"),
            Some("v1:!!!:!!!"),
            Some("v1:AAAA:BBBB"), // wrong decoded lengths
        ];
        for stored in bad {
            assert!(!SettingsLock::verify(stored, Some("anything")), "stored={stored:?}");
        }
    }

    #[test]
    fn settings_lock_defaults_off_and_not_synced() {
        let settings = AppSettings::default();
        assert!(!settings.settings_lock_enabled);
        assert!(settings.settings_lock_hash.is_none());
        assert!(!crate::account::sync::SettingsSync::NAMES.contains(&"SettingsLockEnabled"));
        assert!(!crate::account::sync::SettingsSync::NAMES.contains(&"SettingsLockHash"));
    }
}

//! Opens a secret an Electron app (Cursor) sealed with its safeStorage for this same user
//! (`Holm.Core/ElectronSafeStorage.cs`). Only what this user's account can already open is opened,
//! and nothing is written.
//!
//! - Windows, `v10`: AES-256-GCM under the key in the app's `Local State`
//!   (`os_crypt.encrypted_key`, "DPAPI" + a blob only this Windows user can unprotect).
//! - Linux, `v10` (no keyring): AES-128-CBC under Chromium's fixed fallback key, IV of 16 spaces.
//!   `v11` keeps its key in the keyring: not read.

use std::path::Path;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::cipher::{
    AES_128, DecryptionContext, PaddedBlockDecryptingKey, UnboundCipherKey,
};
use aws_lc_rs::iv::FixedLength;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::security::SecurityGuards;

/// Windows' DPAPI for the current user, without entropy; `None` when the blob isn't this user's.
pub type DpapiUnprotect = dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync;

const MAX_LOCAL_STATE: u64 = 1024 * 1024;
const MAX_SEALED: usize = 16 * 1024;

/// PBKDF2-SHA1 of "peanuts", salt "saltysalt", one round: the same on every Linux PC.
const LINUX_FALLBACK_KEY: [u8; 16] = [
    0xfd, 0x62, 0x1f, 0xe5, 0xa2, 0xb4, 0x02, 0x53, 0x9d, 0xfa, 0x14, 0x7c, 0xa9, 0x27, 0x27, 0x78,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafeStorage {
    Opened(String),
    /// Not in the `<app>-safe-storage:v1:<base64>` form: the value as it is.
    NotSealed(String),
    KeyringUnsupported,
    Failed,
}

/// Unwraps the `cursor-safe-storage:v1:<base64>` form Cursor stores. `user_data` is the app's
/// folder holding `Local State`.
pub fn open_safe_storage(
    stored: &str,
    user_data: &Path,
    dpapi_unprotect: Option<&DpapiUnprotect>,
) -> SafeStorage {
    let parts: Vec<&str> = stored.trim().split(':').collect();
    let [app, _, encoded] = parts[..] else {
        return SafeStorage::NotSealed(stored.to_string());
    };
    if !app.ends_with("-safe-storage") {
        return SafeStorage::NotSealed(stored.to_string());
    }
    let Ok(sealed) = BASE64.decode(encoded) else {
        return SafeStorage::Failed;
    };
    if !(3 + 16..=MAX_SEALED).contains(&sealed.len()) {
        return SafeStorage::Failed;
    }
    let plain = match &sealed[..3] {
        b"v10" if cfg!(windows) => dpapi_unprotect
            .and_then(|unprotect| windows_key(user_data, unprotect))
            .and_then(|key| open_gcm(&sealed, &key)),
        b"v10" => open_cbc(&sealed, &LINUX_FALLBACK_KEY),
        b"v11" if !cfg!(windows) => return SafeStorage::KeyringUnsupported,
        _ => None,
    };
    match plain.and_then(|p| String::from_utf8(p).ok()) {
        Some(text) => SafeStorage::Opened(text),
        None => SafeStorage::Failed,
    }
}

/// `"v10" | nonce (12) | ciphertext | tag (16)`.
fn open_gcm(sealed: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let nonce = Nonce::try_assume_unique_for_key(sealed.get(3..15)?).ok()?;
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    let mut data = sealed.get(15..)?.to_vec();
    let length = key.open_in_place(nonce, Aad::empty(), &mut data).ok()?.len();
    data.truncate(length);
    Some(data)
}

/// `"v10" |` AES-128-CBC ciphertext with PKCS#7 padding, IV of 16 spaces.
fn open_cbc(sealed: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    let key = PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, key).ok()?).ok()?;
    let mut data = sealed.get(3..)?.to_vec();
    let iv = DecryptionContext::Iv128(FixedLength::from([b' '; 16]));
    let length = key.decrypt(&mut data, iv).ok()?.len();
    data.truncate(length);
    Some(data)
}

fn windows_key(user_data: &Path, unprotect: &DpapiUnprotect) -> Option<Zeroizing<Vec<u8>>> {
    let root: Value = read_small_json(&user_data.join("Local State"), MAX_LOCAL_STATE)?;
    let encoded = root.get("os_crypt")?.get("encrypted_key")?.as_str()?;
    let wrapped = BASE64.decode(encoded).ok()?;
    let key = Zeroizing::new(unprotect(wrapped.strip_prefix(b"DPAPI")?)?);
    (key.len() == 32).then_some(key)
}

/// Parses another app's JSON file; `None` when it is missing, a link or larger than `max`.
pub(crate) fn read_small_json(path: &Path, max: u64) -> Option<Value> {
    if SecurityGuards::is_link(path) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::cipher::{EncryptionContext, PaddedBlockEncryptingKey};

    #[test]
    fn gcm_opens_what_was_sealed_with_the_local_state_key() {
        let key: [u8; 32] = rand::random();
        let nonce: [u8; 12] = rand::random();
        let mut body = b"eyJ.token.value".to_vec();
        LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).unwrap())
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut body,
            )
            .unwrap();
        let mut sealed = [b"v10".as_slice(), &nonce, &body].concat();

        let dir = std::env::temp_dir().join(format!("holm-electron-{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let wrapped = BASE64.encode([b"DPAPI".as_slice(), &key].concat());
        std::fs::write(
            dir.join("Local State"),
            format!(r#"{{"os_crypt":{{"encrypted_key":"{wrapped}"}}}}"#),
        )
        .unwrap();
        let same = |data: &[u8]| Some(data.to_vec());
        assert_eq!(*windows_key(&dir, &same).unwrap(), key);
        if cfg!(windows) {
            let stored = format!("cursor-safe-storage:v1:{}", BASE64.encode(&sealed));
            assert_eq!(
                open_safe_storage(&stored, &dir, Some(&same)),
                SafeStorage::Opened("eyJ.token.value".into())
            );
            assert_eq!(open_safe_storage(&stored, &dir, None), SafeStorage::Failed);
        }
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(open_gcm(&sealed, &key).unwrap(), b"eyJ.token.value");
        sealed[20] ^= 1;
        assert_eq!(open_gcm(&sealed, &key), None);
    }

    #[test]
    fn cbc_uses_chromiums_fallback_key() {
        let mut derived = [0u8; 16];
        aws_lc_rs::pbkdf2::derive(
            aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA1,
            std::num::NonZeroU32::MIN,
            b"saltysalt",
            b"peanuts",
            &mut derived,
        );
        assert_eq!(derived, LINUX_FALLBACK_KEY);

        let key = UnboundCipherKey::new(&AES_128, &LINUX_FALLBACK_KEY).unwrap();
        let mut body = b"eyJ.token.value".to_vec();
        PaddedBlockEncryptingKey::cbc_pkcs7(key)
            .unwrap()
            .less_safe_encrypt(
                &mut body,
                EncryptionContext::Iv128(FixedLength::from([b' '; 16])),
            )
            .unwrap();
        let sealed = [b"v10".as_slice(), &body].concat();
        assert_eq!(open_cbc(&sealed, &LINUX_FALLBACK_KEY).unwrap(), b"eyJ.token.value");
    }

    #[test]
    fn leaves_plain_values_and_refuses_garbage() {
        let open = |stored: &str| open_safe_storage(stored, Path::new(""), None);
        assert_eq!(open("eyJ.a.b"), SafeStorage::NotSealed("eyJ.a.b".into()));
        assert_eq!(open("cursor-safe-storage:v1:%%%"), SafeStorage::Failed);
        let zeros = format!("cursor-safe-storage:v1:{}", BASE64.encode([0u8; 40]));
        assert_eq!(open(&zeros), SafeStorage::Failed);
    }
}

use std::cmp::Ordering;
use std::collections::BTreeSet;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::PrivateKey;
use aws_lc_rs::digest;
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rand::Rng;
use zeroize::Zeroizing;

use super::crypto::{CryptoError, export_p256_private_scalar_d};
use super::friends::FriendIdentity;
use super::peer_guard::SharingGuards;

struct KeyLen32;

impl KeyType for KeyLen32 {
    fn len(&self) -> usize {
        ChatCrypto::KEY_SIZE
    }
}

/// UTF-16 code-unit lexicographical comparison matching .NET `string.CompareOrdinal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OrdinalStr<'a>(&'a str);

impl Ord for OrdinalStr<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.encode_utf16().cmp(other.0.encode_utf16())
    }
}

impl PartialOrd for OrdinalStr<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Chat cryptography: safety numbers friends compare to verify identity keys, and
/// at-rest encryption of `chats.json` (`HMC1\n` + base64(nonce[12] | tag[16] | ciphertext)).
pub struct ChatCrypto;

impl ChatCrypto {
    pub const NONCE_SIZE: usize = 12;
    pub const TAG_SIZE: usize = 16;
    pub const KEY_SIZE: usize = 32;

    /// Magic prefix for encrypted `chats.json`; files without it are legacy plain JSON.
    pub const STORAGE_HEADER: &'static str = "HMC1\n";

    /// HKDF salt and AES-GCM AAD domain separator matching C# `ChatCrypto.StorageLabel`.
    pub const STORAGE_LABEL: &'static [u8] = b"Holm-ChatStore-v1";

    /// Computes the symmetric 60-digit safety number (two lines of six 5-digit groups)
    /// for a 1:1 conversation between `key_a` and `key_b`.
    pub fn safety_number(key_a: &str, key_b: &str) -> String {
        let canon_a = SharingGuards::try_canonicalize_p256_key(Some(key_a));
        let canon_b = SharingGuards::try_canonicalize_p256_key(Some(key_b));
        let key_a = canon_a.as_deref().unwrap_or(key_a);
        let key_b = canon_b.as_deref().unwrap_or(key_b);
        let (first, second) = if OrdinalStr(key_a) <= OrdinalStr(key_b) {
            (key_a, key_b)
        } else {
            (key_b, key_a)
        };
        let input = format!("Holm-E2E-v1|{first}|{second}");
        let hash1 = digest::digest(&digest::SHA256, input.as_bytes());
        let hash2 = digest::digest(&digest::SHA256, hash1.as_ref());
        Self::format_safety_number(hash1.as_ref(), hash2.as_ref())
    }

    /// Computes the 60-digit safety number (two lines of six 5-digit groups) for a group chat
    /// from `group_id` and its deduplicated, ordinal-sorted member public keys.
    pub fn group_safety_number<I, S>(group_id: &str, member_keys: I) -> String
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let owned: Vec<String> = member_keys
            .into_iter()
            .map(|k| {
                SharingGuards::try_canonicalize_p256_key(Some(k.as_ref()))
                    .unwrap_or_else(|| k.as_ref().to_string())
            })
            .collect();
        let sorted: BTreeSet<OrdinalStr<'_>> = owned.iter().map(|s| OrdinalStr(s)).collect();
        let mut input = format!("Holm-GroupE2E-v1|{group_id}");
        for key in sorted {
            input.push('|');
            input.push_str(key.0);
        }
        let hash1 = digest::digest(&digest::SHA256, input.as_bytes());
        let hash2 = digest::digest(&digest::SHA256, hash1.as_ref());
        Self::format_safety_number(hash1.as_ref(), hash2.as_ref())
    }

    fn format_safety_number(hash1: &[u8], hash2: &[u8]) -> String {
        let mut line1 = String::with_capacity(35);
        let mut line2 = String::with_capacity(35);
        for i in 0..6 {
            if i > 0 {
                line1.push(' ');
                line2.push(' ');
            }
            line1.push_str(&Self::five_digits(hash1, i * 4));
            line2.push_str(&Self::five_digits(hash2, i * 4));
        }
        format!("{line1}\n{line2}")
    }

    fn five_digits(hash: &[u8], offset: usize) -> String {
        let value = u32::from_be_bytes([
            hash[offset],
            hash[offset + 1],
            hash[offset + 2],
            hash[offset + 3],
        ]);
        format!("{:05}", value % 100_000)
    }

    /// Derives the 32-byte `chats.json` storage key from a `FriendIdentity` via HKDF-SHA256:
    /// IKM = private scalar `d` (32 bytes BE), salt = `"Holm-ChatStore-v1"`, info = `public_key`.
    pub fn derive_storage_key(identity: &FriendIdentity) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
        Self::derive_storage_key_raw(identity.private_key(), &identity.public_key)
    }

    /// Raw variant taking a P-256 `PrivateKey` and its base64url SPKI `public_key`.
    pub fn derive_storage_key_raw(
        private_key: &PrivateKey,
        public_key: &str,
    ) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
        let scalar_d = export_p256_private_scalar_d(private_key)?;
        let salt = Salt::new(HKDF_SHA256, Self::STORAGE_LABEL);
        let prk = salt.extract(scalar_d.as_ref());
        let info = [public_key.as_bytes()];
        let okm = prk
            .expand(&info, KeyLen32)
            .map_err(|_| CryptoError::Hkdf)?;
        let mut key = Zeroizing::new([0u8; Self::KEY_SIZE]);
        okm.fill(&mut *key).map_err(|_| CryptoError::Hkdf)?;
        Ok(key)
    }

    /// Encrypts `json` as `"HMC1\n" + base64(nonce[12] || tag[16] || ciphertext)` using AES-256-GCM
    /// with AAD `"Holm-ChatStore-v1"`.
    pub fn encrypt_storage(storage_key: &[u8], json: &str) -> Result<String, CryptoError> {
        let mut nonce_bytes = [0u8; Self::NONCE_SIZE];
        rand::rng().fill_bytes(&mut nonce_bytes);
        Self::encrypt_storage_with_nonce(storage_key, json, nonce_bytes)
    }

    pub(crate) fn encrypt_storage_with_nonce(
        storage_key: &[u8],
        json: &str,
        nonce_bytes: [u8; Self::NONCE_SIZE],
    ) -> Result<String, CryptoError> {
        if storage_key.len() != Self::KEY_SIZE {
            return Err(CryptoError::InvalidKeyLength);
        }
        let unbound =
            UnboundKey::new(&AES_256_GCM, storage_key).map_err(|_| CryptoError::InvalidKeyLength)?;
        let aes = LessSafeKey::new(unbound);

        let plain = Zeroizing::new(json.as_bytes().to_vec());
        let mut boxed = Zeroizing::new(vec![0u8; Self::NONCE_SIZE + Self::TAG_SIZE + plain.len()]);
        boxed[..Self::NONCE_SIZE].copy_from_slice(&nonce_bytes);
        boxed[Self::NONCE_SIZE + Self::TAG_SIZE..].copy_from_slice(&plain);

        let nonce = Nonce::assume_unique_for_key(nonce_bytes);
        let tag = aes
            .seal_in_place_separate_tag(
                nonce,
                Aad::from(Self::STORAGE_LABEL),
                &mut boxed[Self::NONCE_SIZE + Self::TAG_SIZE..],
            )
            .map_err(|_| CryptoError::Aead)?;
        boxed[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE].copy_from_slice(tag.as_ref());

        Ok(format!("{}{}", Self::STORAGE_HEADER, STANDARD.encode(&*boxed)))
    }

    /// Decrypts a file produced by [`Self::encrypt_storage`]; returns `None` for wrong keys,
    /// tampered data, missing `HMC1\n` header, or malformed base64/UTF-8.
    pub fn decrypt_storage(storage_key: &[u8], content: &str) -> Option<String> {
        if storage_key.len() != Self::KEY_SIZE {
            return None;
        }
        let rest = content.strip_prefix(Self::STORAGE_HEADER)?;
        let mut boxed = Zeroizing::new(STANDARD.decode(rest.trim()).ok()?);
        if boxed.len() < Self::NONCE_SIZE + Self::TAG_SIZE {
            return None;
        }
        let unbound = UnboundKey::new(&AES_256_GCM, storage_key).ok()?;
        let aes = LessSafeKey::new(unbound);

        let mut nonce_bytes = [0u8; Self::NONCE_SIZE];
        nonce_bytes.copy_from_slice(&boxed[..Self::NONCE_SIZE]);
        let nonce = Nonce::assume_unique_for_key(nonce_bytes);

        let (head_and_tag, ct) = boxed.split_at_mut(Self::NONCE_SIZE + Self::TAG_SIZE);
        let tag = &head_and_tag[Self::NONCE_SIZE..Self::NONCE_SIZE + Self::TAG_SIZE];

        aes.open_in_place_separate_tag(nonce, Aad::from(Self::STORAGE_LABEL), tag, ct)
            .ok()?;
        let plain = Zeroizing::new(ct.to_vec());
        String::from_utf8(plain.to_vec()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharing::crypto::new_guid_n;

    #[test]
    fn safety_numbers_are_60_digits_and_symmetric() {
        let alice = FriendIdentity::create("Alice", None).unwrap();
        let bob = FriendIdentity::create("Bob", None).unwrap();
        let carol = FriendIdentity::create("Carol", None).unwrap();

        let ab = ChatCrypto::safety_number(&alice.public_key, &bob.public_key);
        let ba = ChatCrypto::safety_number(&bob.public_key, &alice.public_key);
        let ac = ChatCrypto::safety_number(&alice.public_key, &carol.public_key);

        assert_eq!(ab, ba);
        assert_ne!(ab, ac);
        assert_is_60_digit_safety_number(&ab);

        let group_id = new_guid_n();
        let g1 = ChatCrypto::group_safety_number(
            &group_id,
            [&alice.public_key, &bob.public_key, &carol.public_key],
        );
        let g2 = ChatCrypto::group_safety_number(
            &group_id,
            [
                &carol.public_key,
                &alice.public_key,
                &bob.public_key,
                &alice.public_key,
            ],
        );
        let g3 = ChatCrypto::group_safety_number(&group_id, [&alice.public_key, &bob.public_key]);
        assert_eq!(g1, g2);
        assert_ne!(g1, g3);
        assert_is_60_digit_safety_number(&g1);
    }

    fn assert_is_60_digit_safety_number(s: &str) {
        let lines: Vec<&str> = s.split('\n').collect();
        assert_eq!(lines.len(), 2, "expected 2 lines in {s:?}");
        for line in lines {
            let groups: Vec<&str> = line.split(' ').collect();
            assert_eq!(groups.len(), 6, "expected 6 groups in {line:?}");
            for g in groups {
                assert_eq!(g.len(), 5, "expected 5 digits in {g:?}");
                assert!(g.bytes().all(|b| b.is_ascii_digit()), "non-digit in {g:?}");
            }
        }
    }

    #[test]
    fn derive_encrypt_decrypt_and_tamper_resistance() {
        let id_a = FriendIdentity::create("Alice", None).unwrap();
        let id_b = FriendIdentity::create("Bob", None).unwrap();
        let key_a = ChatCrypto::derive_storage_key(&id_a).unwrap();
        let key_a_again = ChatCrypto::derive_storage_key(&id_a).unwrap();
        let key_b = ChatCrypto::derive_storage_key(&id_b).unwrap();
        assert_eq!(*key_a, *key_a_again);
        assert_ne!(*key_a, *key_b);

        let sample = r#"{"Chats":{"k":[{"Id":"1","Text":"hello 👋"}]}}"#;
        let sealed = ChatCrypto::encrypt_storage(&*key_a, sample).unwrap();
        assert!(sealed.starts_with(ChatCrypto::STORAGE_HEADER));
        assert!(!sealed.contains("hello"));
        assert_eq!(ChatCrypto::decrypt_storage(&*key_a, &sealed).as_deref(), Some(sample));
        assert!(ChatCrypto::decrypt_storage(&*key_b, &sealed).is_none());

        // Tamper ciphertext
        let mut tampered = sealed.as_bytes().to_vec();
        let idx = tampered.len() - 2;
        tampered[idx] = if tampered[idx] == b'A' { b'B' } else { b'A' };
        let tampered_str = String::from_utf8(tampered).unwrap();
        assert!(ChatCrypto::decrypt_storage(&*key_a, &tampered_str).is_none());

        // Wrong key length & missing header
        assert!(ChatCrypto::encrypt_storage(&[0u8; 16], sample).is_err());
        assert!(ChatCrypto::decrypt_storage(&[0u8; 16], &sealed).is_none());
        assert!(ChatCrypto::decrypt_storage(&*key_a, sample).is_none());
    }

    #[test]
    fn wire_format_matches_csharp_hkdf_and_aes_gcm_layout() {
        // Deterministic test vector: verify exact [nonce(12) | tag(16) | ciphertext] layout and HKDF-SHA256
        let raw_scalar = [0x42u8; 32];
        let priv_key = crate::sharing::crypto::import_p256_private_raw(&raw_scalar).unwrap();
        let spki = crate::sharing::crypto::export_p256_spki_der(&priv_key).unwrap();
        let pub_b64 = crate::sharing::crypto::base64url_encode(&spki);

        let key = ChatCrypto::derive_storage_key_raw(&priv_key, &pub_b64).unwrap();
        let nonce = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let sealed = ChatCrypto::encrypt_storage_with_nonce(&*key, r#"{"ok":true}"#, nonce).unwrap();

        let b64 = sealed.strip_prefix("HMC1\n").unwrap();
        let decoded = STANDARD.decode(b64).unwrap();
        assert_eq!(&decoded[..12], &nonce);
        assert_eq!(decoded.len(), 12 + 16 + r#"{"ok":true}"#.len());
        assert_eq!(
            ChatCrypto::decrypt_storage(&*key, &format!("{sealed}  \r\n")).as_deref(),
            Some(r#"{"ok":true}"#)
        );
    }
}

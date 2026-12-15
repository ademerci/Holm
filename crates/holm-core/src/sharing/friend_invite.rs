use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Prk};
use aws_lc_rs::pbkdf2::{PBKDF2_HMAC_SHA256, derive as pbkdf2_derive};
use rand::Rng;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::settings::Friend;

use super::SharingError;
use super::crypto::{base64url_decode, base64url_encode, hex_lower};
use super::friends::{FriendIdentity, InboxEndpoints};

struct DynLen(usize);

impl KeyType for DynLen {
    fn len(&self) -> usize {
        self.0
    }
}

static STRETCHED_CACHE: LazyLock<Mutex<HashMap<String, [u8; 32]>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Card {
    c: Option<String>,
    e: i64,
}

/// Short invite codes (`HOLM-XXXX-XXXX-XXXX-XXXX`), 600k PBKDF2 + HKDF-Expand + `hinv1 ` AES-GCM.
pub struct FriendInvite;

impl FriendInvite {
    pub const ALPHABET: &'static [u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    pub const LENGTH: usize = 16;
    pub const KDF_ITERATIONS: u32 = 600_000;
    pub const LIFETIME: Duration = Duration::from_secs(12 * 3600);
    pub const PREFIX: &'static str = "hinv1 ";
    pub const SALT: &'static [u8] = b"Holm friend invite v2";

    pub fn new_code() -> String {
        let mut raw = [0u8; Self::LENGTH];
        rand::rng().fill_bytes(&mut raw);
        let mut chars = String::with_capacity(Self::LENGTH);
        for b in raw {
            chars.push(Self::ALPHABET[(b & 31) as usize] as char);
        }
        Self::format(&chars).expect("16 valid chars")
    }

    pub fn format(chars: &str) -> Result<String, SharingError> {
        if chars.len() != Self::LENGTH || !chars.is_ascii() {
            return Err(SharingError::InvalidInput(
                "Invite code must be 16 ASCII characters".into(),
            ));
        }
        Ok(format!(
            "HOLM-{}-{}-{}-{}",
            &chars[..4],
            &chars[4..8],
            &chars[8..12],
            &chars[12..]
        ))
    }

    pub fn find(text: Option<&str>) -> Option<String> {
        let text = text?;
        if text.trim().is_empty() || text.encode_utf16().count() > 10_000 {
            return None;
        }
        let raw = if let Some(matched) = scan_in_text(text) {
            matched
        } else {
            let mut stripped: String = text
                .trim()
                .chars()
                .filter(|&c| c != '-' && c != ' ')
                .collect();
            if stripped.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("HOLM")) {
                stripped = stripped[4..].to_string();
            }
            if stripped.len() != Self::LENGTH || !stripped.is_ascii() {
                return None;
            }
            stripped
        };
        normalize_crockford(&raw)
    }

    pub fn find_in_message(text: Option<&str>) -> Option<String> {
        let text = text?;
        if text.encode_utf16().count() > 10_000 {
            return None;
        }
        let raw = scan_in_text(text)?;
        normalize_crockford(&raw)
    }

    pub fn stretch(code: &str) -> [u8; 32] {
        {
            let cache = STRETCHED_CACHE.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(&prk) = cache.get(code) {
                return prk;
            }
        }
        let mut out = [0u8; 32];
        pbkdf2_derive(
            PBKDF2_HMAC_SHA256,
            NonZeroU32::new(Self::KDF_ITERATIONS).unwrap(),
            Self::SALT,
            code.as_bytes(),
            &mut out,
        );
        let mut cache = STRETCHED_CACHE.lock().unwrap_or_else(|p| p.into_inner());
        if cache.len() >= 32 {
            Self::clear_locked(&mut cache);
        }
        cache.insert(code.to_string(), out);
        out
    }

    /// Zeroes and removes cached stretched invite keys from memory.
    pub fn clear_cache() {
        Self::clear_locked(&mut STRETCHED_CACHE.lock().unwrap_or_else(|p| p.into_inner()));
    }

    fn clear_locked(cache: &mut HashMap<String, [u8; 32]>) {
        for (_, mut stretched) in cache.drain() {
            stretched.zeroize();
        }
    }

    /// HKDF-Expand-only using the stretched PRK (`Prk::new_less_safe`, NO extract step).
    pub fn derive(code: &str, purpose: &[u8], len: usize) -> Vec<u8> {
        let stretched = Self::stretch(code);
        let prk = Prk::new_less_safe(HKDF_SHA256, &stretched);
        let info = [purpose];
        let okm = prk
            .expand(&info, DynLen(len))
            .expect("valid HKDF expand length");
        let mut out = vec![0u8; len];
        okm.fill(&mut out).expect("HKDF fill");
        out
    }

    pub fn topic(code: &str) -> String {
        const LOWER: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
        let derived = Self::derive(code, b"topic", 20);
        let mut s = String::from("holm-inv-");
        for b in derived {
            s.push(LOWER[(b & 31) as usize] as char);
        }
        s
    }

    pub fn proof(code: &str) -> String {
        let derived = Self::derive(code, b"proof", 16);
        hex_lower(&derived)
    }

    pub fn is_proof(text: Option<&str>) -> bool {
        let Some(s) = text else {
            return false;
        };
        s.len() == 32
            && s.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }

    pub fn seal(code: &str, friend_code: &str, expires: i64) -> Result<String, SharingError> {
        let mut nonce = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce);
        Self::seal_with_nonce(code, friend_code, expires, nonce)
    }

    pub fn seal_with_nonce(
        code: &str,
        friend_code: &str,
        expires: i64,
        nonce: [u8; 12],
    ) -> Result<String, SharingError> {
        let mut buf = Zeroizing::new(serde_json::to_vec(&Card {
            c: Some(friend_code.to_string()),
            e: expires,
        })?);
        let key_bytes = Zeroizing::new(Self::derive(code, b"key", 32));
        let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
            .map_err(|_| SharingError::InvalidInput("invalid invite key".into()))?;
        let aes = LessSafeKey::new(unbound);

        let topic = Self::topic(code);
        let tag = aes
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(topic.as_bytes()),
                buf.as_mut_slice(),
            )
            .map_err(|_| SharingError::InvalidInput("seal failed".into()))?;

        let mut sealed = Vec::with_capacity(12 + 16 + buf.len());
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(tag.as_ref());
        sealed.extend_from_slice(&buf);
        Ok(format!("{}{}", Self::PREFIX, base64url_encode(&sealed)))
    }

    pub fn open(
        code: &str,
        text: Option<&str>,
        now: i64,
        endpoints: &InboxEndpoints,
        allow_loopback: bool,
    ) -> Option<Friend> {
        let text = text?;
        if !text.starts_with(Self::PREFIX) || text.encode_utf16().count() > 4096 {
            return None;
        }
        let sealed = base64url_decode(&text[Self::PREFIX.len()..]).ok()?;
        if sealed.len() < 12 + 16 + 2 {
            return None;
        }
        let nonce_arr: [u8; 12] = sealed[..12].try_into().ok()?;
        let tag_slice = &sealed[12..28];
        let mut ct = Zeroizing::new(sealed[28..].to_vec());

        let key_bytes = Zeroizing::new(Self::derive(code, b"key", 32));
        let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes).ok()?;
        let aes = LessSafeKey::new(unbound);
        let topic = Self::topic(code);

        let plain = aes
            .open_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce_arr),
                Aad::from(topic.as_bytes()),
                tag_slice,
                &mut ct,
            )
            .ok()?;

        let card: Card = serde_json::from_slice(plain).ok()?;
        let max_expires = now
            .saturating_add(Self::LIFETIME.as_secs() as i64)
            .saturating_add(300);
        if card.e < now || card.e > max_expires {
            return None;
        }
        FriendIdentity::parse_friend_code_in(card.c.as_deref(), endpoints, allow_loopback)
    }
}

fn scan_in_text(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    // Minimum match: "HOLM" + 16 alnum = 20 bytes
    if bytes.len() < 20 {
        return None;
    }
    for i in 0..=bytes.len() - 20 {
        if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        if !bytes[i..i + 4].eq_ignore_ascii_case(b"HOLM") {
            continue;
        }
        let mut pos = i + 4;
        let mut raw = String::with_capacity(16);
        let mut matched = true;
        for _group in 0..4 {
            if pos < bytes.len() && (bytes[pos] == b'-' || bytes[pos].is_ascii_whitespace()) {
                pos += 1;
            }
            if pos + 4 > bytes.len() {
                matched = false;
                break;
            }
            let chunk = &bytes[pos..pos + 4];
            if !chunk.iter().all(u8::is_ascii_alphanumeric) {
                matched = false;
                break;
            }
            raw.push_str(std::str::from_utf8(chunk).ok()?);
            pos += 4;
        }
        if matched && (pos == bytes.len() || !bytes[pos].is_ascii_alphanumeric()) {
            return Some(raw);
        }
    }
    None
}

fn normalize_crockford(raw: &str) -> Option<String> {
    if raw.len() != FriendInvite::LENGTH || !raw.is_ascii() {
        return None;
    }
    let mut out = String::with_capacity(FriendInvite::LENGTH);
    for ch in raw.bytes() {
        let up = ch.to_ascii_uppercase();
        let mapped = match up {
            b'O' => b'0',
            b'I' | b'L' => b'1',
            other => other,
        };
        if !FriendInvite::ALPHABET.contains(&mapped) {
            return None;
        }
        out.push(mapped as char);
    }
    FriendInvite::format(&out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_code_200x_format_and_find_rules() {
        for _ in 0..200 {
            let code = FriendInvite::new_code();
            assert_eq!(code.len(), 24);
            assert!(code.starts_with("HOLM-"));
            assert_eq!(FriendInvite::find(Some(&code)).as_deref(), Some(code.as_str()));
            assert_eq!(
                FriendInvite::find_in_message(Some(&format!("Join me: {code}!"))).as_deref(),
                Some(code.as_str())
            );
        }

        // Multi-byte input must not panic
        for text in ["JOSÉ", "JOSÉ123456789012", "日本語のテキスト", "HOLé", "é"] {
            assert!(FriendInvite::find(Some(text)).is_none());
            assert!(FriendInvite::find_in_message(Some(text)).is_none());
        }

        // Retired 10-char code & plain 16-char in find_in_message rejected
        assert!(FriendInvite::find(Some("HOLM-12345-67890")).is_none());
        assert!(FriendInvite::find_in_message(Some("7KQ2X9XF4M8P2RTV")).is_none());
        assert_eq!(
            FriendInvite::find(Some("7kq2 x9xf 4m8p 2rtv")).as_deref(),
            Some("HOLM-7KQ2-X9XF-4M8P-2RTV")
        );

        // 'U' is not in Crockford Base32
        assert!(FriendInvite::find(Some("HOLM-7KQU-X9XF-4M8P-2RTV")).is_none());
        // >10,000 char DoS guard
        let big = format!("{} HOLM-7KQ2-X9XF-4M8P-2RTV", "a".repeat(10_000));
        assert!(FriendInvite::find(Some(&big)).is_none());
    }

    #[test]
    fn friend_invite_rejects_far_future_expiry() {
        let endpoints = InboxEndpoints::default();
        let alice = FriendIdentity::create("Alice", Some(&endpoints.relay_server)).unwrap();
        let code = FriendInvite::new_code();
        let now = 1_800_000_000i64;
        // Far future expiry (1 year ahead) must be rejected.
        let sealed = FriendInvite::seal(&code, &alice.friend_code(), now + 365 * 86400).unwrap();
        assert!(FriendInvite::open(&code, Some(&sealed), now, &endpoints, false).is_none());

        // Normal expiry within the lifetime succeeds.
        let lifetime = FriendInvite::LIFETIME.as_secs() as i64;
        let valid = FriendInvite::seal(&code, &alice.friend_code(), now + lifetime).unwrap();
        assert!(FriendInvite::open(&code, Some(&valid), now, &endpoints, false).is_some());
        // Five minutes of clock skew are allowed, one second more is not.
        let edge = FriendInvite::seal(&code, &alice.friend_code(), now + lifetime + 300).unwrap();
        assert!(FriendInvite::open(&code, Some(&edge), now, &endpoints, false).is_some());
        let over = FriendInvite::seal(&code, &alice.friend_code(), now + lifetime + 301).unwrap();
        assert!(FriendInvite::open(&code, Some(&over), now, &endpoints, false).is_none());
        FriendInvite::clear_cache();
    }

    #[test]
    fn invite_seal_open_and_tamper_expiry_wrong_code() {
        let endpoints = InboxEndpoints::default();
        let id = FriendIdentity::create("Alice", Some(&endpoints.relay_server)).unwrap();
        let code = "HOLM-7KQ2-X9XF-4M8P-2RTV";
        let sealed = FriendInvite::seal(code, &id.friend_code(), 2000).unwrap();

        let opened = FriendInvite::open(code, Some(&sealed), 1500, &endpoints, false).unwrap();
        assert_eq!(opened.name, "Alice");
        assert_eq!(opened.key, id.public_key);

        // Expired
        assert!(FriendInvite::open(code, Some(&sealed), 2001, &endpoints, false).is_none());
        // Wrong code
        assert!(
            FriendInvite::open("HOLM-7KQ2-X9XF-4M8P-2RTW", Some(&sealed), 1500, &endpoints, false)
                .is_none()
        );
        // Tampered
        let mut tampered = sealed.clone();
        let last = if tampered.ends_with('A') { 'B' } else { 'A' };
        tampered.pop();
        tampered.push(last);
        assert!(FriendInvite::open(code, Some(&tampered), 1500, &endpoints, false).is_none());
    }

    #[test]
    fn golden_pbkdf2_hkdf_expand_and_hinv1_vectors() {
        let code = "HOLM-7KQ2-X9XF-4M8P-2RTV";
        assert_eq!(
            super::super::crypto::hex_lower(&FriendInvite::stretch(code)),
            "6f5855264c7c7c2c63821084542d29051db9652a707af0173e654edc768712b7"
        );
        assert_eq!(FriendInvite::topic(code), "holm-inv-ocw7qdbnubmygcgub5yz");
        assert_eq!(FriendInvite::proof(code), "f76853d5ebfc73e2f0e2d40f5a585778");
        assert_eq!(
            super::super::crypto::hex_lower(&FriendInvite::derive(code, b"key", 32)),
            "a3c04ee41c1b3be556d6bea14bdd7dddd011a69634c77e3eb460daca53d8445b"
        );

        let endpoints = InboxEndpoints::default();
        let id = FriendIdentity::create("Alice", Some(&endpoints.relay_server)).unwrap();
        let nonce = [0x42u8; 12];
        let sealed = FriendInvite::seal_with_nonce(code, &id.friend_code(), 2000, nonce).unwrap();
        assert!(sealed.starts_with(FriendInvite::PREFIX));
        let opened = FriendInvite::open(code, Some(&sealed), 1500, &endpoints, false).unwrap();
        assert_eq!(opened.key, id.public_key);
    }
}

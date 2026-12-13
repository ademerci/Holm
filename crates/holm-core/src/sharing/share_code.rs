use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use rand::Rng;
use zeroize::Zeroizing;

use super::crypto::CryptoError;

struct HkdfLen32;

impl KeyType for HkdfLen32 {
    fn len(&self) -> usize {
        32
    }
}

/// The code that pairs a sender and a receiver over the internet, e.g. `WN-K7Q2A-...`.
pub struct ShareCode;

impl ShareCode {
    const ALPHABET: &'static [u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    pub const SECRET_LENGTH: usize = 16;
    const MAX_SCAN_UTF16_LEN: usize = 10_000;
    const CODE_ASCII_LEN: usize = 33; // "WN-" + 5 + "-" + 5 + "-" + 5 + "-" + 5 + "-" + 6

    pub fn new_secret() -> [u8; Self::SECRET_LENGTH] {
        let mut s = [0u8; Self::SECRET_LENGTH];
        rand::rng().fill_bytes(&mut s);
        s
    }

    /// `"WN-"` and 26 RFC 4648 base32 characters in groups of 5, 5, 5, 5 and 6.
    pub fn format(secret: &[u8]) -> Result<String, CryptoError> {
        if secret.len() != Self::SECRET_LENGTH {
            return Err(CryptoError::InvalidKeyLength);
        }
        let mut chars = [0u8; 26];
        let mut idx = 0usize;
        let mut buffer: u32 = 0;
        let mut bits: u32 = 0;
        for &b in secret {
            buffer = (buffer << 8) | u32::from(b);
            bits += 8;
            while bits >= 5 {
                chars[idx] = Self::ALPHABET[((buffer >> (bits - 5)) & 31) as usize];
                idx += 1;
                bits -= 5;
            }
        }
        if bits > 0 {
            chars[idx] = Self::ALPHABET[((buffer << (5 - bits)) & 31) as usize];
            idx += 1;
        }
        debug_assert_eq!(idx, 26);
        let s = std::str::from_utf8(&chars).expect("base32 alphabet is ASCII");
        Ok(format!(
            "WN-{}-{}-{}-{}-{}",
            &s[..5],
            &s[5..10],
            &s[10..15],
            &s[15..20],
            &s[20..]
        ))
    }

    /// Finds a share code anywhere in `text` (case-insensitive, non-alphanumeric boundaries).
    pub fn try_find(text: Option<&str>) -> Option<([u8; Self::SECRET_LENGTH], String)> {
        let text = text?;
        if text.is_empty() || text.encode_utf16().count() > Self::MAX_SCAN_UTF16_LEN {
            return None;
        }
        let bytes = text.as_bytes();
        if bytes.len() < Self::CODE_ASCII_LEN {
            return None;
        }

        for i in 0..=bytes.len() - Self::CODE_ASCII_LEN {
            if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
                continue;
            }
            if i + Self::CODE_ASCII_LEN < bytes.len()
                && bytes[i + Self::CODE_ASCII_LEN].is_ascii_alphanumeric()
            {
                continue;
            }
            let win = &bytes[i..i + Self::CODE_ASCII_LEN];
            if !win[0..3].eq_ignore_ascii_case(b"WN-")
                || win[8] != b'-'
                || win[14] != b'-'
                || win[20] != b'-'
                || win[26] != b'-'
            {
                continue;
            }

            let groups = [
                &win[3..8],
                &win[9..14],
                &win[15..20],
                &win[21..26],
                &win[27..33],
            ];
            let mut secret = [0u8; Self::SECRET_LENGTH];
            let mut buffer: u32 = 0;
            let mut bits: u32 = 0;
            let mut out_idx = 0usize;
            let mut valid = true;

            'groups: for group in groups {
                for &ch in group {
                    let Some(val) = decode_base32_char(ch) else {
                        valid = false;
                        break 'groups;
                    };
                    buffer = (buffer << 5) | u32::from(val);
                    bits += 5;
                    if bits >= 8 {
                        if out_idx < Self::SECRET_LENGTH {
                            secret[out_idx] = ((buffer >> (bits - 8)) & 0xff) as u8;
                            out_idx += 1;
                        }
                        bits -= 8;
                    }
                }
            }

            if valid && out_idx == Self::SECRET_LENGTH {
                let canonical = Self::format(&secret).ok()?;
                return Some((secret, canonical));
            }
        }
        None
    }

    /// AES-256-GCM key derived from the share secret (`HKDF-SHA256`, null salt).
    pub fn key(secret: &[u8]) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
        Self::derive_zeroizing(secret, b"WinNotch transfer key v1")
    }

    /// Transit relay channel token derived from the share secret (`HKDF-SHA256`, null salt).
    pub fn relay_token(secret: &[u8]) -> Result<[u8; 32], CryptoError> {
        let z = Self::derive_zeroizing(secret, b"WinNotch relay token v1")?;
        Ok(*z)
    }

    fn derive_zeroizing(
        secret: &[u8],
        purpose: &[u8],
    ) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
        let salt = Salt::none(HKDF_SHA256);
        let prk = salt.extract(secret);
        let info = [purpose];
        let okm = prk
            .expand(&info, HkdfLen32)
            .map_err(|_| CryptoError::Hkdf)?;
        let mut out = Zeroizing::new([0u8; 32]);
        okm.fill(out.as_mut()).map_err(|_| CryptoError::Hkdf)?;
        Ok(out)
    }
}

fn decode_base32_char(ch: u8) -> Option<u8> {
    let up = ch.to_ascii_uppercase();
    match up {
        b'A'..=b'Z' => Some(up - b'A'),
        b'2'..=b'7' => Some(26 + (up - b'2')),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_500_random_secrets() {
        for _ in 0..500 {
            let secret = ShareCode::new_secret();
            let formatted = ShareCode::format(&secret).unwrap();
            assert_eq!(formatted.len(), 33);
            assert!(formatted.starts_with("WN-"));
            let (found_secret, found_code) = ShareCode::try_find(Some(&formatted)).unwrap();
            assert_eq!(found_secret, secret);
            assert_eq!(found_code, formatted);
        }
    }

    #[test]
    fn try_find_extracts_from_noisy_text_and_rejects_boundaries_and_limits() {
        let secret = ShareCode::new_secret();
        let code = ShareCode::format(&secret).unwrap();
        let noisy = format!("hello! please send using {} right now.", code.to_lowercase());
        let (decoded, canonical) = ShareCode::try_find(Some(&noisy)).unwrap();
        assert_eq!(decoded, secret);
        assert_eq!(canonical, code);

        // Glued alphanumeric boundaries must fail
        assert!(ShareCode::try_find(Some(&format!("X{code}"))).is_none());
        assert!(ShareCode::try_find(Some(&format!("{code}9"))).is_none());

        // Non-base32 digits 0, 1, 8, 9 must fail
        let bad = code.replacen(&code[3..4], "1", 1);
        assert!(ShareCode::try_find(Some(&bad)).is_none());
        let bad0 = code.replacen(&code[3..4], "0", 1);
        assert!(ShareCode::try_find(Some(&bad0)).is_none());

        // > 10,000 UTF-16 code units guard
        let huge = format!("{}{code}", "a".repeat(10_000));
        assert!(ShareCode::try_find(Some(&huge)).is_none());
        assert!(ShareCode::try_find(None).is_none());
        assert!(ShareCode::try_find(Some("")).is_none());
    }

    #[test]
    fn key_and_relay_token_differ_and_are_stable() {
        let secret = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let k1 = ShareCode::key(&secret).unwrap();
        let k2 = ShareCode::key(&secret).unwrap();
        let t1 = ShareCode::relay_token(&secret).unwrap();
        let t2 = ShareCode::relay_token(&secret).unwrap();

        assert_eq!(*k1, *k2);
        assert_eq!(t1, t2);
        assert_ne!(*k1, t1);
        assert_eq!(
            super::super::crypto::hex_lower(&*k1),
            "60607edcf3dca90e8743c29d0dce9fe47ed4d7a706dc6d61895dc5e4b9c61da2"
        );
        assert_eq!(
            super::super::crypto::hex_lower(&t1),
            "4bc3083944296d6df5e0a1b84e854dd64221e3bc3adcfa91d7fb50b2d67a3cef"
        );

        let other = ShareCode::new_secret();
        if other != secret {
            assert_ne!(*k1, *ShareCode::key(&other).unwrap());
            assert_ne!(t1, ShareCode::relay_token(&other).unwrap());
        }
    }
}

//! The identity and key texts: F1 to F4, F8 (chat file key) and F14 (safety numbers); `crypto.md` A, B, D.3, F.5
//! and `formats-identity.md` 2 to 5 and 8.

use crate::labels::*;
use crate::seal::ChatFileKey;
use crate::{CryptoError, Secret, prim};
use holm_base::base64;
use zeroize::Zeroizing;

/// The group order n of P-256 (D must be 1 <= D < n, B.2).
const ORDER: [u8; 32] = [
    0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    0xBC, 0xE6, 0xFA, 0xAD, 0xA7, 0x17, 0x9E, 0x84, 0xF3, 0xB9, 0xCA, 0xC2, 0xFC, 0x63, 0x25, 0x51,
];
/// `[0]` parameters member naming prime256v1 (formats-identity 2.1).
const CURVE_PARAM: [u8; 12] = [
    0xA0, 0x0A, 0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07,
];
/// `[1]` public key head, before `04 X Y`.
const PUBLIC_HEAD: [u8; 5] = [0xA1, 0x44, 0x03, 0x42, 0x00];
const ALG_ID: [u8; 21] = [
    0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A, 0x86, 0x48,
    0xCE, 0x3D, 0x03, 0x01, 0x07,
];

/// The four accepted shapes (K1 to K4): DER heads before D, with or without `[0]` and `[1]`.
fn shape_head(len: usize) -> Option<(Vec<u8>, bool, bool)> {
    // (outer length, inner octet length, ECPrivateKey length, has [0], has [1])
    let (outer, oct, inner, param, public) = match len {
        138 => (0x87u8, 0x6Du8, 0x6Bu8, false, true),
        67 => (0x41, 0x27, 0x25, false, false),
        150 => (0x93, 0x79, 0x77, true, true),
        79 => (0x4D, 0x33, 0x31, true, false),
        _ => return None,
    };
    let mut h = if outer >= 0x80 {
        vec![0x30, 0x81, outer]
    } else {
        vec![0x30, outer]
    };
    h.extend([0x02, 0x01, 0x00]);
    h.extend(ALG_ID);
    h.extend([0x04, oct, 0x30, inner, 0x02, 0x01, 0x01, 0x04, 0x20]);
    Some((h, param, public))
}

/// The canonical 122-character key text of a P-256 public key (`formats-identity.md` 3). Made only here.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct KeyText(String);

impl KeyText {
    /// F3: reading rules 1 to 5, in that order. A refused text is "no key" for the caller.
    pub fn parse(text: &str) -> Result<KeyText, CryptoError> {
        if text.trim().is_empty() || text.encode_utf16().count() > 200 {
            return Err(CryptoError::Refused);
        }
        let b = base64::decode_url(text).ok_or(CryptoError::Refused)?;
        // Rule 4 by our own byte comparison before the library sees the point.
        if b.len() != 91 || b[..26] != SPKI_HEAD || b[26] != 0x04 {
            return Err(CryptoError::Refused);
        }
        let point: [u8; 65] = b[26..].try_into().expect("65 bytes");
        if !prim::p256_point_valid(&point) {
            return Err(CryptoError::Refused);
        }
        Ok(Self::of_point(&point))
    }

    fn of_point(point: &[u8; 65]) -> KeyText {
        KeyText(base64::encode_url(&[&SPKI_HEAD[..], point].concat()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The uncompressed point of a parsed text.
    pub(crate) fn point(&self) -> [u8; 65] {
        let b = base64::decode_url(&self.0).expect("canonical");
        b[26..].try_into().expect("65 bytes")
    }
}

/// The own identity: D1, D2 and what is derived from them (D4 kind, D7). No `Debug`.
pub struct Identity {
    d: Zeroizing<[u8; 32]>,
    inbox: String,
    public: KeyText,
    chat_key: ChatFileKey,
}

/// Own inbox name rule of `formats-identity.md` 4.2: exactly `^wnf-[a-z2-7]{26}$`.
pub(crate) fn own_inbox_valid(s: &str) -> bool {
    s.len() == 30
        && s.starts_with(INBOX_PREFIX)
        && s.bytes().skip(4).all(|c| LOWER_BASE32.contains(&c))
}

fn token(d: &[u8; 32], label: &[u8]) -> Secret<43> {
    let t = base64::encode_url(&prim::hmac(prim::Hash::Sha256, d, label));
    Secret::from_bytes(t.as_bytes().try_into().expect("43 characters"))
}

/// F4: the inbox name of a read token (`formats-identity.md` 4.2).
pub fn inbox_of(token: &str) -> String {
    let h = prim::sha256(&[token.as_bytes()]);
    let letters: String = h[..26]
        .iter()
        .map(|&x| LOWER_BASE32[(x & 31) as usize] as char)
        .collect();
    format!("{INBOX_PREFIX}{letters}")
}

impl Identity {
    fn build(d: Zeroizing<[u8; 32]>, inbox: String) -> Result<Identity, CryptoError> {
        let point = prim::p256_public(&d).ok_or(CryptoError::Refused)?;
        let public = KeyText::of_point(&point);
        let chat_key = ChatFileKey::derive(&d, &public)?;
        Ok(Identity {
            d,
            inbox,
            public,
            chat_key,
        })
    }

    /// F1: a new identity; the inbox name is that of its v2 token.
    pub fn generate() -> Result<Identity, CryptoError> {
        let d = prim::p256_generate()?;
        let inbox = inbox_of(std::str::from_utf8(token(&d, TOKEN_V2).expose()).expect("ASCII"));
        Identity::build(d, inbox)
    }

    /// F2 reading: exactly the four shapes of `formats-identity.md` 2.1 (our own byte comparison, at most 512
    /// bytes), 1 <= D < n, and a present public point equal to that of D. The inbox must pass the own rule of 4.2.
    pub fn from_pkcs8(bytes: &[u8], inbox: &str) -> Result<Identity, CryptoError> {
        if bytes.len() > 512 || !own_inbox_valid(inbox) {
            return Err(CryptoError::Refused);
        }
        let (head, param, public) = shape_head(bytes.len()).ok_or(CryptoError::Refused)?;
        if !bytes.starts_with(&head) {
            return Err(CryptoError::Refused);
        }
        let d: Zeroizing<[u8; 32]> =
            Zeroizing::new(bytes[head.len()..head.len() + 32].try_into().expect("32"));
        let mut rest = &bytes[head.len() + 32..];
        if param {
            if !rest.starts_with(&CURVE_PARAM) {
                return Err(CryptoError::Refused);
            }
            rest = &rest[12..];
        }
        if d.iter().all(|&x| x == 0) || d[..] >= ORDER[..] {
            return Err(CryptoError::Refused);
        }
        let point = prim::p256_public(&d).ok_or(CryptoError::Refused)?;
        if public && (rest[..5] != PUBLIC_HEAD || !prim::ct_eq(&rest[5..], &point)) {
            return Err(CryptoError::Refused);
        }
        Identity::build(d, inbox.to_owned())
    }

    /// F2 writing: always the 138 bytes of `formats-identity.md` 2.1. Only to seal or upload.
    pub fn to_pkcs8(&self) -> Secret<138> {
        let (head, _, _) = shape_head(138).expect("shape");
        let point = prim::p256_public(&self.d).expect("valid D");
        let mut out = Zeroizing::new([0u8; 138]);
        out[..36].copy_from_slice(&head);
        out[36..68].copy_from_slice(&self.d[..]);
        out[68..73].copy_from_slice(&PUBLIC_HEAD);
        out[73..].copy_from_slice(&point);
        Secret::from_bytes(*out)
    }

    /// F3: the own canonical key text.
    pub fn public_text(&self) -> &KeyText {
        &self.public
    }

    /// D2, as stored; never renamed.
    pub fn inbox(&self) -> &str {
        &self.inbox
    }

    /// F4: v2 when `inbox_of(v2)` is the stored inbox name, else `v1(stored inbox)` (B.3).
    pub fn read_token(&self) -> Secret<43> {
        let v2 = token(&self.d, TOKEN_V2);
        if inbox_of(std::str::from_utf8(v2.expose()).expect("ASCII")) == self.inbox {
            v2
        } else {
            token(&self.d, &[TOKEN_V1, self.inbox.as_bytes()].concat())
        }
    }

    /// F8: the chat file key D7, derived once when the identity opened.
    pub fn chat_file_key(&self) -> &ChatFileKey {
        &self.chat_key
    }

    pub(crate) fn d(&self) -> &[u8; 32] {
        &self.d
    }
}

fn groups(h: &[u8; 32]) -> String {
    (0..6)
        .map(|i| {
            format!(
                "{:05}",
                u32::from_be_bytes(h[4 * i..4 * i + 4].try_into().expect("4")) % 100_000
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn number(h1: [u8; 32]) -> String {
    let h2 = prim::sha256(&[&h1]);
    format!("{}\n{}", groups(&h1), groups(&h2))
}

/// F14: the safety number of two people (`formats-identity.md` 8.1); `None` when a key is refused.
pub fn safety_number(own: &str, friend: &str) -> Option<String> {
    let (a, b) = (KeyText::parse(own).ok()?, KeyText::parse(friend).ok()?);
    let (first, second) = if holm_base::text::cmp_utf16(&a.0, &b.0).is_le() {
        (a, b)
    } else {
        (b, a)
    };
    Some(number(prim::sha256(&[
        SAFETY_TWO,
        first.0.as_bytes(),
        b"|",
        second.0.as_bytes(),
    ])))
}

/// F14: the safety number of a group (`formats-identity.md` 8.2); `None` when a key is refused.
pub fn group_safety_number(group_id: &str, keys: &[&str]) -> Option<String> {
    let mut texts: Vec<String> = keys
        .iter()
        .map(|k| KeyText::parse(k).map(|t| t.0))
        .collect::<Result<_, _>>()
        .ok()?;
    texts.sort_by(|a, b| holm_base::text::cmp_utf16(a, b));
    texts.dedup();
    Some(number(prim::sha256(&[
        SAFETY_GROUP,
        group_id.as_bytes(),
        b"|",
        texts.join("|").as_bytes(),
    ])))
}

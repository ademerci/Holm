use aws_lc_rs::agreement::{self, ECDH_P256, EphemeralPrivateKey, PrivateKey};
use aws_lc_rs::digest;
use aws_lc_rs::encoding::{AsBigEndian, AsDer, EcPrivateKeyBin, Pkcs8V1Der, PublicKeyX509Der};
use aws_lc_rs::rand::SystemRandom;
use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use rand::Rng;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::security::SecurityGuards;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("invalid key length")]
    InvalidKeyLength,
    #[error("invalid P-256 private key")]
    InvalidPrivateKey,
    #[error("invalid P-256 public key: {0}")]
    InvalidPublicKey(&'static str),
    #[error("key generation failed")]
    KeyGeneration,
    #[error("key agreement failed")]
    KeyAgreement,
    #[error("encoding failed")]
    Encoding,
    #[error("invalid base64url")]
    InvalidBase64Url,
    #[error("invalid hex")]
    InvalidHex,
    #[error("hkdf failed")]
    Hkdf,
    #[error("aead operation failed")]
    Aead,
}

pub fn generate_p256_keypair() -> Result<PrivateKey, CryptoError> {
    PrivateKey::generate(&ECDH_P256).map_err(|_| CryptoError::KeyGeneration)
}

pub fn generate_p256_ephemeral() -> Result<EphemeralPrivateKey, CryptoError> {
    let rng = SystemRandom::new();
    EphemeralPrivateKey::generate(&ECDH_P256, &rng).map_err(|_| CryptoError::KeyGeneration)
}

pub fn import_p256_private_pkcs8(der: &[u8]) -> Result<PrivateKey, CryptoError> {
    PrivateKey::from_private_key_der(&ECDH_P256, der).map_err(|_| CryptoError::InvalidPrivateKey)
}

pub fn import_p256_private_raw(scalar_be: &[u8]) -> Result<PrivateKey, CryptoError> {
    if scalar_be.len() != 32 {
        return Err(CryptoError::InvalidKeyLength);
    }
    PrivateKey::from_private_key(&ECDH_P256, scalar_be).map_err(|_| CryptoError::InvalidPrivateKey)
}

pub fn export_p256_private_pkcs8(key: &PrivateKey) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    let der = AsDer::<Pkcs8V1Der<'_>>::as_der(key).map_err(|_| CryptoError::Encoding)?;
    Ok(Zeroizing::new(der.as_ref().to_vec()))
}

pub fn export_p256_private_scalar_d(key: &PrivateKey) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let be = AsBigEndian::<EcPrivateKeyBin<'_>>::as_be_bytes(key)
        .map_err(|_| CryptoError::Encoding)?;
    let bytes = be.as_ref();
    if bytes.len() != 32 {
        return Err(CryptoError::InvalidKeyLength);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(bytes);
    Ok(out)
}

pub fn export_p256_spki_der(key: &PrivateKey) -> Result<Vec<u8>, CryptoError> {
    let pub_key = key
        .compute_public_key()
        .map_err(|_| CryptoError::Encoding)?;
    let der = AsDer::<PublicKeyX509Der<'_>>::as_der(&pub_key)
        .map_err(|_| CryptoError::Encoding)?;
    Ok(der.as_ref().to_vec())
}

pub fn export_p256_ephemeral_spki_der(key: &EphemeralPrivateKey) -> Result<Vec<u8>, CryptoError> {
    let pub_key = key
        .compute_public_key()
        .map_err(|_| CryptoError::Encoding)?;
    let der = AsDer::<PublicKeyX509Der<'_>>::as_der(&pub_key)
        .map_err(|_| CryptoError::Encoding)?;
    Ok(der.as_ref().to_vec())
}

/// Computes `SHA256(prepend || Z_x || append)` matching .NET `ECDiffieHellman.DeriveKeyFromHash`.
pub fn derive_key_from_hash(
    my_key: &PrivateKey,
    peer_spki: &[u8],
    prepend: &[u8],
    append: &[u8],
) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let peer =
        SecurityGuards::import_p256_public_key(peer_spki).map_err(CryptoError::InvalidPublicKey)?;
    agreement::agree(my_key, peer, CryptoError::KeyAgreement, |zx| {
        if zx.len() != 32 {
            return Err(CryptoError::KeyAgreement);
        }
        let mut ctx = digest::Context::new(&digest::SHA256);
        ctx.update(prepend);
        ctx.update(zx);
        ctx.update(append);
        let digest = ctx.finish();
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(digest.as_ref());
        Ok(out)
    })
}

/// Ephemeral variant of `derive_key_from_hash`.
pub fn derive_key_from_hash_ephemeral(
    my_key: EphemeralPrivateKey,
    peer_spki: &[u8],
    prepend: &[u8],
    append: &[u8],
) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let peer =
        SecurityGuards::import_p256_public_key(peer_spki).map_err(CryptoError::InvalidPublicKey)?;
    agreement::agree_ephemeral(my_key, peer, CryptoError::KeyAgreement, |zx| {
        if zx.len() != 32 {
            return Err(CryptoError::KeyAgreement);
        }
        let mut ctx = digest::Context::new(&digest::SHA256);
        ctx.update(prepend);
        ctx.update(zx);
        ctx.update(append);
        let digest = ctx.finish();
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(digest.as_ref());
        Ok(out)
    })
}

pub fn base64url_encode(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

pub fn base64url_decode(s: &str) -> Result<Vec<u8>, CryptoError> {
    if s.contains('=') {
        URL_SAFE
            .decode(s)
            .map_err(|_| CryptoError::InvalidBase64Url)
    } else {
        URL_SAFE_NO_PAD
            .decode(s)
            .map_err(|_| CryptoError::InvalidBase64Url)
    }
}

pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>, CryptoError> {
    if !s.len().is_multiple_of(2) {
        return Err(CryptoError::InvalidHex);
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0]).ok_or(CryptoError::InvalidHex)?;
        let lo = hex_nibble(pair[1]).ok_or(CryptoError::InvalidHex)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn new_guid_n() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    hex_lower(&bytes)
}

pub fn is_guid_n(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn new_guid_d() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    format!(
        "{}-{}-{}-{}-{}",
        hex_lower(&bytes[0..4]),
        hex_lower(&bytes[4..6]),
        hex_lower(&bytes[6..8]),
        hex_lower(&bytes[8..10]),
        hex_lower(&bytes[10..16])
    )
}

pub fn is_guid_d(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_round_trip_and_padding_indifference() {
        let data = b"hello world\x00\xff";
        let enc = base64url_encode(data);
        assert!(!enc.contains('='));
        assert_eq!(base64url_decode(&enc).unwrap(), data);
        // Padded URL-safe form is also accepted
        let padded = format!("{enc}==");
        assert_eq!(base64url_decode(&padded).unwrap(), data);
    }

    #[test]
    fn guid_helpers_validate_formats() {
        let n = new_guid_n();
        assert!(is_guid_n(&n));
        assert!(!is_guid_d(&n));
        let d = new_guid_d();
        assert!(is_guid_d(&d));
        assert!(!is_guid_n(&d));
        assert!(!is_guid_n("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"));
    }

    #[test]
    fn pkcs8_raw_spki_round_trip() {
        let kp1 = generate_p256_keypair().unwrap();
        let kp2 = generate_p256_keypair().unwrap();
        let pkcs8 = export_p256_private_pkcs8(&kp1).unwrap();
        let scalar = export_p256_private_scalar_d(&kp1).unwrap();
        let spki1 = export_p256_spki_der(&kp1).unwrap();
        let spki2 = export_p256_spki_der(&kp2).unwrap();

        let kp1_reimported = import_p256_private_pkcs8(&pkcs8).unwrap();
        let kp1_raw = import_p256_private_raw(scalar.as_ref()).unwrap();
        assert_eq!(export_p256_spki_der(&kp1_reimported).unwrap(), spki1);
        assert_eq!(export_p256_spki_der(&kp1_raw).unwrap(), spki1);

        let k12 = derive_key_from_hash(&kp1, &spki2, b"pre", b"post").unwrap();
        let k21 = derive_key_from_hash(&kp2, &spki1, b"pre", b"post").unwrap();
        assert_eq!(*k12, *k21);
    }
}

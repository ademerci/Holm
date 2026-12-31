//! The seven primitives P1 to P7 of `crypto.md` (*The parts*). Private to `holm-crypto`: each is one call
//! into `aws-lc-rs`, and nothing outside this file names the library (I.4).

use crate::CryptoError;
use aws_lc_rs::{
    aead, agreement, constant_time, digest, encoding::AsBigEndian, hkdf, hmac, pbkdf2, rand,
};
use std::num::NonZeroU32;
use zeroize::Zeroizing;

/// P1: SHA-256 over the parts, one after the other.
pub(crate) fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut c = digest::Context::new(&digest::SHA256);
    parts.iter().for_each(|p| c.update(p));
    c.finish().as_ref().try_into().expect("32 bytes")
}

/// P1, streaming form behind F20.
pub(crate) struct Sha256State(digest::Context);
impl Sha256State {
    pub(crate) fn new() -> Self {
        Self(digest::Context::new(&digest::SHA256))
    }
    pub(crate) fn update(&mut self, b: &[u8]) {
        self.0.update(b)
    }
    pub(crate) fn finish(self) -> [u8; 32] {
        self.0.finish().as_ref().try_into().expect("32 bytes")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hash {
    Sha1,
    Sha256,
    Sha512,
}

/// P2: HMAC with SHA-1, SHA-256 or SHA-512.
pub(crate) fn hmac(alg: Hash, key: &[u8], msg: &[u8]) -> Zeroizing<Vec<u8>> {
    let alg = match alg {
        Hash::Sha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        Hash::Sha256 => hmac::HMAC_SHA256,
        Hash::Sha512 => hmac::HMAC_SHA512,
    };
    Zeroizing::new(hmac::sign(&hmac::Key::new(alg, key), msg).as_ref().to_vec())
}

struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

/// P3: HKDF-Expand with SHA-256, the PRK used as it is (I.4: `Prk::new_less_safe`).
pub(crate) fn hkdf_expand(prk: &[u8], info: &[u8], out: &mut [u8]) -> Result<(), CryptoError> {
    hkdf::Prk::new_less_safe(hkdf::HKDF_SHA256, prk)
        .expand(&[info], Len(out.len()))
        .and_then(|okm| okm.fill(out))
        .map_err(|_| CryptoError::Library)
}

/// P3: HKDF extract then expand; no salt is 32 zero bytes (RFC 5869).
pub(crate) fn hkdf(
    ikm: &[u8],
    salt: Option<&[u8]>,
    info: &[u8],
    out: &mut [u8],
) -> Result<(), CryptoError> {
    let prk = hmac(Hash::Sha256, salt.unwrap_or(&[0; 32]), ikm);
    hkdf_expand(&prk, info, out)
}

/// P4: PBKDF2-HMAC-SHA256.
pub(crate) fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32, out: &mut [u8]) {
    let rounds = NonZeroU32::new(rounds).expect("rounds above 0");
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, salt, password, out)
}

fn gcm_key(key: &[u8; 32]) -> Result<aead::LessSafeKey, CryptoError> {
    aead::UnboundKey::new(&aead::AES_256_GCM, key)
        .map(aead::LessSafeKey::new)
        .map_err(|_| CryptoError::Library)
}

/// P5: AES-256-GCM, in place; gives the tag. Where the tag goes is the purpose function's.
pub(crate) fn gcm_seal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    data: &mut [u8],
) -> Result<[u8; 16], CryptoError> {
    let tag = gcm_key(key)?
        .seal_in_place_separate_tag(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::from(aad),
            data,
        )
        .map_err(|_| CryptoError::Library)?;
    Ok(tag.as_ref().try_into().expect("16 bytes"))
}

/// P5 open, in place. `false` when the tag does not verify; the data is then wiped.
pub(crate) fn gcm_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    tag: &[u8],
    data: &mut [u8],
) -> Result<bool, CryptoError> {
    let k = gcm_key(key)?;
    let ok = k
        .open_in_place_separate_tag(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::from(aad),
            tag,
            data,
        )
        .is_ok();
    if !ok {
        data.fill(0);
    }
    Ok(ok)
}

/// P6: a fresh P-256 private scalar from the library's own key generation.
pub(crate) fn p256_generate() -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let k =
        agreement::PrivateKey::generate(&agreement::ECDH_P256).map_err(|_| CryptoError::Random)?;
    let bin: aws_lc_rs::encoding::EcPrivateKeyBin =
        k.as_be_bytes().map_err(|_| CryptoError::Library)?;
    let d: [u8; 32] = bin.as_ref().try_into().map_err(|_| CryptoError::Library)?;
    Ok(Zeroizing::new(d))
}

/// P6: the uncompressed public point (`04` X Y) of D; `None` when D is not a valid scalar.
pub(crate) fn p256_public(d: &[u8; 32]) -> Option<[u8; 65]> {
    let k = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, d).ok()?;
    k.compute_public_key().ok()?.as_ref().try_into().ok()
}

/// P6: whether an uncompressed point lies on P-256 (and is not the point at infinity).
pub(crate) fn p256_point_valid(point: &[u8; 65]) -> bool {
    let k = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, point);
    agreement::ParsedPublicKey::try_from(&k).is_ok()
}

/// P6: ECDH; the x coordinate of the shared point.
pub(crate) fn p256_ecdh(d: &[u8; 32], point: &[u8; 65]) -> Option<Zeroizing<[u8; 32]>> {
    let k = agreement::PrivateKey::from_private_key(&agreement::ECDH_P256, d).ok()?;
    let peer = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, point);
    agreement::agree(&k, peer, (), |z| {
        z.try_into().map(Zeroizing::new).map_err(|_| ())
    })
    .ok()
}

/// P7: bytes from the system's secure random source.
pub(crate) fn random(out: &mut [u8]) -> Result<(), CryptoError> {
    rand::fill(out).map_err(|_| CryptoError::Random)
}

/// P7: comparison in constant time (for equal lengths).
pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    constant_time::verify_slices_are_equal(a, b).is_ok()
}

/// AES-128-CBC with PKCS#7, used once (Cursor on Linux, F19).
pub(crate) fn cbc_open_pkcs7(key: &[u8; 16], iv: &[u8; 16], data: &mut [u8]) -> Option<usize> {
    use aws_lc_rs::cipher::{
        AES_128, DecryptionContext, PaddedBlockDecryptingKey, UnboundCipherKey,
    };
    let k = PaddedBlockDecryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, key).ok()?).ok()?;
    k.decrypt(data, DecryptionContext::Iv128((*iv).into()))
        .ok()
        .map(|p| p.len())
}

#[cfg(test)]
pub(crate) fn cbc_seal_pkcs7(key: &[u8; 16], iv: &[u8; 16], data: &mut Vec<u8>) {
    use aws_lc_rs::cipher::{
        AES_128, EncryptionContext, PaddedBlockEncryptingKey, UnboundCipherKey,
    };
    let k =
        PaddedBlockEncryptingKey::cbc_pkcs7(UnboundCipherKey::new(&AES_128, key).unwrap()).unwrap();
    k.less_safe_encrypt(data, EncryptionContext::Iv128((*iv).into()))
        .unwrap();
}

/// The library's Ed25519 verify (F19 `verify_release`).
pub(crate) fn ed25519_verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(message, signature)
        .is_ok()
}

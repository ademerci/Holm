//! The signature asset (`update.md` E.7, UPD-031, CRY-033). Verification goes through `holm-crypto`.

use crate::check::Offer;

/// The two Ed25519 public keys, key numbers 1 and 2 (`update.md` S4). A parameter, so tests pass test keys (U3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub one: [u8; 32],
    pub two: [u8; 32],
}

#[cfg(not(feature = "update-test"))]
const KEY_1: [u8; 32] = [0; 32];
#[cfg(not(feature = "update-test"))]
const KEY_2: [u8; 32] = [0; 32];

// Test keys of `update.md` W1/W2 (public halves only; made for tests, never for a release).
#[cfg(feature = "update-test")]
const KEY_1: [u8; 32] = crate::test_keys::ONE;
#[cfg(feature = "update-test")]
const KEY_2: [u8; 32] = crate::test_keys::TWO;

const fn all_zero(k: &[u8; 32]) -> bool {
    let mut i = 0;
    while i < 32 {
        if k[i] != 0 {
            return false;
        }
        i += 1;
    }
    true
}

const fn is_release() -> bool {
    match option_env!("HOLM_BUILD") {
        Some(s) => {
            let b = s.as_bytes();
            b.len() == 7
                && b[0] == b'r'
                && b[1] == b'e'
                && b[2] == b'l'
                && b[3] == b'e'
                && b[4] == b'a'
                && b[5] == b's'
                && b[6] == b'e'
        }
        None => false,
    }
}

// S4: a release build fails while either constant is all zero; `update-test` never in a release (crates.md rule 9).
const _: () = assert!(
    !(is_release() && (all_zero(&KEY_1) || all_zero(&KEY_2))),
    "release build without both update keys (update.md S4)"
);
#[cfg(feature = "update-test")]
const _: () = assert!(!is_release(), "update-test in a release build");

/// The built-in keys the program passes to [`verify`].
pub const fn built_in_keys() -> Keys {
    Keys {
        one: KEY_1,
        two: KEY_2,
    }
}

/// A signature asset that E.7 refuses (T3 row 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadSignature;

/// The signed message: five lines, each ending in LF (E.7).
pub fn message(tag: &str, package_name: &str, size: u64, sha256: &[u8; 32]) -> String {
    let hex: String = sha256.iter().map(|b| format!("{b:02x}")).collect();
    format!("Holm update\n{tag}\n{package_name}\n{size}\n{hex}\n")
}

/// Checks the signature asset against the offer (C.3): `Err` is T3 row 5.
pub fn verify(asset: &[u8], offer: &Offer, keys: &Keys) -> Result<(), BadSignature> {
    verify_parts(
        asset,
        offer.tag(),
        offer.package_name(),
        offer.size(),
        offer.sha256(),
        keys,
    )
}

/// As [`verify`], with the offer's four values given one by one (`release_signature`).
pub fn verify_parts(
    asset: &[u8],
    tag: &str,
    package_name: &str,
    size: u64,
    sha256: &[u8; 32],
    keys: &Keys,
) -> Result<(), BadSignature> {
    if asset.len() > 512 {
        return Err(BadSignature);
    }
    let line = asset.strip_suffix(b"\n").ok_or(BadSignature)?;
    if !line.iter().all(|&b| (0x20..0x7F).contains(&b)) {
        return Err(BadSignature);
    }
    let line = std::str::from_utf8(line).map_err(|_| BadSignature)?;
    let mut words = line.split(' ');
    let (Some(alg), Some(key), Some(sig), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(BadSignature);
    };
    if alg != "ed25519" {
        return Err(BadSignature);
    }
    let public = match key {
        "1" => &keys.one,
        "2" => &keys.two,
        _ => return Err(BadSignature),
    };
    let alphabet = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=';
    if sig.len() != 88 || !sig.bytes().all(alphabet) {
        return Err(BadSignature);
    }
    let bytes = holm_base::base64::decode_json(sig).ok_or(BadSignature)?;
    let signature: [u8; 64] = bytes.try_into().map_err(|_| BadSignature)?;
    let msg = message(tag, package_name, size, sha256);
    if holm_crypto::verify_release(public, msg.as_bytes(), &signature) {
        Ok(())
    } else {
        Err(BadSignature)
    }
}

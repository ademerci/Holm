//! Notes between friends: F5 (note key), F6 (seal and open), F7 (replay id); `crypto.md` C and
//! `formats-notes.md` 2, 3 and 6.8.

use crate::identity::{Identity, KeyText};
use crate::labels::*;
use crate::seal::{open_ntc, seal_ntc};
use crate::{CryptoError, prim};
use holm_base::base64;
use zeroize::Zeroizing;

/// The suite of a note (`architecture.md` 8.6); the first release has only suite 1 (J.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suite {
    Suite1,
}

const MAX_UNITS: usize = 4096;

/// F5: SHA-256(`WinNotch friends v1` ‖ ECDH(D, their point)); made per call, never cached.
fn note_key(
    _suite: Suite,
    own: &Identity,
    their: &KeyText,
) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let z = prim::p256_ecdh(own.d(), &their.point()).ok_or(CryptoError::Refused)?;
    Ok(Zeroizing::new(prim::sha256(&[NOTE_KEY, &z[..]])))
}

pub(crate) fn seal_note_with(
    suite: Suite,
    own: &Identity,
    to: &KeyText,
    to_inbox: &str,
    json: &[u8],
    nonce: [u8; 12],
) -> Result<String, CryptoError> {
    let key = note_key(suite, own, to)?;
    let sealed = seal_ntc(&key, nonce, to_inbox.as_bytes(), json)?;
    let text = format!(
        "{NOTE_PREFIX}{} {}",
        own.public_text().as_str(),
        base64::encode_url(&sealed)
    );
    if text.len() > MAX_UNITS {
        return Err(CryptoError::TooLarge);
    }
    Ok(text)
}

/// F6 sealing: a fresh nonce for every note and every retry; AAD = the receiver's inbox name.
pub fn seal_note(
    suite: Suite,
    own: &Identity,
    to: &KeyText,
    to_inbox: &str,
    json: &[u8],
) -> Result<String, CryptoError> {
    seal_note_with(suite, own, to, to_inbox, json, crate::random_bytes::<12>()?)
}

/// F6 opening, C.3 steps 1 to 6; every refusal is the one error `NotForUs`. Gives the sender and the JSON bytes.
pub fn open_note(
    suite: Suite,
    own: &Identity,
    text: &str,
) -> Result<(KeyText, Vec<u8>), CryptoError> {
    let nfu = |_| CryptoError::NotForUs;
    let rest = text
        .strip_prefix(NOTE_PREFIX)
        .ok_or(CryptoError::NotForUs)?;
    if text.encode_utf16().count() > MAX_UNITS {
        return Err(CryptoError::NotForUs);
    }
    let parts: Vec<&str> = rest.split(' ').collect();
    let [sender, sealed] = parts[..] else {
        return Err(CryptoError::NotForUs);
    };
    let sealed = base64::decode_url(sealed).ok_or(CryptoError::NotForUs)?;
    if sealed.len() < 30 {
        return Err(CryptoError::NotForUs);
    }
    let sender = KeyText::parse(sender).map_err(nfu)?;
    let key = note_key(suite, own, &sender).map_err(nfu)?;
    let json = open_ntc(&key, &sealed, own.inbox().as_bytes()).map_err(nfu)?;
    Ok((sender, json))
}

/// F7: the replay id of an opened note (`formats-notes.md` 6.8): `n:` + `J` when the caller found a valid `J`,
/// else `h:` + base64url(SHA-256(`wnf1 ` ‖ sender ‖ blank ‖ sealed)), both parts written again as base64url.
pub fn replay_id(outer: &str, j: Option<&str>) -> String {
    if let Some(j) = j {
        return format!("n:{j}");
    }
    let rest = outer.strip_prefix(NOTE_PREFIX).unwrap_or(outer);
    let again = |p: &str| {
        base64::decode_url(p)
            .map(|b| base64::encode_url(&b))
            .unwrap_or_else(|| p.to_owned())
    };
    let (sender, sealed) = rest.split_once(' ').unwrap_or((rest, ""));
    let canon = format!("{NOTE_PREFIX}{} {}", again(sender), again(sealed));
    format!(
        "h:{}",
        base64::encode_url(&prim::sha256(&[canon.as_bytes()]))
    )
}

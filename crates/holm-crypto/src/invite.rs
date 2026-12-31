//! Invite codes and cards: F11 to F13; `crypto.md` F.2 to F.4 and `formats-identity.md` 7.

use crate::labels::*;
use crate::seal::{open_ntc, seal_ntc};
use crate::{CryptoError, Secret, prim};
use holm_base::base64;

const ROUNDS: u32 = 600_000;

/// What comes from a live code (D10): invite inbox, proof (32 lower-case hex characters) and card key.
pub struct InviteKeys {
    inbox: String,
    proof: Secret<32>,
    card_key: Secret<32>,
}

impl InviteKeys {
    /// F11: PBKDF2 (600,000 rounds) then HKDF-Expand with `topic`, `proof`, `key`. Only the canonical text
    /// `HOLM-XXXX-XXXX-XXXX-XXXX` is taken; run it in a `Job`.
    pub fn derive(code: &str) -> Option<InviteKeys> {
        if !canonical(code) {
            return None;
        }
        let mut stretched = zeroize::Zeroizing::new([0u8; 32]);
        prim::pbkdf2_sha256(code.as_bytes(), INVITE_SALT, ROUNDS, &mut *stretched);
        Some(Self::from_stretched(&stretched))
    }

    pub(crate) fn from_stretched(stretched: &[u8; 32]) -> InviteKeys {
        let expand = |info: &[u8], out: &mut [u8]| {
            prim::hkdf_expand(stretched, info, out).expect("short output")
        };
        let (mut topic, mut proof, mut key) = ([0u8; 20], [0u8; 16], [0u8; 32]);
        expand(b"topic", &mut topic);
        expand(b"proof", &mut proof);
        expand(b"key", &mut key);
        let inbox: String = topic
            .iter()
            .map(|&b| LOWER_BASE32[(b & 31) as usize] as char)
            .collect();
        let hex: String = proof.iter().map(|b| format!("{b:02x}")).collect();
        proof.fill(0);
        InviteKeys {
            inbox: format!("{INVITE_INBOX_PREFIX}{inbox}"),
            proof: Secret::from_bytes(hex.as_bytes().try_into().expect("32")),
            card_key: Secret::from_bytes(key),
        }
    }

    /// The invite inbox, for the relay.
    pub fn inbox(&self) -> &str {
        &self.inbox
    }

    /// The proof, for the own request note only.
    pub fn proof(&self) -> &str {
        std::str::from_utf8(self.proof.expose()).expect("hex")
    }
}

fn canonical(code: &str) -> bool {
    let b = code.as_bytes();
    b.len() == 24
        && code.starts_with("HOLM-")
        && (0..4).all(|g| b[4 + 5 * g] == b'-')
        && (0..4).all(|g| {
            b[5 + 5 * g..9 + 5 * g]
                .iter()
                .all(|c| INVITE_ALPHABET.contains(c))
        })
}

fn write_code(chars: &[u8; 16]) -> String {
    let s = |g: usize| {
        std::str::from_utf8(&chars[4 * g..4 * g + 4])
            .expect("ASCII")
            .to_owned()
    };
    format!("HOLM-{}-{}-{}-{}", s(0), s(1), s(2), s(3))
}

/// F11: a new code, character i = `alphabet[byte i & 31]` of 16 random bytes (7.1).
pub fn new_invite_code() -> Result<String, CryptoError> {
    let b = crate::random_bytes::<16>()?;
    Ok(write_code(&b.map(|x| INVITE_ALPHABET[(x & 31) as usize])))
}

/// `\s` of the pattern of 7.1 step 2 (measured list).
fn is_space(c: char) -> bool {
    matches!(c as u32, 0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000)
}
/// `[0-9A-Za-z]` under case-insensitive matching: also the Kelvin sign.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '\u{212A}'
}

/// Step 2: the first match of the pattern; gives the 16 characters.
fn pattern(chars: &[char]) -> Option<Vec<char>> {
    'start: for i in 0..chars.len() {
        if chars.len() - i < 20 || (i > 0 && is_word(chars[i - 1])) {
            continue;
        }
        if !chars[i..i + 4]
            .iter()
            .zip("HOLM".chars())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
        {
            continue;
        }
        let (mut p, mut out) = (i + 4, Vec::with_capacity(16));
        for _ in 0..4 {
            if p < chars.len() && (chars[p] == '-' || is_space(chars[p])) {
                p += 1;
            }
            for _ in 0..4 {
                if p >= chars.len() || !is_word(chars[p]) {
                    continue 'start;
                }
                out.push(chars[p]);
                p += 1;
            }
        }
        if p < chars.len() && is_word(chars[p]) {
            continue;
        }
        return Some(out);
    }
    None
}

/// F11: finds an invite code in a text (`formats-identity.md` 7.1); `copied` texts need the `HOLM` pattern.
pub fn find_invite_code(text: &str, copied: bool) -> Option<String> {
    if text.trim().is_empty() || text.encode_utf16().count() > 10_000 {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let found = match pattern(&chars) {
        Some(f) => f,
        None if copied => return None,
        None => {
            let rest: Vec<char> = text
                .trim()
                .chars()
                .filter(|&c| c != '-' && c != ' ')
                .collect();
            let rest = match rest.get(..4) {
                Some(h)
                    if h.iter()
                        .zip("HOLM".chars())
                        .all(|(a, b)| a.eq_ignore_ascii_case(&b)) =>
                {
                    rest[4..].to_vec()
                }
                _ => rest,
            };
            if rest.iter().map(|c| c.len_utf16()).sum::<usize>() != 16 {
                return None;
            }
            rest
        }
    };
    let mut out = [0u8; 16];
    for (o, c) in out.iter_mut().zip(found) {
        let up = match c {
            '\u{017F}' => 'S',
            c => c.to_ascii_uppercase(),
        };
        let up = match up {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        if !up.is_ascii() || !INVITE_ALPHABET.contains(&(up as u8)) {
            return None;
        }
        *o = up as u8;
    }
    Some(write_code(&out))
}

pub(crate) fn seal_card_with(
    keys: &InviteKeys,
    json: &[u8],
    nonce: [u8; 12],
) -> Result<String, CryptoError> {
    let sealed = seal_ntc(keys.card_key.expose(), nonce, keys.inbox.as_bytes(), json)?;
    Ok(format!("{CARD_PREFIX}{}", base64::encode_url(&sealed)))
}

/// F12: the card text `hinv1 ` + base64url(nonce ‖ tag ‖ ciphertext), AAD = the invite inbox (7.3).
pub fn seal_card(keys: &InviteKeys, json: &[u8]) -> Result<String, CryptoError> {
    seal_card_with(keys, json, crate::random_bytes::<12>()?)
}

/// F12: checks 1 to 4 of 7.3; any failure is `NoCard`. The JSON is judged by `holm-wire`.
pub fn open_card(keys: &InviteKeys, text: &str) -> Result<Vec<u8>, CryptoError> {
    let rest = text.strip_prefix(CARD_PREFIX).ok_or(CryptoError::NoCard)?;
    if text.encode_utf16().count() > 4096 {
        return Err(CryptoError::NoCard);
    }
    let sealed = base64::decode_url(rest).ok_or(CryptoError::NoCard)?;
    if sealed.len() < 30 {
        return Err(CryptoError::NoCard);
    }
    open_ntc(keys.card_key.expose(), &sealed, keys.inbox.as_bytes())
        .map_err(|_| CryptoError::NoCard)
}

/// F13: whether a request's proof is this code's, compared in constant time after the form check (32 characters
/// `0`-`9`, `a`-`f`). The caller compares with every live and remembered code, so the time tells nothing.
pub fn proof_matches(keys: &InviteKeys, given: &str) -> bool {
    let form = given.len() == 32
        && given
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    let probe: &[u8] = if form { given.as_bytes() } else { &[0u8; 32] };
    prim::ct_eq(probe, keys.proof.expose()) && form
}

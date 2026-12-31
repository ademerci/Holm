//! Beam code, share and reconnect secrets, the encrypted channel and the nearby exchange: F15 to F17;
//! `crypto.md` G and `formats-channel.md` 3, 4, 6 and 7.

use crate::labels::*;
use crate::{CryptoError, Secret, SecretBytes, prim};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use zeroize::Zeroizing;

/// The 16-byte secret of a Beam code or of a share note (D11).
pub struct ShareSecret(Secret<16>);

/// A secret from which channel keys are made: a share secret (16 bytes) or a reconnect secret (32 bytes).
pub struct ChannelSecret(pub(crate) SecretBytes);

/// The channel key and the meeting token (a nearby exchange has no token).
pub struct ChannelKeys {
    pub(crate) key: Secret<32>,
    token: Option<Secret<32>>,
}

impl ChannelKeys {
    /// Lends the meeting token to the session before `Channel::new` consumes the keys.
    pub fn meeting_token(&self) -> Option<&[u8; 32]> {
        self.token.as_ref().map(|t| t.expose())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconnectKind {
    Stream,
    Call,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

impl ShareSecret {
    /// 16 bytes from the secure random source (`formats-notes.md` 4, `formats-channel.md` 4.2).
    pub fn random() -> Result<ShareSecret, CryptoError> {
        Ok(Self::from_bytes(crate::random_bytes::<16>()?))
    }
    pub fn from_bytes(b: [u8; 16]) -> ShareSecret {
        ShareSecret(Secret::from_bytes(b))
    }
    pub fn expose(&self) -> &[u8; 16] {
        self.0.expose()
    }
    /// The secret as a channel secret of this connection.
    pub fn channel(&self) -> ChannelSecret {
        ChannelSecret(SecretBytes::new(self.0.expose().to_vec()))
    }
    /// The Beam code text of this secret, `WN-` and five groups (4.1, 4.2).
    pub fn beam_code(&self) -> String {
        let b32 = holm_base::base64::encode_base32(self.0.expose());
        let g = |a: usize, b: usize| &b32[a..b];
        format!(
            "WN-{}-{}-{}-{}-{}",
            g(0, 5),
            g(5, 10),
            g(10, 15),
            g(15, 20),
            g(20, 26)
        )
    }
}

/// SHA-256 of any secret and the label (3.4); crate-private so vector S9 can feed 32 bytes.
pub(crate) fn reconnect_of(
    secret: &[u8],
    kind: ReconnectKind,
    n: u32,
) -> Result<ChannelSecret, CryptoError> {
    if n == 0 {
        return Err(CryptoError::BadAttempt);
    }
    let label = match kind {
        ReconnectKind::Stream => STREAM_RECONNECT,
        ReconnectKind::Call => CALL_RECONNECT,
    };
    let h = prim::sha256(&[secret, format!("{label}{n}").as_bytes()]);
    Ok(ChannelSecret(SecretBytes::new(h.to_vec())))
}

/// F15: the reconnect secret of attempt `n` (from 1; `n = 0` is `BadAttempt`).
pub fn reconnect_secret(
    share: &ShareSecret,
    kind: ReconnectKind,
    n: u32,
) -> Result<ChannelSecret, CryptoError> {
    reconnect_of(share.0.expose(), kind, n)
}

/// F15: channel key and meeting token, HKDF without salt (`formats-channel.md` 3). Consumes the secret.
pub fn channel_keys(secret: ChannelSecret) -> Result<ChannelKeys, CryptoError> {
    let mut key = [0u8; 32];
    let mut token = [0u8; 32];
    prim::hkdf(secret.0.expose(), None, CHANNEL_KEY, &mut key)?;
    prim::hkdf(secret.0.expose(), None, MEETING_TOKEN, &mut token)?;
    Ok(ChannelKeys {
        key: Secret::from_bytes(key),
        token: Some(Secret::from_bytes(token)),
    })
}

/// F15: a new Beam code and its secret (4.2).
pub fn new_beam_code() -> Result<(String, ShareSecret), CryptoError> {
    let s = ShareSecret::random()?;
    Ok((s.beam_code(), s))
}

/// F15: finds a Beam code in a text by `formats-channel.md` 4.3 (ASCII only; U+212A and U+017F are not letters).
pub fn find_beam_code(text: &str) -> Option<ShareSecret> {
    if text.is_empty() || text.encode_utf16().count() > 10_000 {
        return None;
    }
    let b = text.as_bytes();
    let is_b32 = |c: u8| c.is_ascii_alphabetic() || (b'2'..=b'7').contains(&c);
    const LENS: [usize; 5] = [5, 5, 5, 5, 6];
    'start: for i in 0..b.len() {
        if b.len() - i < 33 || !b[i..i + 3].eq_ignore_ascii_case(b"WN-") {
            continue;
        }
        if i > 0 && b[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let (mut p, mut chars) = (i + 3, Vec::with_capacity(26));
        for (g, &n) in LENS.iter().enumerate() {
            if g > 0 {
                if b[p] != b'-' {
                    continue 'start;
                }
                p += 1;
            }
            for _ in 0..n {
                if p >= b.len() || !is_b32(b[p]) {
                    continue 'start;
                }
                chars.push(b[p].to_ascii_uppercase());
                p += 1;
            }
        }
        if p < b.len() && b[p].is_ascii_alphanumeric() {
            continue;
        }
        let (mut acc, mut bits, mut out) = (0u32, 0u32, Vec::with_capacity(17));
        for c in chars {
            let v = if c.is_ascii_alphabetic() {
                c - b'A'
            } else {
                c - b'2' + 26
            };
            acc = (acc << 5 | v as u32) & 0xFFFF;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        return Some(ShareSecret::from_bytes(out[..16].try_into().expect("16")));
    }
    None
}

const MAX_MESSAGE: usize = 1_048_576;
const MAX_FRAMES: u64 = 1 << 48;

pub(crate) struct Half<T> {
    pub(crate) io: T,
    counter: u64,
}

/// F16: the encrypted channel of `formats-channel.md` 7 over any reader and writer. One lock per half: two sends
/// never interleave, two receives never interleave, a send and a receive run at once.
pub struct Channel<R, W> {
    key: Secret<32>,
    send_dir: u32,
    pub(crate) send: Mutex<Half<W>>,
    recv: Mutex<Half<R>>,
    send_closed: AtomicBool,
    recv_closed: AtomicBool,
}

fn nonce(dir: u32, counter: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..4].copy_from_slice(&dir.to_be_bytes());
    n[4..].copy_from_slice(&counter.to_be_bytes());
    n
}

impl<R: Read, W: Write> Channel<R, W> {
    /// Consumes the keys; the initiator sends with direction 1, the responder with 2.
    pub fn new(keys: ChannelKeys, role: Role, reader: R, writer: W) -> Self {
        Channel {
            key: keys.key,
            send_dir: if role == Role::Initiator { 1 } else { 2 },
            send: Mutex::new(Half {
                io: writer,
                counter: 0,
            }),
            recv: Mutex::new(Half {
                io: reader,
                counter: 0,
            }),
            send_closed: AtomicBool::new(false),
            recv_closed: AtomicBool::new(false),
        }
    }

    fn close_both(&self) {
        self.send_closed.store(true, Ordering::SeqCst);
        self.recv_closed.store(true, Ordering::SeqCst);
    }

    /// Sends one message of 0 to 1,048,576 bytes (7.2).
    pub fn send(&self, message: &[u8]) -> Result<(), CryptoError> {
        let mut half = self.send.lock().map_err(|_| CryptoError::Closed)?;
        if self.send_closed.load(Ordering::SeqCst) {
            return Err(CryptoError::Closed);
        }
        if message.len() > MAX_MESSAGE {
            return Err(CryptoError::TooLarge);
        }
        if half.counter >= MAX_FRAMES {
            self.send_closed.store(true, Ordering::SeqCst);
            return Err(CryptoError::Closed);
        }
        // From here the send has begun: any failure closes the direction for good (7.2 step 4).
        let counter = half.counter;
        half.counter += 1;
        let mut frame = Vec::with_capacity(message.len() + 20);
        frame.extend(((message.len() + 16) as i32).to_be_bytes());
        frame.extend(message);
        let tag = match prim::gcm_seal(
            self.key.expose(),
            &nonce(self.send_dir, counter),
            &[],
            &mut frame[4..],
        ) {
            Ok(t) => t,
            Err(e) => {
                self.send_closed.store(true, Ordering::SeqCst);
                return Err(e);
            }
        };
        frame.extend(tag);
        if half
            .io
            .write_all(&frame)
            .and_then(|_| half.io.flush())
            .is_err()
        {
            self.send_closed.store(true, Ordering::SeqCst);
            return Err(CryptoError::Io);
        }
        Ok(())
    }

    /// Receives one message (7.3).
    pub fn receive(&self) -> Result<Vec<u8>, CryptoError> {
        let mut half = self.recv.lock().map_err(|_| CryptoError::Closed)?;
        if self.recv_closed.load(Ordering::SeqCst) {
            return Err(CryptoError::Closed);
        }
        if half.counter >= MAX_FRAMES {
            self.close_both();
            return Err(CryptoError::Closed);
        }
        let mut head = [0u8; 4];
        if half.io.read_exact(&mut head).is_err() {
            self.recv_closed.store(true, Ordering::SeqCst);
            return Err(CryptoError::Io);
        }
        let f = i32::from_be_bytes(head);
        if !(16..=(MAX_MESSAGE as i32 + 16)).contains(&f) {
            self.close_both();
            return Err(CryptoError::BadFrame);
        }
        let mut body = vec![0u8; f as usize];
        if half.io.read_exact(&mut body).is_err() {
            self.recv_closed.store(true, Ordering::SeqCst);
            return Err(CryptoError::Io);
        }
        let split = body.len() - 16;
        let (data, tag) = body.split_at_mut(split);
        let dir = 3 - self.send_dir;
        match prim::gcm_open(self.key.expose(), &nonce(dir, half.counter), &[], tag, data) {
            Ok(true) => {
                half.counter += 1;
                body.truncate(split);
                Ok(body)
            }
            Ok(false) => {
                self.close_both();
                Err(CryptoError::BadFrame)
            }
            Err(e) => {
                self.close_both();
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn set_counters(&self, send: u64, recv: u64) {
        self.send.lock().unwrap().counter = send;
        self.recv.lock().unwrap().counter = recv;
    }
    #[cfg(test)]
    pub(crate) fn closed(&self) -> (bool, bool) {
        (
            self.send_closed.load(Ordering::SeqCst),
            self.recv_closed.load(Ordering::SeqCst),
        )
    }
}

/// The six-digit check code of a nearby exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckCode(u32);
impl CheckCode {
    pub fn number(self) -> u32 {
        self.0
    }
    /// Always six digits, leading zeros kept.
    pub fn text(self) -> String {
        format!("{:06}", self.0)
    }
}

/// F17: the nearby key exchange of `formats-channel.md` 6.
pub struct Nearby {
    d: Zeroizing<[u8; 32]>,
    own: [u8; 91],
    role: Role,
}

impl Nearby {
    /// A fresh key pair; gives the own 2 + 91 bytes to write first.
    pub fn start(role: Role) -> Result<(Nearby, [u8; 93]), CryptoError> {
        Self::start_with(prim::p256_generate()?, role)
    }

    pub(crate) fn start_with(
        d: Zeroizing<[u8; 32]>,
        role: Role,
    ) -> Result<(Nearby, [u8; 93]), CryptoError> {
        let point = prim::p256_public(&d).ok_or(CryptoError::Library)?;
        let mut own = [0u8; 91];
        own[..26].copy_from_slice(&SPKI_HEAD);
        own[26..].copy_from_slice(&point);
        let mut out = [0u8; 93];
        out[..2].copy_from_slice(&91u16.to_be_bytes());
        out[2..].copy_from_slice(&own);
        Ok((Nearby { d, own, role }, out))
    }

    /// Step 3: the peer's length must be 32 to 512 before its key is read.
    pub fn peer_length(their: [u8; 2]) -> Result<usize, CryptoError> {
        let l = u16::from_be_bytes(their) as usize;
        if (32..=512).contains(&l) {
            Ok(l)
        } else {
            Err(CryptoError::BadKey)
        }
    }

    /// Steps 4 to 8: the peer's L bytes; gives the channel keys (no token) and the check code.
    pub fn finish(self, their: &[u8]) -> Result<(ChannelKeys, CheckCode), CryptoError> {
        if their.len() != 91 || their[..26] != SPKI_HEAD || their[26] != 0x04 {
            return Err(CryptoError::BadKey);
        }
        let point: [u8; 65] = their[26..].try_into().expect("65");
        if !prim::p256_point_valid(&point) {
            return Err(CryptoError::BadKey);
        }
        let z = prim::p256_ecdh(&self.d, &point).ok_or(CryptoError::BadKey)?;
        let (first, second) = match self.role {
            Role::Initiator => (&self.own[..], their),
            Role::Responder => (their, &self.own[..]),
        };
        let t = Zeroizing::new(prim::sha256(&[first, second]));
        let key = prim::sha256(&[LAN_KEY, &z[..], &t[..]]);
        let sas = prim::sha256(&[&t[..], LAN_SAS]);
        let code = u32::from_be_bytes(sas[..4].try_into().expect("4")) % 1_000_000;
        Ok((
            ChannelKeys {
                key: Secret::from_bytes(key),
                token: None,
            },
            CheckCode(code),
        ))
    }
}

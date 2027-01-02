//! Pure chat functions of `chat.md` (where the code lives): cleaning and splitting a typed text (O1 steps 2 to 4)
//! and the GIF link (F1, `formats-neighbours.md` 8.1).

use crate::units;
use holm_base::text::{clusters, remove_unsafe};
use holm_base::url::Url;

/// Bytes of one message (`formats-notes.md` 4.2).
pub const MAX_BYTES: usize = 1500;
/// Line breaks of one message.
pub const MAX_BREAKS: usize = 40;

/// O1 step 2: the message rule of `formats-notes.md` 4.2 without its length limits; `None` when empty.
pub fn clean(text: &str) -> Option<String> {
    let t = remove_unsafe(text, true, true);
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// O1 step 4: the pieces of a cleaned text, in order. Empty pieces are dropped.
pub fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let mut end = 0;
        let mut breaks = 0;
        for c in clusters(rest) {
            let lf = c.matches('\n').count();
            if end + c.len() > MAX_BYTES || breaks + lf > MAX_BREAKS {
                break;
            }
            end += c.len();
            breaks += lf;
        }
        let cut = if end == rest.len() {
            end
        } else if end == 0 {
            // One cluster longer than a message: at most 500 UTF-16 units, never inside a surrogate pair.
            let mut n = 0;
            let mut e = 0;
            for ch in rest.chars() {
                if n + ch.len_utf16() > 500 {
                    break;
                }
                n += ch.len_utf16();
                e += ch.len_utf8();
            }
            e
        } else if breaks < MAX_BREAKS {
            let piece = &rest[..end];
            let half = units(piece) / 2;
            match piece.char_indices().rev().find(|(_, c)| c.is_whitespace()) {
                Some((i, c)) if units(&piece[..i + c.len_utf8()]) > half => i + c.len_utf8(),
                _ => end,
            }
        } else {
            end
        };
        let piece = rest[..cut].trim();
        if !piece.is_empty() {
            out.push(piece.to_owned());
        }
        rest = rest[cut..].trim();
    }
    out
}

/// The number of messages a typed text makes ("{n} messages" from 2 on).
pub fn parts(text: &str) -> usize {
    clean(text).map_or(0, |t| split(&t).len())
}

const HOSTS: [&str; 11] = [
    "media.giphy.com",
    "media0.giphy.com",
    "media1.giphy.com",
    "media2.giphy.com",
    "media3.giphy.com",
    "media4.giphy.com",
    "i.giphy.com",
    "media.tenor.com",
    "c.tenor.com",
    "media1.tenor.com",
    "media2.tenor.com",
];

fn basic(text: &str) -> Option<Url> {
    let t = text.trim();
    let n = units(t);
    if n == 0 || n > 600 || t.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let u = Url::parse(t)?;
    let ip = u.host.parse::<std::net::Ipv4Addr>().is_ok()
        || u.host
            .trim_end_matches('.')
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.');
    (u.scheme == "https" && u.port.is_none() && u.user.is_none() && !ip).then_some(u)
}

fn clean_form(u: &Url) -> Option<String> {
    let host = u.host.strip_suffix('.').unwrap_or(&u.host);
    if !HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host)) {
        return None;
    }
    let s = u.to_string();
    (units(&s) <= 600).then_some(s)
}

/// A received link (8.1 items 1 to 3): its clean form, or `None` (then it is plain text, never loaded).
pub fn gif_link(text: &str) -> Option<String> {
    clean_form(&basic(text)?)
}

/// A typed or pasted text (8.1, last paragraph): a GIF link, a GIPHY page turned into its picture link, or `None`.
pub fn typed_gif(text: &str) -> Option<String> {
    let u = basic(text)?;
    if u.host == "giphy.com" || u.host == "www.giphy.com" {
        if !u.path.starts_with("/gifs/") {
            return None;
        }
        let last = u.path.trim_end_matches('/').rsplit('/').next()?;
        let id = last.rsplit('-').next()?;
        let ok = (5..=39).contains(&units(id)) && id.bytes().all(|b| b.is_ascii_alphanumeric());
        return ok.then(|| format!("https://media.giphy.com/media/{id}/giphy.gif"));
    }
    clean_form(&u)
}

/// A GIF that passed the walk (`formats-neighbours.md` 8.2): the bytes a decoder may see and what the walk found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifWalk {
    pub width: u32,
    pub height: u32,
    pub pictures: usize,
    pub bytes: Vec<u8>,
}

/// Largest side of the canvas and of a picture.
const GIF_SIDE: u32 = 1024;
/// Pictures walked at most.
const GIF_PICTURES: usize = 1000;
/// Pixels over all pictures, and pictures × effective canvas.
const GIF_PIXELS: u64 = 40_000_000;

/// The structure walk of `formats-neighbours.md` 8.2, before any decoder; `None`: refused.
pub fn gif_walk(b: &[u8]) -> Option<GifWalk> {
    let u16at = |i: usize| u32::from(b[i]) | (u32::from(b[i + 1]) << 8);
    // Sub-blocks from `p`: the index after the zero length, or `None` when cut.
    let blocks = |mut p: usize| loop {
        let l = *b.get(p)? as usize;
        p += 1 + l;
        if l == 0 {
            return Some(p);
        }
    };
    if b.len() < 13 || !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return None;
    }
    let (cw, ch) = (u16at(6), u16at(8));
    if cw > GIF_SIDE || ch > GIF_SIDE {
        return None;
    }
    let mut p = 13;
    if b[10] & 0x80 != 0 {
        p += 3 << ((b[10] & 7) + 1);
        if p > b.len() {
            return None;
        }
    }
    let (mut good, mut end, mut clean) = (0usize, 0usize, false);
    let (mut area, mut right, mut bottom) = (0u64, 0u32, 0u32);
    while good < GIF_PICTURES {
        match b.get(p) {
            Some(0x3B) => {
                clean = true;
                break;
            }
            Some(0x21) if p + 1 < b.len() => match blocks(p + 2) {
                Some(n) => p = n,
                None => break,
            },
            Some(0x2C) if p + 10 < b.len() => {
                let (l, t, w, h, f) = (
                    u16at(p + 1),
                    u16at(p + 3),
                    u16at(p + 5),
                    u16at(p + 7),
                    b[p + 9],
                );
                if !(1..=GIF_SIDE).contains(&w)
                    || !(1..=GIF_SIDE).contains(&h)
                    || l + w > GIF_SIDE
                    || t + h > GIF_SIDE
                {
                    break;
                }
                let mut q = p + 10;
                if f & 0x80 != 0 {
                    q += 3 << ((f & 7) + 1);
                }
                if !matches!(b.get(q), Some(1..=11)) {
                    break;
                }
                let Some(n) = blocks(q + 1) else { break };
                let ew = if cw == 0 { right.max(l + w) } else { cw };
                let eh = if ch == 0 { bottom.max(t + h) } else { ch };
                let total = area + u64::from(w) * u64::from(h);
                if total > GIF_PIXELS
                    || (good as u64 + 1) * u64::from(ew) * u64::from(eh) > GIF_PIXELS
                {
                    break;
                }
                (area, right, bottom, good, end, p) = (total, ew, eh, good + 1, n, n);
            }
            _ => break,
        }
    }
    if good == 0 {
        return None;
    }
    let bytes = if clean {
        b.to_vec()
    } else {
        let mut v = b[..end].to_vec();
        v.push(0x3B);
        v
    };
    Some(GifWalk {
        width: right,
        height: bottom,
        pictures: good,
        bytes,
    })
}

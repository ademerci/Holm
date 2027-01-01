//! A small Deflate reader (RFC 1951) and CRC-32 for unpacking `Holm.exe`. Written here because the `zip` crate
//! brings `windows-sys` into this crate's tree, which `crates.md` forbids (see `docs/findings-pkg-2-8.md`).

use std::io::{Read, Write};

/// Why unpacking stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InflateError {
    /// The stream is not valid Deflate, or ends early.
    Data,
    /// More bytes than the limit would come out.
    TooLong,
    /// The writer failed.
    Write,
}

/// CRC-32 (ISO-HDLC), as the ZIP format uses it.
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Crc32(0xFFFF_FFFF)
    }
}

impl Crc32 {
    pub fn update(&mut self, bytes: &[u8]) {
        let mut c = self.0;
        for &b in bytes {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        self.0 = c;
    }
    pub fn finish(&self) -> u32 {
        !self.0
    }
}

struct Bits<R> {
    r: R,
    buf: [u8; 8192],
    pos: usize,
    len: usize,
    bit: u32,
    nbits: u32,
}

impl<R: Read> Bits<R> {
    fn byte(&mut self) -> Result<u8, InflateError> {
        if self.pos == self.len {
            self.len = self.r.read(&mut self.buf).map_err(|_| InflateError::Data)?;
            self.pos = 0;
            if self.len == 0 {
                return Err(InflateError::Data);
            }
        }
        self.pos += 1;
        Ok(self.buf[self.pos - 1])
    }
    fn need(&mut self, n: u32) -> Result<(), InflateError> {
        while self.nbits < n {
            self.bit |= (self.byte()? as u32) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }
    fn bits(&mut self, n: u32) -> Result<u32, InflateError> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let drop = self.nbits % 8;
        self.bit >>= drop;
        self.nbits -= drop;
    }
}

/// A canonical Huffman code: counts per length and symbols in code order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, InflateError> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut left: i32 = 1;
        for &c in &counts[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err(InflateError::Data);
            }
        }
        let mut offs = [0u16; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + counts[l];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }
    fn decode<R: Read>(&self, b: &mut Bits<R>) -> Result<u16, InflateError> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .copied()
                    .ok_or(InflateError::Data);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(InflateError::Data)
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const WINDOW: usize = 32 * 1024;

/// Output with a 32 KiB window, written out in pieces; counts and checks the length and the CRC.
struct Out<'a, W> {
    w: &'a mut W,
    buf: Vec<u8>,
    flushed: usize,
    total: u64,
    limit: u64,
    crc: Crc32,
}

impl<W: Write> Out<'_, W> {
    fn push(&mut self, b: u8) -> Result<(), InflateError> {
        self.total += 1;
        if self.total > self.limit {
            return Err(InflateError::TooLong);
        }
        self.buf.push(b);
        if self.buf.len() >= 4 * WINDOW {
            self.flush()?;
            let keep = self.buf.len() - WINDOW;
            self.buf.drain(..keep);
            self.flushed = self.buf.len();
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<(), InflateError> {
        let new = &self.buf[self.flushed..];
        self.crc.update(new);
        self.w.write_all(new).map_err(|_| InflateError::Write)?;
        self.flushed = self.buf.len();
        Ok(())
    }
    fn copy(&mut self, dist: usize, len: usize) -> Result<(), InflateError> {
        if dist > self.buf.len() {
            return Err(InflateError::Data);
        }
        for _ in 0..len {
            let b = self.buf[self.buf.len() - dist];
            self.push(b)?;
        }
        Ok(())
    }
}

fn fixed() -> (Huffman, Huffman) {
    let mut l = [0u8; 288];
    l[..144].fill(8);
    l[144..256].fill(9);
    l[256..280].fill(7);
    l[280..].fill(8);
    (
        Huffman::new(&l).expect("fixed code"),
        Huffman::new(&[5; 30]).expect("fixed code"),
    )
}

fn dynamic<R: Read>(b: &mut Bits<R>) -> Result<(Huffman, Huffman), InflateError> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = b.bits(5)? as usize + 257;
    let hdist = b.bits(5)? as usize + 1;
    let hclen = b.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(InflateError::Data);
    }
    let mut cl = [0u8; 19];
    for &i in &ORDER[..hclen] {
        cl[i] = b.bits(3)? as u8;
    }
    let clh = Huffman::new(&cl)?;
    let mut lengths = vec![0u8; hlit + hdist];
    let mut i = 0;
    while i < lengths.len() {
        let sym = clh.decode(b)?;
        let (val, rep) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                let prev = *lengths.get(i.wrapping_sub(1)).ok_or(InflateError::Data)?;
                (prev, 3 + b.bits(2)? as usize)
            }
            17 => (0, 3 + b.bits(3)? as usize),
            18 => (0, 11 + b.bits(7)? as usize),
            _ => return Err(InflateError::Data),
        };
        if i + rep > lengths.len() {
            return Err(InflateError::Data);
        }
        lengths[i..i + rep].fill(val);
        i += rep;
    }
    if lengths[256] == 0 {
        return Err(InflateError::Data);
    }
    Ok((
        Huffman::new(&lengths[..hlit])?,
        Huffman::new(&lengths[hlit..])?,
    ))
}

/// Unpacks a raw Deflate stream from `r` into `w`, at most `limit` bytes; returns the length and the CRC-32.
pub fn inflate<R: Read, W: Write>(r: R, w: &mut W, limit: u64) -> Result<(u64, u32), InflateError> {
    let mut b = Bits {
        r,
        buf: [0; 8192],
        pos: 0,
        len: 0,
        bit: 0,
        nbits: 0,
    };
    let mut out = Out {
        w,
        buf: Vec::with_capacity(4 * WINDOW + 1),
        flushed: 0,
        total: 0,
        limit,
        crc: Crc32::default(),
    };
    loop {
        let last = b.bits(1)?;
        match b.bits(2)? {
            0 => {
                b.align();
                let len = b.bits(16)?;
                let nlen = b.bits(16)?;
                if len != !nlen & 0xFFFF {
                    return Err(InflateError::Data);
                }
                for _ in 0..len {
                    let byte = b.bits(8)? as u8;
                    out.push(byte)?;
                }
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 { fixed() } else { dynamic(&mut b)? };
                loop {
                    let sym = lit.decode(&mut b)? as usize;
                    if sym < 256 {
                        out.push(sym as u8)?;
                    } else if sym == 256 {
                        break;
                    } else {
                        let i = sym - 257;
                        if i >= 29 {
                            return Err(InflateError::Data);
                        }
                        let len = LEN_BASE[i] as usize + b.bits(LEN_EXTRA[i] as u32)? as usize;
                        let d = dist.decode(&mut b)? as usize;
                        if d >= 30 {
                            return Err(InflateError::Data);
                        }
                        let dd = DIST_BASE[d] as usize + b.bits(DIST_EXTRA[d] as u32)? as usize;
                        out.copy(dd, len)?;
                    }
                }
            }
            _ => return Err(InflateError::Data),
        }
        if last == 1 {
            break;
        }
    }
    out.flush()?;
    Ok((out.total, out.crc.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_of_check_string() {
        let mut c = Crc32::default();
        c.update(b"123456789");
        assert_eq!(c.finish(), 0xCBF4_3926);
    }

    #[test]
    fn fixed_and_stored_blocks() {
        // "abcabcabcabc" with a back reference, made by zlib (raw Deflate, fixed code).
        let raw = [0x4B, 0x4C, 0x4A, 0x4E, 0x84, 0x21, 0x00];
        let mut v = Vec::new();
        let (n, _) = inflate(&raw[..], &mut v, 100).unwrap();
        assert_eq!((n, &v[..]), (12, &b"abcabcabcabc"[..]));
        // A stored block holding "hi".
        let stored = [0x01, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i'];
        let mut v = Vec::new();
        inflate(&stored[..], &mut v, 100).unwrap();
        assert_eq!(v, b"hi");
        assert_eq!(
            inflate(&stored[..], &mut Vec::new(), 1),
            Err(InflateError::TooLong)
        );
        assert_eq!(
            inflate(&stored[..5], &mut Vec::new(), 100),
            Err(InflateError::Data)
        );
    }

    #[test]
    fn dynamic_block() {
        // 40 times "Holm update test. " then the bytes 0 to 255, made by zlib level 9 (raw Deflate, dynamic code).
        let hex = "f3c8cfc955282d48492c495528492d2ed153f01815191519b2220c8c4ccc2cac6cec1c9c5cdc3cbc7cfc028242c222a262e2129252d232b272f20a8a4aca2aaa6aea1a9a5ada3aba7afa068646c626a666e6169656d636b676f60e8e4ece2eae6eee1e9e5ede3ebe7efe018141c121a161e1119151d131b171f1098949c929a969e9199959d939b979f9058545c525a565e5159555d535b575f50d8d4dcd2dad6ded1d9d5ddd3dbd7dfd13264e9a3c65eab4e93366ce9a3d67eebcf90b162e5abc64e9b2e52b56ae5abd66edbaf51b366edabc65ebb6ed3b76eedabd67efbefd070e1e3a7ce4e8b1e3274e9e3a7de6ecb9f3172e5eba7ce5eab5eb376edeba7de7eebdfb0f1e3e7afce4e9b3e72f5ebe7afde6edbbf71f3e7efafce5ebb7ef3f7efefafde7efbfff00";
        let raw: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let mut want = b"Holm update test. ".repeat(40);
        want.extend(0..=255u8);
        let mut v = Vec::new();
        let (n, crc) = inflate(&raw[..], &mut v, 10_000).unwrap();
        assert_eq!((n, crc), (976, 0x400F_1393));
        assert_eq!(v, want);
    }

    #[test]
    fn long_output_keeps_window() {
        // Stored blocks of 300 KiB, so the window is cut several times; a back copy needs no more than 32 KiB.
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut raw = Vec::new();
        let chunks: Vec<&[u8]> = data.chunks(65_535).collect();
        for (i, c) in chunks.iter().enumerate() {
            raw.push((i == chunks.len() - 1) as u8);
            raw.extend((c.len() as u16).to_le_bytes());
            raw.extend((!(c.len() as u16)).to_le_bytes());
            raw.extend(*c);
        }
        let mut v = Vec::new();
        let (n, crc) = inflate(&raw[..], &mut v, 1 << 20).unwrap();
        let mut c = Crc32::default();
        c.update(&data);
        assert_eq!((n, crc, v == data), (300_000, c.finish(), true));
    }
}

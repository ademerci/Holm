//! Pure-Rust ISO/IEC 18004 QR code encoder (Byte mode `0b0100`, ECC-M, Versions 1–6).
//!
//! Designed in-house for `PhoneShare` LAN URLs and short share codes with zero external QR
//! dependencies.

use std::io::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum QrError {
    #[error("QR payload must not be empty")]
    EmptyInput,
    #[error("QR payload length {len} bytes exceeds Version 6 ECC-M maximum of {max} bytes")]
    PayloadTooLong { len: usize, max: usize },
}

#[derive(Debug, Clone, Copy)]
struct VersionSpec {
    version: u8,
    size: usize,
    data_codewords: usize,
    ec_per_block: usize,
    blocks: usize,
    max_bytes: usize,
    remainder_bits: usize,
    align_center: Option<usize>,
}

const SPECS: [VersionSpec; 6] = [
    VersionSpec {
        version: 1,
        size: 21,
        data_codewords: 16,
        ec_per_block: 10,
        blocks: 1,
        max_bytes: 14,
        remainder_bits: 0,
        align_center: None,
    },
    VersionSpec {
        version: 2,
        size: 25,
        data_codewords: 28,
        ec_per_block: 16,
        blocks: 1,
        max_bytes: 26,
        remainder_bits: 7,
        align_center: Some(18),
    },
    VersionSpec {
        version: 3,
        size: 29,
        data_codewords: 44,
        ec_per_block: 26,
        blocks: 1,
        max_bytes: 42,
        remainder_bits: 7,
        align_center: Some(22),
    },
    VersionSpec {
        version: 4,
        size: 33,
        data_codewords: 64,
        ec_per_block: 18,
        blocks: 2,
        max_bytes: 62,
        remainder_bits: 7,
        align_center: Some(26),
    },
    VersionSpec {
        version: 5,
        size: 37,
        data_codewords: 86,
        ec_per_block: 24,
        blocks: 2,
        max_bytes: 84,
        remainder_bits: 7,
        align_center: Some(30),
    },
    VersionSpec {
        version: 6,
        size: 41,
        data_codewords: 108,
        ec_per_block: 16,
        blocks: 4,
        max_bytes: 106,
        remainder_bits: 7,
        align_center: Some(34),
    },
];

/// Max UTF-8/byte payload supported by Versions 1–6 at ECC-M.
pub const MAX_PAYLOAD_BYTES: usize = 106;

/// Precomputed 15-bit BCH(15,5) format strings for ECC-M (`0b00`) and masks `0..8`,
/// XORed with `0x5412`.
const FORMAT_BITS_M: [u16; 8] = [
    0x5412, 0x5125, 0x5E7C, 0x5B4B, 0x45F9, 0x40CE, 0x4F97, 0x4AA0,
];

/// Encoded QR code matrix (dark = `true`, light = `false`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    version: u8,
    size: usize,
    mask: u8,
    modules: Vec<bool>,
}

impl QrCode {
    pub fn encode_str(text: &str) -> Result<Self, QrError> {
        Self::encode(text.as_bytes())
    }

    pub fn encode(data: &[u8]) -> Result<Self, QrError> {
        if data.is_empty() {
            return Err(QrError::EmptyInput);
        }
        let spec = SPECS
            .iter()
            .find(|s| data.len() <= s.max_bytes)
            .copied()
            .ok_or(QrError::PayloadTooLong {
                len: data.len(),
                max: MAX_PAYLOAD_BYTES,
            })?;

        let data_cw = encode_byte_mode_codewords(data, spec.data_codewords);
        let interleaved = build_interleaved_codewords(&data_cw, spec);
        let bits = expand_codeword_bits(&interleaved, spec.remainder_bits);

        let mut base = vec![false; spec.size * spec.size];
        let mut reserved = vec![false; spec.size * spec.size];
        place_function_patterns(&mut base, &mut reserved, spec);

        let mut best_mask = 0u8;
        let mut best_modules = Vec::new();
        let mut best_penalty = u32::MAX;

        for mask in 0..8u8 {
            let mut grid = base.clone();
            place_data_bits(&mut grid, &reserved, &bits, spec.size, mask);
            place_format_info(&mut grid, spec.size, FORMAT_BITS_M[mask as usize]);
            let penalty = compute_penalty(&grid, spec.size);
            if penalty < best_penalty {
                best_penalty = penalty;
                best_mask = mask;
                best_modules = grid;
            }
        }

        Ok(Self {
            version: spec.version,
            size: spec.size,
            mask: best_mask,
            modules: best_modules,
        })
    }

    #[inline]
    pub const fn version(&self) -> u8 {
        self.version
    }

    #[inline]
    pub const fn size(&self) -> usize {
        self.size
    }

    #[inline]
    pub const fn mask(&self) -> u8 {
        self.mask
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.modules[y * self.size + x]
    }

    /// Renders the QR matrix with a `quiet_modules` border on each side into RGBA8888 pixels
    /// (`(width_px, height_px, rgba)`), using crisp integer nearest-neighbor scaling inside
    /// a square `target_px x target_px` canvas.
    pub fn to_rgba(
        &self,
        target_px: u32,
        quiet_modules: u32,
        fg: [u8; 4],
        bg: [u8; 4],
    ) -> (u32, u32, Vec<u8>) {
        let total_modules = self.size as u32 + quiet_modules.saturating_mul(2);
        let side = target_px.max(total_modules);
        let mut buf = vec![0u8; (side as usize) * (side as usize) * 4];
        for px in buf.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&bg);
        }

        let cell_px = (side / total_modules).max(1);
        let drawn_side = cell_px * total_modules;
        let offset = (side - drawn_side) / 2;
        let q = quiet_modules as i64;
        let m_size = self.size as i64;

        for py in 0..drawn_side {
            let my = (py / cell_px) as i64 - q;
            if my < 0 || my >= m_size {
                continue;
            }
            let out_y = (offset + py) as usize;
            for px in 0..drawn_side {
                let mx = (px / cell_px) as i64 - q;
                if mx < 0 || mx >= m_size {
                    continue;
                }
                if self.get(mx as usize, my as usize) {
                    let out_x = (offset + px) as usize;
                    let idx = (out_y * (side as usize) + out_x) * 4;
                    buf[idx..idx + 4].copy_from_slice(&fg);
                }
            }
        }

        (side, side, buf)
    }

    /// Encodes the QR matrix into an RGBA PNG image (`quiet_modules = 4` is ISO standard).
    pub fn to_png(&self, target_px: u32, quiet_modules: u32) -> Result<Vec<u8>, png::EncodingError> {
        let (w, h, rgba) = self.to_rgba(target_px, quiet_modules, [0, 0, 0, 255], [255, 255, 255, 255]);
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(Cursor::new(&mut out), w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&rgba)?;
        }
        Ok(out)
    }
}

fn encode_byte_mode_codewords(data: &[u8], data_codewords: usize) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::with_capacity(data_codewords * 8);
    // Byte mode indicator: 0b0100 (4 bits)
    push_bits(&mut bits, 0b0100, 4);
    // Character count indicator: 8 bits for versions 1..=9
    push_bits(&mut bits, data.len() as u32, 8);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }
    // Terminator (up to 4 zero bits)
    let capacity_bits = data_codewords * 8;
    let term = (capacity_bits - bits.len()).min(4);
    bits.resize(bits.len() + term, false);
    // Pad to byte boundary
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }

    let mut codewords = Vec::with_capacity(data_codewords);
    for chunk in bits.as_chunks::<8>().0 {
        let mut byte = 0u8;
        for (i, &bit) in chunk.iter().enumerate() {
            if bit {
                byte |= 1 << (7 - i);
            }
        }
        codewords.push(byte);
    }

    let pad_bytes = [0xECu8, 0x11u8];
    let mut pad_idx = 0usize;
    while codewords.len() < data_codewords {
        codewords.push(pad_bytes[pad_idx & 1]);
        pad_idx += 1;
    }
    codewords
}

#[inline]
fn push_bits(bits: &mut Vec<bool>, value: u32, count: usize) {
    for i in (0..count).rev() {
        bits.push(((value >> i) & 1) != 0);
    }
}

struct Gf256 {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Gf256 {
    const fn new() -> Self {
        let mut exp = [0u8; 512];
        let mut log = [0u8; 256];
        let mut x: u16 = 1;
        let mut i = 0usize;
        while i < 255 {
            exp[i] = x as u8;
            log[x as usize] = i as u8;
            x <<= 1;
            if (x & 0x100) != 0 {
                x ^= 0x11D;
            }
            i += 1;
        }
        let mut j = 255usize;
        while j < 512 {
            exp[j] = exp[j - 255];
            j += 1;
        }
        Self { exp, log }
    }

    #[inline]
    const fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }
}

const GF: Gf256 = Gf256::new();

fn rs_generator_poly(ec_len: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    for i in 0..ec_len {
        let factor = [1u8, GF.exp[i]];
        let mut next = vec![0u8; poly.len() + 1];
        for (p_idx, &p_coef) in poly.iter().enumerate() {
            for (f_idx, &f_coef) in factor.iter().enumerate() {
                next[p_idx + f_idx] ^= GF.mul(p_coef, f_coef);
            }
        }
        poly = next;
    }
    poly
}

fn rs_compute_ec(data: &[u8], ec_len: usize) -> Vec<u8> {
    let gen_poly = rs_generator_poly(ec_len);
    let mut work = vec![0u8; data.len() + ec_len];
    work[..data.len()].copy_from_slice(data);
    for i in 0..data.len() {
        let coef = work[i];
        if coef != 0 {
            for (j, &g) in gen_poly.iter().enumerate() {
                work[i + j] ^= GF.mul(g, coef);
            }
        }
    }
    work[data.len()..].to_vec()
}

fn build_interleaved_codewords(data_cw: &[u8], spec: VersionSpec) -> Vec<u8> {
    let block_data_len = spec.data_codewords / spec.blocks;
    debug_assert_eq!(spec.data_codewords % spec.blocks, 0);

    let mut data_blocks = Vec::with_capacity(spec.blocks);
    let mut ec_blocks = Vec::with_capacity(spec.blocks);
    for b in 0..spec.blocks {
        let start = b * block_data_len;
        let slice = &data_cw[start..start + block_data_len];
        data_blocks.push(slice);
        ec_blocks.push(rs_compute_ec(slice, spec.ec_per_block));
    }

    let mut out = Vec::with_capacity(spec.data_codewords + spec.blocks * spec.ec_per_block);
    for i in 0..block_data_len {
        for block in &data_blocks {
            out.push(block[i]);
        }
    }
    for i in 0..spec.ec_per_block {
        for ec in &ec_blocks {
            out.push(ec[i]);
        }
    }
    out
}

fn expand_codeword_bits(codewords: &[u8], remainder_bits: usize) -> Vec<bool> {
    let mut bits = Vec::with_capacity(codewords.len() * 8 + remainder_bits);
    for &b in codewords {
        push_bits(&mut bits, b as u32, 8);
    }
    bits.resize(bits.len() + remainder_bits, false);
    bits
}

#[inline]
fn set_reserved(grid: &mut [bool], reserved: &mut [bool], size: usize, x: usize, y: usize, val: bool) {
    let idx = y * size + x;
    grid[idx] = val;
    reserved[idx] = true;
}

fn place_finder(grid: &mut [bool], reserved: &mut [bool], size: usize, ox: usize, oy: usize) {
    // 7x7 finder + 1-module white separator around it (clamped inside matrix)
    for dy in -1i32..=7 {
        for dx in -1i32..=7 {
            let x = ox as i32 + dx;
            let y = oy as i32 + dy;
            if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                continue;
            }
            let in_finder = (0..=6).contains(&dx) && (0..=6).contains(&dy);
            let dark = if in_finder {
                dx == 0
                    || dx == 6
                    || dy == 0
                    || dy == 6
                    || ((2..=4).contains(&dx) && (2..=4).contains(&dy))
            } else {
                false
            };
            set_reserved(grid, reserved, size, x as usize, y as usize, dark);
        }
    }
}

fn place_alignment(grid: &mut [bool], reserved: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            let x = (cx as i32 + dx) as usize;
            let y = (cy as i32 + dy) as usize;
            let dist = dx.abs().max(dy.abs());
            let dark = dist == 0 || dist == 2;
            set_reserved(grid, reserved, size, x, y, dark);
        }
    }
}

fn place_function_patterns(grid: &mut [bool], reserved: &mut [bool], spec: VersionSpec) {
    let size = spec.size;
    // 3 finders + separators
    place_finder(grid, reserved, size, 0, 0);
    place_finder(grid, reserved, size, size - 7, 0);
    place_finder(grid, reserved, size, 0, size - 7);

    // Alignment pattern (Versions 2..=6 each have a single non-finder alignment at (c, c))
    if let Some(c) = spec.align_center {
        place_alignment(grid, reserved, size, c, c);
    }

    // Timing patterns (row 6 and col 6 between separators)
    for i in 8..(size - 8) {
        let dark = i % 2 == 0;
        set_reserved(grid, reserved, size, i, 6, dark);
        set_reserved(grid, reserved, size, 6, i, dark);
    }

    // Dark module at (8, 4 * version + 9)
    set_reserved(grid, reserved, size, 8, 4 * spec.version as usize + 9, true);

    // Reserve format information areas (actual bits written per mask)
    for i in 0..9 {
        if i != 6 {
            reserved[8 * size + i] = true;
            reserved[i * size + 8] = true;
        }
    }
    for i in 0..8 {
        reserved[8 * size + (size - 1 - i)] = true;
    }
    for i in 0..7 {
        reserved[(size - 1 - i) * size + 8] = true;
    }
}

#[inline]
fn mask_bit(mask: u8, col: usize, row: usize) -> bool {
    match mask {
        0 => (row + col).is_multiple_of(2),
        1 => row.is_multiple_of(2),
        2 => col.is_multiple_of(3),
        3 => (row + col).is_multiple_of(3),
        4 => (row / 2 + col / 3).is_multiple_of(2),
        5 => (row * col).is_multiple_of(2) && (row * col).is_multiple_of(3),
        6 => ((row * col) % 2 + (row * col) % 3).is_multiple_of(2),
        7 => ((row + col) % 2 + (row * col) % 3).is_multiple_of(2),
        _ => false,
    }
}

fn place_data_bits(grid: &mut [bool], reserved: &[bool], bits: &[bool], size: usize, mask: u8) {
    let mut bit_idx = 0usize;
    let mut upward = true;
    let mut col = size as isize - 1;

    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (col - dx) as usize;
                let idx = row * size + x;
                if !reserved[idx] {
                    let data_bit = bits.get(bit_idx).copied().unwrap_or(false);
                    grid[idx] = data_bit ^ mask_bit(mask, x, row);
                    bit_idx += 1;
                }
            }
        }
        col -= 2;
        upward = !upward;
    }
    debug_assert_eq!(bit_idx, bits.len());
}

fn place_format_info(grid: &mut [bool], size: usize, format: u16) {
    let bit = |pos: usize| ((format >> pos) & 1) != 0;

    // Copy 1: top-left around finder
    let copy1_coords = [
        (0, 8),
        (1, 8),
        (2, 8),
        (3, 8),
        (4, 8),
        (5, 8),
        (7, 8),
        (8, 8),
        (8, 7),
        (8, 5),
        (8, 4),
        (8, 3),
        (8, 2),
        (8, 1),
        (8, 0),
    ];
    for (i, &(x, y)) in copy1_coords.iter().enumerate() {
        grid[y * size + x] = bit(14 - i);
    }

    // Copy 2: bottom-left (bits 14..=8) and top-right (bits 7..=0)
    for i in 0..7 {
        grid[(size - 1 - i) * size + 8] = bit(14 - i);
    }
    for i in 0..8 {
        grid[8 * size + (size - 8 + i)] = bit(7 - i);
    }
}

fn compute_penalty(grid: &[bool], size: usize) -> u32 {
    let mut penalty = 0u32;

    // N1: 5+ consecutive same-color modules in rows and columns
    for y in 0..size {
        let mut run = 1u32;
        let mut prev = grid[y * size];
        for x in 1..size {
            let cur = grid[y * size + x];
            if cur == prev {
                run += 1;
            } else {
                if run >= 5 {
                    penalty += 3 + (run - 5);
                }
                prev = cur;
                run = 1;
            }
        }
        if run >= 5 {
            penalty += 3 + (run - 5);
        }
    }
    for x in 0..size {
        let mut run = 1u32;
        let mut prev = grid[x];
        for y in 1..size {
            let cur = grid[y * size + x];
            if cur == prev {
                run += 1;
            } else {
                if run >= 5 {
                    penalty += 3 + (run - 5);
                }
                prev = cur;
                run = 1;
            }
        }
        if run >= 5 {
            penalty += 3 + (run - 5);
        }
    }

    // N2: 2x2 blocks of same color
    for y in 0..(size - 1) {
        for x in 0..(size - 1) {
            let c = grid[y * size + x];
            if grid[y * size + x + 1] == c
                && grid[(y + 1) * size + x] == c
                && grid[(y + 1) * size + x + 1] == c
            {
                penalty += 3;
            }
        }
    }

    // N3: 1:1:3:1:1 finder-like pattern with 4-module light run on either side
    const PAT_A: [bool; 11] = [
        true, false, true, true, true, false, true, false, false, false, false,
    ];
    const PAT_B: [bool; 11] = [
        false, false, false, false, true, false, true, true, true, false, true,
    ];
    for y in 0..size {
        for x in 0..=size.saturating_sub(11) {
            let slice = &grid[y * size + x..y * size + x + 11];
            if slice == PAT_A || slice == PAT_B {
                penalty += 40;
            }
        }
    }
    for x in 0..size {
        for y in 0..=size.saturating_sub(11) {
            let mut match_a = true;
            let mut match_b = true;
            for k in 0..11 {
                let v = grid[(y + k) * size + x];
                if v != PAT_A[k] {
                    match_a = false;
                }
                if v != PAT_B[k] {
                    match_b = false;
                }
                if !match_a && !match_b {
                    break;
                }
            }
            if match_a || match_b {
                penalty += 40;
            }
        }
    }

    // N4: dark module percentage deviation from 50%
    let dark = grid.iter().filter(|&&b| b).count();
    let total = grid.len();
    let pct = (dark * 100) / total;
    let prev5 = (pct / 5) * 5;
    let next5 = prev5 + 5;
    let k = ((prev5 as i32 - 50).abs().min((next5 as i32 - 50).abs())) / 5;
    penalty += (k as u32) * 10;

    penalty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_finder_at(qr: &QrCode, ox: usize, oy: usize) {
        for dy in 0..7 {
            for dx in 0..7 {
                let expected = dx == 0
                    || dx == 6
                    || dy == 0
                    || dy == 6
                    || ((2..=4).contains(&dx) && (2..=4).contains(&dy));
                assert_eq!(
                    qr.get(ox + dx, oy + dy),
                    expected,
                    "finder mismatch at ({}, {}) for origin ({ox}, {oy})",
                    ox + dx,
                    oy + dy
                );
            }
        }
    }

    #[test]
    fn qr_versions_1_through_6_exact_capacities_and_error_boundaries() {
        assert_eq!(QrCode::encode(b""), Err(QrError::EmptyInput));
        assert_eq!(
            QrCode::encode(&[b'x'; 107]),
            Err(QrError::PayloadTooLong { len: 107, max: 106 })
        );

        let expected = [
            (1, 1, 21),
            (14, 1, 21),
            (15, 2, 25),
            (26, 2, 25),
            (27, 3, 29),
            (42, 3, 29),
            (43, 4, 33),
            (62, 4, 33),
            (63, 5, 37),
            (84, 5, 37),
            (85, 6, 41),
            (106, 6, 41),
        ];

        for (len, ver, size) in expected {
            let payload = vec![b'A'; len];
            let qr = QrCode::encode(&payload).expect("valid payload");
            assert_eq!(qr.version(), ver, "len={len}");
            assert_eq!(qr.size(), size, "len={len}");

            // 3 finders
            assert_finder_at(&qr, 0, 0);
            assert_finder_at(&qr, size - 7, 0);
            assert_finder_at(&qr, 0, size - 7);

            // Dark module
            assert!(qr.get(8, 4 * ver as usize + 9));

            // Timing patterns
            for i in 8..(size - 8) {
                assert_eq!(qr.get(i, 6), i % 2 == 0, "row timing at x={i}");
                assert_eq!(qr.get(6, i), i % 2 == 0, "col timing at y={i}");
            }

            // Alignment center for V2..=6
            if let Some(c) = SPECS[(ver - 1) as usize].align_center {
                assert!(qr.get(c, c), "alignment center at ({c}, {c})");
                assert!(!qr.get(c - 1, c), "alignment inner ring");
                assert!(qr.get(c - 2, c), "alignment outer ring");
            }

            // Format info BCH bits must match both copies
            let fmt_bits = FORMAT_BITS_M[qr.mask() as usize];
            assert_eq!(qr.get(0, 8), ((fmt_bits >> 14) & 1) != 0);
            assert_eq!(qr.get(8, size - 1), ((fmt_bits >> 14) & 1) != 0);
            assert_eq!(qr.get(8, 0), (fmt_bits & 1) != 0);
            assert_eq!(qr.get(size - 1, 8), (fmt_bits & 1) != 0);
        }
    }

    #[test]
    fn qr_phoneshare_url_encodes_and_renders_png_132px() {
        let url = "http://192.168.1.42:54321/abcdefghijklmnopqrstuv/";
        let qr = QrCode::encode_str(url).expect("PhoneShare URL fits V4");
        assert_eq!(qr.version(), 4);
        assert_eq!(qr.size(), 33);

        // PhoneView uses target_px = 132 with quiet_modules = 4 (41 total modules => cell=3px => 123px centered in 132px)
        let (w, h, rgba) = qr.to_rgba(132, 4, [0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!((w, h), (132, 132));
        assert_eq!(rgba.len(), 132 * 132 * 4);
        // Quiet zone corners must be white
        assert_eq!(&rgba[0..4], &[255, 255, 255, 255]);

        let png_bytes = qr.to_png(132, 4).expect("PNG encode");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let dec = png::Decoder::new(Cursor::new(&png_bytes));
        let reader = dec.read_info().expect("valid PNG header");
        assert_eq!(reader.info().width, 132);
        assert_eq!(reader.info().height, 132);
    }

    #[test]
    fn qr_bch_format_table_matches_exact_bch15_5_generator() {
        for (m, &expected) in FORMAT_BITS_M.iter().enumerate() {
            let mut rem = (m as u16) << 10;
            for b in (10..=14).rev() {
                if (rem >> b) & 1 != 0 {
                    rem ^= 0x537 << (b - 10);
                }
            }
            let computed = (((m as u16) << 10) | rem) ^ 0x5412;
            assert_eq!(computed, expected, "mask {m}");
        }
    }
}

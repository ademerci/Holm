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
    for &exp_i in GF.exp.iter().take(ec_len) {
        let factor = [1u8, exp_i];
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

// ---------------------------------------------------------------------------
// Pure-Rust ISO/IEC 18004 QR Code Decoder (Versions 1..=40, ECC L/M/Q/H)
// ---------------------------------------------------------------------------
// Built for `QrSnipWindow` so desktop 2FA / TOTP screen snips work offline with
// zero external QR dependencies.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EccLevel {
    M = 0,
    L = 1,
    H = 2,
    Q = 3,
}

impl EccLevel {
    fn from_format_bits(bits: u8) -> Self {
        match bits & 0x3 {
            0 => Self::M,
            1 => Self::L,
            2 => Self::H,
            _ => Self::Q,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct EcBlockSpec {
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data: usize,
    g2_blocks: usize,
    g2_data: usize,
}

const fn ecb(
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data: usize,
    g2_blocks: usize,
    g2_data: usize,
) -> EcBlockSpec {
    EcBlockSpec {
        ec_per_block,
        g1_blocks,
        g1_data,
        g2_blocks,
        g2_data,
    }
}

/// ISO/IEC 18004 Table 9 EC block structure for Versions 1..=40 across [M, L, H, Q].
/// Indexed as `EC_TABLE[version - 1][ecc_level as usize]`.
const EC_TABLE: [[EcBlockSpec; 4]; 40] = [
    // V1 (26 total)
    [ecb(10, 1, 16, 0, 0), ecb(7, 1, 19, 0, 0), ecb(17, 1, 9, 0, 0), ecb(13, 1, 13, 0, 0)],
    // V2 (44 total)
    [ecb(16, 1, 28, 0, 0), ecb(10, 1, 34, 0, 0), ecb(28, 1, 16, 0, 0), ecb(22, 1, 22, 0, 0)],
    // V3 (70 total)
    [ecb(26, 1, 44, 0, 0), ecb(15, 1, 55, 0, 0), ecb(22, 2, 13, 0, 0), ecb(18, 2, 17, 0, 0)],
    // V4 (100 total)
    [ecb(18, 2, 32, 0, 0), ecb(20, 1, 80, 0, 0), ecb(16, 4, 9, 0, 0), ecb(26, 2, 24, 0, 0)],
    // V5 (134 total)
    [ecb(24, 2, 43, 0, 0), ecb(26, 1, 108, 0, 0), ecb(22, 2, 11, 2, 12), ecb(18, 2, 15, 2, 16)],
    // V6 (172 total)
    [ecb(16, 4, 27, 0, 0), ecb(18, 2, 68, 0, 0), ecb(28, 4, 15, 0, 0), ecb(24, 4, 19, 0, 0)],
    // V7 (196 total)
    [ecb(18, 4, 31, 0, 0), ecb(20, 2, 78, 0, 0), ecb(26, 4, 13, 1, 14), ecb(18, 2, 14, 4, 15)],
    // V8 (242 total)
    [ecb(22, 2, 38, 2, 39), ecb(24, 2, 97, 0, 0), ecb(26, 4, 14, 2, 15), ecb(22, 4, 18, 2, 19)],
    // V9 (292 total)
    [ecb(22, 3, 36, 2, 37), ecb(30, 2, 116, 0, 0), ecb(24, 4, 12, 4, 13), ecb(20, 4, 16, 4, 17)],
    // V10 (346 total)
    [ecb(26, 4, 43, 1, 44), ecb(18, 2, 68, 2, 69), ecb(28, 6, 15, 2, 16), ecb(24, 6, 19, 2, 20)],
    // V11 (404 total)
    [ecb(30, 1, 50, 4, 51), ecb(20, 4, 81, 0, 0), ecb(24, 3, 12, 8, 13), ecb(28, 4, 22, 4, 23)],
    // V12 (466 total)
    [ecb(22, 6, 36, 2, 37), ecb(24, 2, 92, 2, 93), ecb(28, 7, 14, 4, 15), ecb(26, 4, 20, 6, 21)],
    // V13 (532 total)
    [ecb(22, 8, 37, 1, 38), ecb(26, 4, 107, 0, 0), ecb(22, 12, 11, 4, 12), ecb(24, 8, 20, 4, 21)],
    // V14 (581 total)
    [ecb(24, 4, 40, 5, 41), ecb(30, 3, 115, 1, 116), ecb(24, 11, 12, 5, 13), ecb(20, 11, 16, 5, 17)],
    // V15 (655 total)
    [ecb(24, 5, 41, 5, 42), ecb(22, 5, 87, 1, 88), ecb(24, 11, 12, 7, 13), ecb(30, 5, 24, 7, 25)],
    // V16 (733 total)
    [ecb(28, 7, 45, 3, 46), ecb(24, 5, 98, 1, 99), ecb(30, 3, 15, 13, 16), ecb(24, 15, 19, 2, 20)],
    // V17 (815 total)
    [ecb(28, 10, 46, 1, 47), ecb(28, 1, 107, 5, 108), ecb(28, 2, 14, 17, 15), ecb(28, 1, 22, 15, 23)],
    // V18 (901 total)
    [ecb(26, 9, 43, 4, 44), ecb(30, 5, 120, 1, 121), ecb(28, 2, 14, 19, 15), ecb(28, 17, 22, 1, 23)],
    // V19 (991 total)
    [ecb(26, 3, 44, 11, 45), ecb(28, 3, 113, 4, 114), ecb(26, 9, 13, 16, 14), ecb(26, 17, 21, 4, 22)],
    // V20 (1085 total)
    [ecb(26, 3, 41, 13, 42), ecb(28, 3, 107, 5, 108), ecb(28, 15, 15, 10, 16), ecb(30, 15, 24, 5, 25)],
    // V21 (1156 total)
    [ecb(26, 17, 42, 0, 0), ecb(28, 4, 116, 4, 117), ecb(30, 19, 16, 6, 17), ecb(28, 17, 22, 6, 23)],
    // V22 (1258 total)
    [ecb(28, 17, 46, 0, 0), ecb(28, 2, 111, 7, 112), ecb(24, 34, 13, 0, 0), ecb(30, 7, 24, 16, 25)],
    // V23 (1364 total)
    [ecb(28, 4, 47, 14, 48), ecb(30, 4, 121, 5, 122), ecb(30, 16, 15, 14, 16), ecb(30, 11, 24, 14, 25)],
    // V24 (1474 total)
    [ecb(28, 6, 45, 14, 46), ecb(30, 6, 117, 4, 118), ecb(30, 30, 16, 2, 17), ecb(30, 11, 24, 16, 25)],
    // V25 (1588 total)
    [ecb(28, 8, 47, 13, 48), ecb(26, 8, 106, 4, 107), ecb(30, 22, 15, 13, 16), ecb(30, 7, 24, 22, 25)],
    // V26 (1706 total)
    [ecb(28, 19, 46, 4, 47), ecb(28, 10, 114, 2, 115), ecb(30, 33, 16, 4, 17), ecb(28, 28, 22, 6, 23)],
    // V27 (1828 total)
    [ecb(28, 22, 45, 3, 46), ecb(30, 8, 122, 4, 123), ecb(30, 12, 15, 28, 16), ecb(30, 8, 23, 26, 24)],
    // V28 (1921 total)
    [ecb(28, 3, 45, 23, 46), ecb(30, 3, 117, 10, 118), ecb(30, 11, 15, 31, 16), ecb(30, 4, 24, 31, 25)],
    // V29 (2051 total)
    [ecb(28, 21, 45, 7, 46), ecb(30, 7, 116, 7, 117), ecb(30, 19, 15, 26, 16), ecb(30, 1, 23, 37, 24)],
    // V30 (2185 total)
    [ecb(28, 19, 47, 10, 48), ecb(30, 5, 115, 10, 116), ecb(30, 23, 15, 25, 16), ecb(30, 15, 24, 25, 25)],
    // V31 (2323 total)
    [ecb(28, 2, 46, 29, 47), ecb(30, 13, 115, 3, 116), ecb(30, 23, 15, 28, 16), ecb(30, 42, 24, 1, 25)],
    // V32 (2465 total)
    [ecb(28, 10, 46, 23, 47), ecb(30, 17, 115, 0, 0), ecb(30, 19, 15, 35, 16), ecb(30, 10, 24, 35, 25)],
    // V33 (2611 total)
    [ecb(28, 14, 46, 21, 47), ecb(30, 17, 115, 1, 116), ecb(30, 11, 15, 46, 16), ecb(30, 29, 24, 19, 25)],
    // V34 (2761 total)
    [ecb(28, 14, 46, 23, 47), ecb(30, 13, 115, 6, 116), ecb(30, 59, 16, 1, 17), ecb(30, 44, 24, 7, 25)],
    // V35 (2876 total)
    [ecb(28, 12, 47, 26, 48), ecb(30, 12, 121, 7, 122), ecb(30, 22, 15, 41, 16), ecb(30, 39, 24, 14, 25)],
    // V36 (3034 total)
    [ecb(28, 6, 47, 34, 48), ecb(30, 6, 121, 14, 122), ecb(30, 2, 15, 64, 16), ecb(30, 46, 24, 10, 25)],
    // V37 (3196 total)
    [ecb(28, 29, 46, 14, 47), ecb(30, 17, 122, 4, 123), ecb(30, 24, 15, 46, 16), ecb(30, 49, 24, 10, 25)],
    // V38 (3362 total)
    [ecb(28, 13, 46, 32, 47), ecb(30, 4, 122, 18, 123), ecb(30, 42, 15, 32, 16), ecb(30, 48, 24, 14, 25)],
    // V39 (3532 total)
    [ecb(28, 40, 47, 7, 48), ecb(30, 20, 117, 4, 118), ecb(30, 10, 15, 67, 16), ecb(30, 43, 24, 22, 25)],
    // V40 (3706 total)
    [ecb(28, 18, 47, 31, 48), ecb(30, 19, 118, 6, 119), ecb(30, 20, 15, 61, 16), ecb(30, 34, 24, 34, 25)],
];

const ALIGNMENT_COORDS: [&[usize]; 40] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
    &[6, 30, 54],
    &[6, 32, 58],
    &[6, 34, 62],
    &[6, 26, 46, 66],
    &[6, 26, 48, 70],
    &[6, 26, 50, 74],
    &[6, 30, 54, 78],
    &[6, 30, 56, 82],
    &[6, 30, 58, 86],
    &[6, 34, 62, 90],
    &[6, 28, 50, 72, 94],
    &[6, 26, 50, 74, 98],
    &[6, 30, 54, 78, 102],
    &[6, 28, 54, 80, 106],
    &[6, 32, 58, 84, 110],
    &[6, 30, 58, 86, 114],
    &[6, 34, 62, 90, 118],
    &[6, 26, 50, 74, 98, 122],
    &[6, 30, 54, 78, 102, 126],
    &[6, 26, 52, 78, 104, 130],
    &[6, 30, 56, 82, 108, 134],
    &[6, 34, 60, 86, 112, 138],
    &[6, 30, 58, 86, 114, 142],
    &[6, 34, 62, 90, 118, 146],
    &[6, 30, 54, 78, 102, 126, 150],
    &[6, 24, 50, 76, 102, 128, 154],
    &[6, 28, 54, 80, 106, 132, 158],
    &[6, 32, 58, 84, 110, 136, 162],
    &[6, 26, 54, 82, 110, 138, 166],
    &[6, 30, 58, 86, 114, 142, 170],
];

const ALPHANUMERIC_CHARS: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Decodes a QR code from a BGRA8 capture buffer (`width * height * 4` bytes).
pub fn decode_bgra(bgra: &[u8], width: usize, height: usize) -> Option<String> {
    let luma = luma_from_pixels(bgra, width, height, true)?;
    decode_luma(&luma, width, height)
}

/// Decodes a QR code from an RGBA8 pixel buffer (`width * height * 4` bytes).
pub fn decode_rgba(rgba: &[u8], width: usize, height: usize) -> Option<String> {
    let luma = luma_from_pixels(rgba, width, height, false)?;
    decode_luma(&luma, width, height)
}

fn luma_from_pixels(pixels: &[u8], width: usize, height: usize, is_bgra: bool) -> Option<Vec<u8>> {
    if width < 21 || height < 21 || pixels.len() < width.checked_mul(height)?.checked_mul(4)? {
        return None;
    }
    let mut luma = Vec::with_capacity(width * height);
    for px in pixels[..width * height * 4].as_chunks::<4>().0 {
        let (r, g, b) = if is_bgra {
            (px[2] as u32, px[1] as u32, px[0] as u32)
        } else {
            (px[0] as u32, px[1] as u32, px[2] as u32)
        };
        luma.push(((77 * r + 150 * g + 29 * b) >> 8) as u8);
    }
    Some(luma)
}

fn decode_luma(luma: &[u8], width: usize, height: usize) -> Option<String> {
    if width < 21 || height < 21 || luma.len() != width * height {
        return None;
    }
    let (dark_map, global_dark) = binarize_luma(luma, width, height);
    if let Some(decoded) = decode_binary_image(&dark_map, width, height) {
        return Some(decoded);
    }
    // Try global Otsu/mid threshold if block-adaptive struggled on solid/flat captures
    if let Some(decoded) = decode_binary_image(&global_dark, width, height) {
        return Some(decoded);
    }
    // Support dark-mode inverted QR codes (white modules on black background)
    let inverted: Vec<bool> = dark_map.iter().map(|&b| !b).collect();
    if let Some(decoded) = decode_binary_image(&inverted, width, height) {
        return Some(decoded);
    }
    let inverted_global: Vec<bool> = global_dark.iter().map(|&b| !b).collect();
    decode_binary_image(&inverted_global, width, height)
}

fn binarize_luma(luma: &[u8], width: usize, height: usize) -> (Vec<bool>, Vec<bool>) {
    // Global Otsu-like midpoint
    let mut min_v = 255u8;
    let mut max_v = 0u8;
    for &v in luma {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    let global_thresh = ((min_v as u16 + max_v as u16) / 2) as u8;
    let global_dark: Vec<bool> = luma.iter().map(|&v| v < global_thresh).collect();

    // Hybrid block adaptive binarizer (8x8 blocks with 5x5 block neighborhood smoothing)
    const BLK: usize = 8;
    let bw = width.div_ceil(BLK);
    let bh = height.div_ceil(BLK);
    let mut blk_thresh = vec![global_thresh; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let x0 = bx * BLK;
            let y0 = by * BLK;
            let x1 = (x0 + BLK).min(width);
            let y1 = (y0 + BLK).min(height);
            let mut bmin = 255u8;
            let mut bmax = 0u8;
            for y in y0..y1 {
                let row = &luma[y * width + x0..y * width + x1];
                for &v in row {
                    bmin = bmin.min(v);
                    bmax = bmax.max(v);
                }
            }
            let avg = if (bmax - bmin) > 24 {
                ((bmin as u16 + bmax as u16) / 2) as u8
            } else if bx > 0 && by > 0 {
                let nb = (blk_thresh[by * bw + (bx - 1)] as u16
                    + 2 * blk_thresh[(by - 1) * bw + bx] as u16
                    + blk_thresh[(by - 1) * bw + (bx - 1)] as u16)
                    / 4;
                if bmin < (nb as u8 / 2) {
                    bmin
                } else {
                    nb as u8
                }
            } else {
                global_thresh
            };
            blk_thresh[by * bw + bx] = avg;
        }
    }

    let mut adaptive = vec![false; width * height];
    for by in 0..bh {
        let sy0 = by.saturating_sub(2);
        let sy1 = (by + 2).min(bh - 1);
        for bx in 0..bw {
            let sx0 = bx.saturating_sub(2);
            let sx1 = (bx + 2).min(bw - 1);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for sy in sy0..=sy1 {
                for sx in sx0..=sx1 {
                    sum += blk_thresh[sy * bw + sx] as u32;
                    cnt += 1;
                }
            }
            let thresh = (sum / cnt.max(1)) as u8;
            let x0 = bx * BLK;
            let y0 = by * BLK;
            let x1 = (x0 + BLK).min(width);
            let y1 = (y0 + BLK).min(height);
            for y in y0..y1 {
                for x in x0..x1 {
                    adaptive[y * width + x] = luma[y * width + x] < thresh;
                }
            }
        }
    }

    (adaptive, global_dark)
}

#[derive(Debug, Clone, Copy)]
struct FinderCenter {
    x: f64,
    y: f64,
    module_size: f64,
    count: usize,
}

fn check_ratio_11311(counts: &[u32; 5]) -> Option<f64> {
    let total: u32 = counts.iter().sum();
    if total < 7 {
        return None;
    }
    let module = total as f64 / 7.0;
    let max_var = module * 0.55;
    if (counts[0] as f64 - module).abs() < max_var
        && (counts[1] as f64 - module).abs() < max_var
        && (counts[2] as f64 - 3.0 * module).abs() < 3.0 * max_var
        && (counts[3] as f64 - module).abs() < max_var
        && (counts[4] as f64 - module).abs() < max_var
    {
        Some(module)
    } else {
        None
    }
}

fn check_finder_vertical(
    dark: &[bool],
    width: usize,
    height: usize,
    cx: usize,
    start_y: usize,
    center_count: u32,
    max_total: u32,
) -> Option<(f64, f64)> {
    let mut counts = [0u32; 5];
    let mut y = start_y as isize;
    while y >= 0 && dark[y as usize * width + cx] {
        counts[2] += 1;
        y -= 1;
    }
    if y < 0 {
        return None;
    }
    while y >= 0 && !dark[y as usize * width + cx] && counts[1] <= center_count {
        counts[1] += 1;
        y -= 1;
    }
    if y < 0 || counts[1] > center_count {
        return None;
    }
    while y >= 0 && dark[y as usize * width + cx] && counts[0] <= center_count {
        counts[0] += 1;
        y -= 1;
    }
    if counts[0] > center_count {
        return None;
    }

    let mut y2 = start_y + 1;
    while y2 < height && dark[y2 * width + cx] {
        counts[2] += 1;
        y2 += 1;
    }
    if y2 == height {
        return None;
    }
    while y2 < height && !dark[y2 * width + cx] && counts[3] < center_count {
        counts[3] += 1;
        y2 += 1;
    }
    if y2 == height || counts[3] >= center_count {
        return None;
    }
    while y2 < height && dark[y2 * width + cx] && counts[4] < center_count {
        counts[4] += 1;
        y2 += 1;
    }
    if counts[4] >= center_count {
        return None;
    }
    let total: u32 = counts.iter().sum();
    if 5 * total.abs_diff(max_total) >= 2 * max_total {
        return None;
    }
    let module = check_ratio_11311(&counts)?;
    let center_y = (y2 - counts[4] as usize - counts[3] as usize) as f64 - (counts[2] as f64) * 0.5;
    Some((center_y, module))
}

fn check_finder_horizontal(
    dark: &[bool],
    width: usize,
    start_x: usize,
    cy: usize,
    center_count: u32,
    max_total: u32,
) -> Option<(f64, f64)> {
    let mut counts = [0u32; 5];
    let row = cy * width;
    let mut x = start_x as isize;
    while x >= 0 && dark[row + x as usize] {
        counts[2] += 1;
        x -= 1;
    }
    if x < 0 {
        return None;
    }
    while x >= 0 && !dark[row + x as usize] && counts[1] <= center_count {
        counts[1] += 1;
        x -= 1;
    }
    if x < 0 || counts[1] > center_count {
        return None;
    }
    while x >= 0 && dark[row + x as usize] && counts[0] <= center_count {
        counts[0] += 1;
        x -= 1;
    }
    if counts[0] > center_count {
        return None;
    }

    let mut x2 = start_x + 1;
    while x2 < width && dark[row + x2] {
        counts[2] += 1;
        x2 += 1;
    }
    if x2 == width {
        return None;
    }
    while x2 < width && !dark[row + x2] && counts[3] < center_count {
        counts[3] += 1;
        x2 += 1;
    }
    if x2 == width || counts[3] >= center_count {
        return None;
    }
    while x2 < width && dark[row + x2] && counts[4] < center_count {
        counts[4] += 1;
        x2 += 1;
    }
    if counts[4] >= center_count {
        return None;
    }
    let total: u32 = counts.iter().sum();
    if 5 * total.abs_diff(max_total) >= 2 * max_total {
        return None;
    }
    let module = check_ratio_11311(&counts)?;
    let center_x = (x2 - counts[4] as usize - counts[3] as usize) as f64 - (counts[2] as f64) * 0.5;
    Some((center_x, module))
}

fn find_finders(dark: &[bool], width: usize, height: usize) -> Vec<FinderCenter> {
    let mut candidates: Vec<FinderCenter> = Vec::new();
    let skip = (height / 140).clamp(1, 3);
    let mut y = skip.min(height - 1);
    while y < height {
        let mut counts = [0u32; 5];
        let mut state = 0usize;
        let row = y * width;
        for x in 0..width {
            if dark[row + x] {
                if (state & 1) == 1 {
                    state += 1;
                }
                counts[state] += 1;
            } else if (state & 1) == 0 {
                if state == 4 {
                    if let Some(m) = check_ratio_11311(&counts) {
                        let total: u32 = counts.iter().sum();
                        let cx = (x - counts[4] as usize - counts[3] as usize) as f64
                            - (counts[2] as f64) * 0.5;
                        let cxi = cx.round().clamp(0.0, (width - 1) as f64) as usize;
                        if let Some((cy, vm)) =
                            check_finder_vertical(dark, width, height, cxi, y, counts[2], total)
                        {
                            let cyi = cy.round().clamp(0.0, (height - 1) as f64) as usize;
                            if let Some((rcx, hm)) = check_finder_horizontal(
                                dark, width, cxi, cyi, counts[2], total,
                            ) {
                                let est = (m + vm + hm) / 3.0;
                                if let Some(existing) = candidates.iter_mut().find(|c| {
                                    (c.x - rcx).abs() <= est * 1.5
                                        && (c.y - cy).abs() <= est * 1.5
                                        && (c.module_size - est).abs() <= est.max(1.0)
                                }) {
                                    let n = existing.count as f64;
                                    existing.x = (existing.x * n + rcx) / (n + 1.0);
                                    existing.y = (existing.y * n + cy) / (n + 1.0);
                                    existing.module_size =
                                        (existing.module_size * n + est) / (n + 1.0);
                                    existing.count += 1;
                                } else {
                                    candidates.push(FinderCenter {
                                        x: rcx,
                                        y: cy,
                                        module_size: est,
                                        count: 1,
                                    });
                                }
                            }
                        }
                    }
                    counts[0] = counts[2];
                    counts[1] = counts[3];
                    counts[2] = counts[4];
                    counts[3] = 1;
                    counts[4] = 0;
                    state = 3;
                } else {
                    state += 1;
                    counts[state] += 1;
                }
            } else {
                counts[state] += 1;
            }
        }
        if let Some(_m) = check_ratio_11311(&counts) {
            let total: u32 = counts.iter().sum();
            let cx = (width - counts[4] as usize - counts[3] as usize) as f64
                - (counts[2] as f64) * 0.5;
            let cxi = cx.round().clamp(0.0, (width - 1) as f64) as usize;
            if let Some((cy, vm)) =
                check_finder_vertical(dark, width, height, cxi, y, counts[2], total)
            {
                let est = (_m + vm) * 0.5;
                if let Some(existing) = candidates.iter_mut().find(|c| {
                    (c.x - cx).abs() <= est * 1.5 && (c.y - cy).abs() <= est * 1.5
                }) {
                    let n = existing.count as f64;
                    existing.x = (existing.x * n + cx) / (n + 1.0);
                    existing.y = (existing.y * n + cy) / (n + 1.0);
                    existing.module_size = (existing.module_size * n + est) / (n + 1.0);
                    existing.count += 1;
                } else {
                    candidates.push(FinderCenter {
                        x: cx,
                        y: cy,
                        module_size: est,
                        count: 1,
                    });
                }
            }
        }
        y += skip;
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.count));
    candidates
}

fn order_three_finders(a: FinderCenter, b: FinderCenter, c: FinderCenter) -> (FinderCenter, FinderCenter, FinderCenter) {
    let dist2 = |p: FinderCenter, q: FinderCenter| (p.x - q.x).powi(2) + (p.y - q.y).powi(2);
    let dab = dist2(a, b);
    let dbc = dist2(b, c);
    let dca = dist2(c, a);
    // The vertex opposite the longest edge (hypotenuse) is TopLeft (TL)
    let (tl, p1, p2) = if dbc >= dab && dbc >= dca {
        (a, b, c)
    } else if dca >= dab && dca >= dbc {
        (b, a, c)
    } else {
        (c, a, b)
    };
    // Cross product of (p1 - tl) x (p2 - tl): in screen coords (y down),
    // TR - TL = (+x, 0) and BL - TL = (0, +y), so cross = (TR-TL)x(BL-TL) > 0.
    //Wait: (1, 0) x (0, 1) = 1*1 - 0*0 = +1 > 0 => p1 = TR, p2 = BL!
    let cross = (p1.x - tl.x) * (p2.y - tl.y) - (p1.y - tl.y) * (p2.x - tl.x);
    if cross >= 0.0 {
        (tl, p1, p2) // (TL, TR, BL)
    } else {
        (tl, p2, p1)
    }
}

fn find_alignment_center(
    dark: &[bool],
    width: usize,
    height: usize,
    est_x: f64,
    est_y: f64,
    module_size: f64,
) -> Option<(f64, f64)> {
    let radius = (module_size * 4.5).ceil() as isize;
    let cx0 = est_x.round() as isize;
    let cy0 = est_y.round() as isize;
    for dy in 0..=radius {
        let ys = [-dy, dy];
        let y_offsets = if dy == 0 { &ys[..1] } else { &ys[..] };
        for &sy in y_offsets {
            let y = cy0 + sy;
            if y < 0 || y >= height as isize {
                continue;
            }
            let x_start = (cx0 - radius).max(0) as usize;
            // An estimate left of the picture gives a negative end, which `as usize` would turn into a huge one.
            let x_end = (cx0 + radius).min(width as isize - 1);
            if x_end < 0 {
                continue;
            }
            let x_end = x_end as usize;
            let row = y as usize * width;
            let mut counts = [0u32; 3];
            let mut state = 0usize;
            for x in x_start..=x_end {
                let is_dark = dark[row + x];
                match state {
                    0 => {
                        if is_dark {
                            counts[0] += 1;
                        } else if counts[0] > 0 {
                            state = 1;
                            counts[1] = 1;
                        }
                    }
                    1 => {
                        if !is_dark {
                            counts[1] += 1;
                        } else {
                            state = 2;
                            counts[2] = 1;
                        }
                    }
                    2 => {
                        if is_dark {
                            counts[2] += 1;
                        } else if counts[2] > 0 {
                            let tot = (counts[0] + counts[1] + counts[2]) as f64;
                            let mod3 = tot / 3.0;
                            if (counts[0] as f64 - mod3).abs() < mod3 * 0.65
                                && (counts[1] as f64 - mod3).abs() < mod3 * 0.65
                                && (counts[2] as f64 - mod3).abs() < mod3 * 0.65
                                && (mod3 - module_size).abs() < module_size * 0.6
                            {
                                let found_x = x as f64 - counts[2] as f64 * 0.5;
                                // Vertical check at found_x.round()
                                let fx = found_x.round().clamp(0.0, (width - 1) as f64) as usize;
                                let mut up = 0u32;
                                let mut down = 0u32;
                                let mut yy = y;
                                while yy >= 0 && dark[yy as usize * width + fx] {
                                    up += 1;
                                    yy -= 1;
                                }
                                let mut yy2 = y + 1;
                                while yy2 < height as isize && dark[yy2 as usize * width + fx] {
                                    down += 1;
                                    yy2 += 1;
                                }
                                let center_h = (up + down) as f64;
                                if (center_h - module_size).abs() < module_size * 0.7 {
                                    let found_y = yy2 as f64 - center_h * 0.5;
                                    return Some((found_x, found_y));
                                }
                            }
                            counts[0] = counts[2];
                            counts[1] = 1;
                            counts[2] = 0;
                            state = 1;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

/// Solves 8x8 linear system for planar perspective homography mapping
/// unit/module coordinates `(u, v)` -> image pixel coordinates `(x, y)`.
fn compute_homography(src: [(f64, f64); 4], dst: [(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let (u, v) = src[i];
        let (x, y) = dst[i];
        a[2 * i] = [u, v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x, x];
        a[2 * i + 1] = [0.0, 0.0, 0.0, u, v, 1.0, -u * y, -v * y, y];
    }
    // Gaussian elimination with partial pivoting
    for col in 0..8 {
        let mut pivot = col;
        let mut max_val = a[col][col].abs();
        for (r, row) in a.iter().enumerate().skip(col + 1) {
            if row[col].abs() > max_val {
                max_val = row[col].abs();
                pivot = r;
            }
        }
        if max_val < 1e-10 {
            return None;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for item in a[col].iter_mut().skip(col) {
            *item /= div;
        }
        for r in 0..8 {
            if r != col {
                let factor = a[r][col];
                if factor.abs() > 1e-12 {
                    let (src_row, dst_row) = if r < col {
                        let (lo, hi) = a.split_at_mut(col);
                        (&hi[0], &mut lo[r])
                    } else {
                        let (lo, hi) = a.split_at_mut(r);
                        (&lo[col], &mut hi[0])
                    };
                    for (dst, src) in dst_row.iter_mut().zip(src_row.iter()).skip(col) {
                        *dst -= factor * *src;
                    }
                }
            }
        }
    }
    Some([
        a[0][8], a[1][8], a[2][8], a[3][8], a[4][8], a[5][8], a[6][8], a[7][8], 1.0,
    ])
}

#[inline]
fn apply_homography(h: &[f64; 9], u: f64, v: f64) -> (f64, f64) {
    let denom = h[6] * u + h[7] * v + h[8];
    if denom.abs() < 1e-12 {
        return (-1.0, -1.0);
    }
    (
        (h[0] * u + h[1] * v + h[2]) / denom,
        (h[3] * u + h[4] * v + h[5]) / denom,
    )
}

fn sample_grid(
    dark: &[bool],
    width: usize,
    height: usize,
    size: usize,
    h: &[f64; 9],
) -> Option<Vec<bool>> {
    let mut grid = vec![false; size * size];
    for row in 0..size {
        for col in 0..size {
            let (px, py) = apply_homography(h, col as f64 + 0.5, row as f64 + 0.5);
            let ix = px.floor() as isize;
            let iy = py.floor() as isize;
            if ix < 0 || iy < 0 || ix >= width as isize || iy >= height as isize {
                return None;
            }
            grid[row * size + col] = dark[iy as usize * width + ix as usize];
        }
    }
    Some(grid)
}

fn decode_binary_image(dark: &[bool], width: usize, height: usize) -> Option<String> {
    let finders = find_finders(dark, width, height);
    if finders.len() < 3 {
        return None;
    }

    // Try top-ranked triplets (usually finders[0..3], cap combinations to keep fast)
    let cap = finders.len().min(6);
    for i in 0..cap {
        for j in (i + 1)..cap {
            for k in (j + 1)..cap {
                let (tl, tr, bl) = order_three_finders(finders[i], finders[j], finders[k]);
                let avg_mod = (tl.module_size + tr.module_size + bl.module_size) / 3.0;
                if avg_mod < 0.7 {
                    continue;
                }
                let dist_tr = ((tr.x - tl.x).powi(2) + (tr.y - tl.y).powi(2)).sqrt();
                let dist_bl = ((bl.x - tl.x).powi(2) + (bl.y - tl.y).powi(2)).sqrt();
                let ratio = dist_tr / dist_bl.max(1.0);
                if !(0.65..=1.54).contains(&ratio) {
                    continue;
                }

                let raw_dim = ((dist_tr + dist_bl) * 0.5 / avg_mod).round() as isize + 7;
                let base_dim = (((raw_dim - 17 + 2) / 4) * 4 + 17).clamp(21, 177);

                for delta in [0isize, -4, 4] {
                    let size = (base_dim + delta).clamp(21, 177) as usize;
                    let version = (size - 17) / 4;
                    if !(1..=40).contains(&version) {
                        continue;
                    }
                    let align_pos = size as f64 - 6.5;
                    let affine_align_x = tr.x + bl.x - tl.x
                        - 3.0 * ((tr.x - tl.x) + (bl.x - tl.x)) / (size as f64 - 7.0);
                    let affine_align_y = tr.y + bl.y - tl.y
                        - 3.0 * ((tr.y - tl.y) + (bl.y - tl.y)) / (size as f64 - 7.0);

                    let br_target = if version >= 2 {
                        find_alignment_center(
                            dark,
                            width,
                            height,
                            affine_align_x,
                            affine_align_y,
                            avg_mod,
                        )
                    } else {
                        None
                    };

                    let src = [
                        (3.5, 3.5),
                        (size as f64 - 3.5, 3.5),
                        (3.5, size as f64 - 3.5),
                        if br_target.is_some() {
                            (align_pos, align_pos)
                        } else {
                            (size as f64 - 3.5, size as f64 - 3.5)
                        },
                    ];
                    let dst = [
                        (tl.x, tl.y),
                        (tr.x, tr.y),
                        (bl.x, bl.y),
                        br_target.unwrap_or((tr.x + bl.x - tl.x, tr.y + bl.y - tl.y)),
                    ];
                    if let Some(h) = compute_homography(src, dst)
                        && let Some(grid) = sample_grid(dark, width, height, size, &h)
                        && let Some(text) = decode_matrix(&grid, size)
                    {
                        return Some(text);
                    }
                }
            }
        }
    }
    None
}

fn encode_format_bch(raw_5bits: u16) -> u16 {
    let mut rem = raw_5bits << 10;
    for b in (10..=14).rev() {
        if (rem >> b) & 1 != 0 {
            rem ^= 0x537 << (b - 10);
        }
    }
    ((raw_5bits << 10) | rem) ^ 0x5412
}

fn decode_format_info(fmt1: u16, fmt2: u16) -> Option<(EccLevel, u8)> {
    let mut best_dist = u32::MAX;
    let mut best_raw = 0u8;
    for raw in 0..32u16 {
        let target = encode_format_bch(raw);
        let d1 = (fmt1 ^ target).count_ones();
        let d2 = (fmt2 ^ target).count_ones();
        let d = d1.min(d2);
        if d < best_dist {
            best_dist = d;
            best_raw = raw as u8;
        }
    }
    if best_dist <= 3 {
        Some((EccLevel::from_format_bits(best_raw >> 3), best_raw & 0x7))
    } else {
        None
    }
}

fn build_function_mask(version: usize, size: usize) -> Vec<bool> {
    let mut reserved = vec![false; size * size];
    let mut dummy = vec![false; size * size];
    // 3 finders + separators
    place_finder(&mut dummy, &mut reserved, size, 0, 0);
    place_finder(&mut dummy, &mut reserved, size, size - 7, 0);
    place_finder(&mut dummy, &mut reserved, size, 0, size - 7);

    // Alignment patterns
    let coords = ALIGNMENT_COORDS[version - 1];
    for &cy in coords {
        for &cx in coords {
            let overlaps_tl = cx <= 8 && cy <= 8;
            let overlaps_tr = cx >= size - 8 && cy <= 8;
            let overlaps_bl = cx <= 8 && cy >= size - 8;
            if !overlaps_tl && !overlaps_tr && !overlaps_bl {
                place_alignment(&mut dummy, &mut reserved, size, cx, cy);
            }
        }
    }

    // Timing patterns
    for i in 8..(size - 8) {
        reserved[6 * size + i] = true;
        reserved[i * size + 6] = true;
    }

    // Dark module
    reserved[(4 * version + 9) * size + 8] = true;

    // Format areas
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

    // Version info areas (Versions >= 7)
    if version >= 7 {
        for y in 0..6 {
            for x in 0..3 {
                reserved[y * size + (size - 11 + x)] = true;
                reserved[(size - 11 + x) * size + y] = true;
            }
        }
    }

    reserved
}

/// Decodes a QR boolean matrix (`dark = true`, `size x size`) for Versions 1..=40.
pub fn decode_matrix(grid: &[bool], size: usize) -> Option<String> {
    if size < 21 || !(size - 17).is_multiple_of(4) || grid.len() != size * size {
        return None;
    }
    let version = (size - 17) / 4;
    if !(1..=40).contains(&version) {
        return None;
    }

    // Extract both format information copies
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
    let mut fmt1 = 0u16;
    for &(x, y) in &copy1_coords {
        fmt1 = (fmt1 << 1) | (grid[y * size + x] as u16);
    }
    let mut fmt2 = 0u16;
    for i in 0..7 {
        fmt2 = (fmt2 << 1) | (grid[(size - 1 - i) * size + 8] as u16);
    }
    for i in 0..8 {
        fmt2 = (fmt2 << 1) | (grid[8 * size + (size - 8 + i)] as u16);
    }

    let (ecc, mask) = decode_format_info(fmt1, fmt2)?;
    let reserved = build_function_mask(version, size);

    // Read raw codewords in zigzag order, applying unmask
    let mut bits = Vec::with_capacity(size * size);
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
                    bits.push(grid[idx] ^ mask_bit(mask, x, row));
                }
            }
        }
        col -= 2;
        upward = !upward;
    }

    let spec = EC_TABLE[version - 1][ecc as usize];
    let total_cw = spec.g1_blocks * (spec.g1_data + spec.ec_per_block)
        + spec.g2_blocks * (spec.g2_data + spec.ec_per_block);
    if bits.len() < total_cw * 8 {
        return None;
    }

    let mut raw_cw = Vec::with_capacity(total_cw);
    for chunk in bits[..total_cw * 8].as_chunks::<8>().0 {
        let mut byte = 0u8;
        for &b in chunk {
            byte = (byte << 1) | (b as u8);
        }
        raw_cw.push(byte);
    }

    // De-interleave blocks
    let total_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(total_blocks);
    for _ in 0..spec.g1_blocks {
        blocks.push(vec![0u8; spec.g1_data + spec.ec_per_block]);
    }
    for _ in 0..spec.g2_blocks {
        blocks.push(vec![0u8; spec.g2_data + spec.ec_per_block]);
    }

    let max_data = if spec.g2_blocks > 0 {
        spec.g2_data
    } else {
        spec.g1_data
    };
    let mut idx = 0usize;
    for i in 0..max_data {
        for b in &mut blocks {
            let data_len = b.len() - spec.ec_per_block;
            if i < data_len {
                b[i] = raw_cw[idx];
                idx += 1;
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for b in &mut blocks {
            let data_len = b.len() - spec.ec_per_block;
            b[data_len + i] = raw_cw[idx];
            idx += 1;
        }
    }

    // RS error-correct each block and concatenate data codewords
    let mut data_stream = Vec::new();
    for b in &mut blocks {
        if !rs_correct(b, spec.ec_per_block) {
            return None;
        }
        let data_len = b.len() - spec.ec_per_block;
        data_stream.extend_from_slice(&b[..data_len]);
    }

    decode_data_codewords(&data_stream, version)
}

#[inline]
fn gf_div(a: u8, b: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    debug_assert_ne!(b, 0);
    GF.exp[255 + GF.log[a as usize] as usize - GF.log[b as usize] as usize]
}

fn poly_mul(a: &[u8], b: &[u8]) -> Vec<u8> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u8; a.len() + b.len() - 1];
    for (i, &ca) in a.iter().enumerate() {
        if ca != 0 {
            for (j, &cb) in b.iter().enumerate() {
                out[i + j] ^= GF.mul(ca, cb);
            }
        }
    }
    out
}

/// Corrects Reed-Solomon errors in place (up to `ec_len / 2` byte errors) over GF(256).
fn rs_correct(cw: &mut [u8], ec_len: usize) -> bool {
    let mut syndromes = vec![0u8; ec_len];
    let mut has_error = false;
    for (j, syn) in syndromes.iter_mut().enumerate() {
        let mut s = 0u8;
        let alpha_j = GF.exp[j];
        for &b in cw.iter() {
            s = GF.mul(s, alpha_j) ^ b;
        }
        if s != 0 {
            has_error = true;
        }
        *syn = s;
    }
    if !has_error {
        return true;
    }

    // Euclidean algorithm (Sugiyama) for key equation Omega(z) = Lambda(z)*S(z) mod z^ec_len
    let mut r_prev = vec![0u8; ec_len + 1];
    r_prev[ec_len] = 1;
    let mut r_cur = syndromes;
    while r_cur.last() == Some(&0) {
        r_cur.pop();
    }

    let mut t_prev = Vec::<u8>::new();
    let mut t_cur = vec![1u8];
    let threshold = ec_len / 2;

    while r_cur.len() > threshold {
        let mut rem = r_prev.clone();
        let mut q = vec![0u8; rem.len().saturating_sub(r_cur.len()) + 1];
        let lead_r = match r_cur.last().copied() {
            Some(v) if v != 0 => v,
            _ => return false,
        };
        while rem.len() >= r_cur.len() && !rem.is_empty() {
            let deg_diff = rem.len() - r_cur.len();
            let scale = gf_div(*rem.last().unwrap(), lead_r);
            q[deg_diff] ^= scale;
            for (i, &rc) in r_cur.iter().enumerate() {
                rem[i + deg_diff] ^= GF.mul(scale, rc);
            }
            while rem.last() == Some(&0) {
                rem.pop();
            }
        }
        let qt = poly_mul(&q, &t_cur);
        let max_t = t_prev.len().max(qt.len());
        let mut t_next = vec![0u8; max_t];
        for (i, &v) in t_prev.iter().enumerate() {
            t_next[i] ^= v;
        }
        for (i, &v) in qt.iter().enumerate() {
            t_next[i] ^= v;
        }
        while t_next.last() == Some(&0) {
            t_next.pop();
        }
        r_prev = r_cur;
        r_cur = rem;
        t_prev = t_cur;
        t_cur = t_next;
    }

    while t_cur.last() == Some(&0) {
        t_cur.pop();
    }
    if t_cur.is_empty() || t_cur[0] == 0 {
        return false;
    }
    let scale0 = t_cur[0];
    let lambda: Vec<u8> = t_cur.iter().map(|&c| gf_div(c, scale0)).collect();
    let omega: Vec<u8> = r_cur.iter().map(|&c| gf_div(c, scale0)).collect();
    let num_errors = lambda.len().saturating_sub(1);
    if num_errors == 0 || num_errors > threshold {
        return false;
    }

    // Chien search over codeword positions `idx in 0..cw.len()`, where position `idx`
    // has locator X = alpha^(n - 1 - idx), so z = X^-1 = alpha^(255 - ((n - 1 - idx) % 255)).
    let n = cw.len();
    let mut found_positions = Vec::with_capacity(num_errors);
    for idx in 0..n {
        let power = (n - 1 - idx) % 255;
        let z = if power == 0 { 1 } else { GF.exp[255 - power] };
        let mut val = 0u8;
        let mut z_pow = 1u8;
        for &c in &lambda {
            val ^= GF.mul(c, z_pow);
            z_pow = GF.mul(z_pow, z);
        }
        if val == 0 {
            found_positions.push((idx, z));
        }
    }
    if found_positions.len() != num_errors {
        return false;
    }

    // Forney magnitudes: Y = Omega(z) / (z * Lambda'(z)), where z * Lambda'(z) = sum_{i odd} lambda[i]*z^i
    for (idx, z) in found_positions {
        let mut num = 0u8;
        let mut z_pow = 1u8;
        for &c in &omega {
            num ^= GF.mul(c, z_pow);
            z_pow = GF.mul(z_pow, z);
        }
        let mut denom = 0u8;
        let mut z_pow = z;
        for i in (1..lambda.len()).step_by(2) {
            denom ^= GF.mul(lambda[i], z_pow);
            let z2 = GF.mul(z, z);
            z_pow = GF.mul(z_pow, z2);
        }
        if denom == 0 {
            return false;
        }
        let mag = gf_div(num, denom);
        cw[idx] ^= mag;
    }

    // Verify all syndromes are zero after correction
    for &alpha_j in GF.exp.iter().take(ec_len) {
        let mut s = 0u8;
        for &b in cw.iter() {
            s = GF.mul(s, alpha_j) ^ b;
        }
        if s != 0 {
            return false;
        }
    }
    true
}

struct BitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, bit_pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() * 8 - self.bit_pos
    }

    fn read_bits(&mut self, n: usize) -> Option<u32> {
        if n > 32 || self.remaining() < n {
            return None;
        }
        let mut out = 0u32;
        for _ in 0..n {
            let byte = self.bytes[self.bit_pos >> 3];
            let shift = 7 - (self.bit_pos & 7);
            out = (out << 1) | (((byte >> shift) & 1) as u32);
            self.bit_pos += 1;
        }
        Some(out)
    }
}

fn char_count_bits(version: usize, mode: u32) -> Option<usize> {
    let tier = match version {
        ..=9 => 0,
        10..=26 => 1,
        _ => 2,
    };
    match (mode, tier) {
        (0b0001, 0) => Some(10), // Numeric
        (0b0001, 1) => Some(12),
        (0b0001, _) => Some(14),
        (0b0010, 0) => Some(9), // Alphanumeric
        (0b0010, 1) => Some(11),
        (0b0010, _) => Some(13),
        (0b0100, 0) => Some(8), // Byte
        (0b0100, _) => Some(16),
        (0b1000, 0) => Some(8), // Kanji
        (0b1000, 1) => Some(10),
        (0b1000, _) => Some(12),
        _ => None,
    }
}

fn decode_data_codewords(data: &[u8], version: usize) -> Option<String> {
    let mut reader = BitReader::new(data);
    let mut out_bytes = Vec::new();
    while reader.remaining() >= 4 {
        let mode = reader.read_bits(4)?;
        match mode {
            0b0000 => break, // Terminator
            0b0001 => {
                // Numeric
                let cc_bits = char_count_bits(version, mode)?;
                let mut count = reader.read_bits(cc_bits)? as usize;
                while count >= 3 {
                    let v = reader.read_bits(10)?;
                    if v >= 1000 {
                        return None;
                    }
                    out_bytes.push(b'0' + (v / 100) as u8);
                    out_bytes.push(b'0' + ((v / 10) % 10) as u8);
                    out_bytes.push(b'0' + (v % 10) as u8);
                    count -= 3;
                }
                if count == 2 {
                    let v = reader.read_bits(7)?;
                    if v >= 100 {
                        return None;
                    }
                    out_bytes.push(b'0' + (v / 10) as u8);
                    out_bytes.push(b'0' + (v % 10) as u8);
                } else if count == 1 {
                    let v = reader.read_bits(4)?;
                    if v >= 10 {
                        return None;
                    }
                    out_bytes.push(b'0' + v as u8);
                }
            }
            0b0010 => {
                // Alphanumeric
                let cc_bits = char_count_bits(version, mode)?;
                let mut count = reader.read_bits(cc_bits)? as usize;
                while count >= 2 {
                    let v = reader.read_bits(11)? as usize;
                    if v >= 45 * 45 {
                        return None;
                    }
                    out_bytes.push(ALPHANUMERIC_CHARS[v / 45]);
                    out_bytes.push(ALPHANUMERIC_CHARS[v % 45]);
                    count -= 2;
                }
                if count == 1 {
                    let v = reader.read_bits(6)? as usize;
                    if v >= 45 {
                        return None;
                    }
                    out_bytes.push(ALPHANUMERIC_CHARS[v]);
                }
            }
            0b0100 => {
                // Byte mode
                let cc_bits = char_count_bits(version, mode)?;
                let count = reader.read_bits(cc_bits)? as usize;
                if reader.remaining() < count * 8 {
                    return None;
                }
                for _ in 0..count {
                    out_bytes.push(reader.read_bits(8)? as u8);
                }
            }
            0b0111 => {
                // ECI assignment: 1, 2, or 3 bytes
                let first = reader.read_bits(8)?;
                if (first & 0x80) == 0 {
                    // 1-byte ECI
                } else if (first & 0xC0) == 0x80 {
                    let _ = reader.read_bits(8)?;
                } else if (first & 0xE0) == 0xC0 {
                    let _ = reader.read_bits(16)?;
                } else {
                    return None;
                }
            }
            0b0011 => {
                // Structured append: 16 bits sequence + parity
                let _ = reader.read_bits(16)?;
            }
            0b0101 | 0b1001 => {
                // FNC1 markers carry no length bits here
            }
            _ => return None,
        }
    }
    if out_bytes.is_empty() {
        return None;
    }
    match String::from_utf8(out_bytes) {
        Ok(s) => Some(s),
        Err(err) => Some(err.into_bytes().into_iter().map(|b| b as char).collect()),
    }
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

    #[test]
    fn qr_ec_table_sums_match_available_codewords_across_v1_to_v40() {
        for version in 1..=40 {
            let size = 4 * version + 17;
            let reserved = build_function_mask(version, size);
            let free_bits = reserved.iter().filter(|&&r| !r).count();
            let avail_codewords = free_bits / 8;
            for (lvl_idx, spec) in EC_TABLE[version - 1].iter().enumerate() {
                let total = spec.g1_blocks * (spec.g1_data + spec.ec_per_block)
                    + spec.g2_blocks * (spec.g2_data + spec.ec_per_block);
                assert_eq!(
                    total, avail_codewords,
                    "EC_TABLE mismatch for V{version} lvl={lvl_idx}"
                );
            }
        }
    }

    #[test]
    fn qr_decode_roundtrip_versions_1_to_6_matrix_rgba_and_bgra() {
        let samples = [
            "HELLO",
            "123456789012345",
            "otpauth://totp/Holm:user@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Holm",
            "http://192.168.1.42:54321/abcdefghijklmnopqrstuv/",
            "otpauth://totp/ProviderName:alice.bob@company.org?secret=GEZDGNBVGY3TQOJQGEZDGNBV&digits=8&period=30",
        ];
        for text in samples {
            let qr = QrCode::encode_str(text).expect("encode");
            let qr_ref = &qr;
            let grid: Vec<bool> = (0..qr.size())
                .flat_map(|y| (0..qr.size()).map(move |x| qr_ref.get(x, y)))
                .collect();
            assert_eq!(
                decode_matrix(&grid, qr.size()).as_deref(),
                Some(text),
                "matrix decode for {text}"
            );

            let (w, h, rgba) = qr.to_rgba(180, 4, [12, 12, 14, 255], [248, 248, 250, 255]);
            let (w, h) = (w as usize, h as usize);
            assert_eq!(
                decode_rgba(&rgba, w, h).as_deref(),
                Some(text),
                "rgba decode for {text}"
            );

            // Convert RGBA -> BGRA
            let mut bgra = rgba.clone();
            for px in bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            assert_eq!(
                decode_bgra(&bgra, w, h).as_deref(),
                Some(text),
                "bgra decode for {text}"
            );
        }
    }

    #[test]
    fn qr_alignment_search_outside_the_picture_finds_nothing() {
        let dark = vec![true; 40 * 40];
        for (x, y) in [(-50.0, 39.0), (90.0, 39.0), (20.0, -50.0), (20.0, 90.0)] {
            assert_eq!(find_alignment_center(&dark, 40, 40, x, y, 3.0), None, "estimate at {x},{y}");
        }
    }

    #[test]
    fn qr_decode_handles_inverted_rotated_and_embedded_screenshots() {
        let payload = "otpauth://totp/GitHub:octocat?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let qr = QrCode::encode_str(payload).expect("encode");

        // 1. Dark-mode inverted QR (white modules on dark slate background)
        let (w, h, inv_bgra) = qr.to_rgba(164, 4, [240, 240, 245, 255], [18, 20, 26, 255]);
        assert_eq!(
            decode_bgra(&inv_bgra, w as usize, h as usize).as_deref(),
            Some(payload)
        );

        // 2. Rotated 90 deg CW & 180 deg
        let (rw, rh, norm_rgba) = qr.to_rgba(148, 4, [0, 0, 0, 255], [255, 255, 255, 255]);
        let (rw, rh) = (rw as usize, rh as usize);
        let mut rot90 = vec![255u8; rw * rh * 4];
        let mut rot180 = vec![255u8; rw * rh * 4];
        for y in 0..rh {
            for x in 0..rw {
                let s = (y * rw + x) * 4;
                let d90 = (x * rh + (rh - 1 - y)) * 4;
                rot90[d90..d90 + 4].copy_from_slice(&norm_rgba[s..s + 4]);
                let d180 = ((rh - 1 - y) * rw + (rw - 1 - x)) * 4;
                rot180[d180..d180 + 4].copy_from_slice(&norm_rgba[s..s + 4]);
            }
        }
        assert_eq!(decode_bgra(&rot90, rh, rw).as_deref(), Some(payload));
        assert_eq!(decode_bgra(&rot180, rw, rh).as_deref(), Some(payload));

        // 3. Embedded off-center inside a 400x300 gray desktop capture
        let bg_w = 400usize;
        let bg_h = 300usize;
        let mut screen = vec![0u8; bg_w * bg_h * 4];
        for px in screen.as_chunks_mut::<4>().0 {
            px[0] = 210;
            px[1] = 205;
            px[2] = 200;
            px[3] = 255;
        }
        let ox = 117usize;
        let oy = 63usize;
        for y in 0..rh {
            for x in 0..rw {
                let s = (y * rw + x) * 4;
                let d = ((oy + y) * bg_w + (ox + x)) * 4;
                screen[d..d + 4].copy_from_slice(&norm_rgba[s..s + 4]);
            }
        }
        assert_eq!(decode_bgra(&screen, bg_w, bg_h).as_deref(), Some(payload));
    }

    #[test]
    fn qr_decode_reed_solomon_recovers_corrupted_modules_and_format_bits() {
        let payload = "otpauth://totp/RS:Test?secret=MFRGGZDFMZTWQ2LK";
        let qr = QrCode::encode_str(payload).expect("encode");
        let size = qr.size();
        let qr_ref = &qr;
        let mut grid: Vec<bool> = (0..size)
            .flat_map(|y| (0..size).map(move |x| qr_ref.get(x, y)))
            .collect();

        // Corrupt 1 format bit in copy1 and flip 4 separated data modules (well inside V4/V5 ECC-M)
        grid[8 * size + 1] ^= true;
        for offset in [0usize, 1, 2] {
            let x = size - 1 - offset;
            let y = size - 9 - offset * 3;
            grid[y * size + x] ^= true;
        }

        assert_eq!(decode_matrix(&grid, size).as_deref(), Some(payload));
    }
}

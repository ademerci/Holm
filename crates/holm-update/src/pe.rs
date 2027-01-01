//! Our own reader of the program header and the version resource (`formats-update.md` 2.5 and 4; `update.md` C.7).
//! No crate and no system call, so it runs on both systems. Every offset is checked before it is used.

use std::io::{Read, Seek, SeekFrom};

use crate::package::PackageRule;
use crate::version::Version;

/// What the reader found in a program that passed the header checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramInfo {
    /// `VS_FIXEDFILEINFO` as four numbers.
    pub file_version: [u16; 4],
    /// `ProductName` of block `040904B0`, if present.
    pub product_name: Option<String>,
    /// `FileVersion` text of the same block, if present.
    pub file_version_text: Option<String>,
}

/// Largest version resource (4).
pub const MAX_VERSION_RESOURCE: u32 = 65_535;

struct File<'a, R> {
    r: &'a mut R,
    len: u64,
}

impl<R: Read + Seek> File<'_, R> {
    fn bytes(&mut self, at: u64, n: usize) -> Result<Vec<u8>, PackageRule> {
        if at.checked_add(n as u64).is_none_or(|e| e > self.len) {
            return Err(PackageRule::Header);
        }
        self.r
            .seek(SeekFrom::Start(at))
            .map_err(|_| PackageRule::Header)?;
        let mut b = vec![0; n];
        self.r.read_exact(&mut b).map_err(|_| PackageRule::Header)?;
        Ok(b)
    }
    fn u16(&mut self, at: u64) -> Result<u16, PackageRule> {
        let b = self.bytes(at, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self, at: u64) -> Result<u32, PackageRule> {
        let b = self.bytes(at, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

struct Section {
    va: u32,
    raw_size: u32,
    raw_ptr: u32,
}

fn to_offset(sections: &[Section], a: u32) -> Option<u64> {
    sections
        .iter()
        .find(|s| s.va <= a && (a as u64) < s.va as u64 + s.raw_size as u64)
        .map(|s| s.raw_ptr as u64 + (a - s.va) as u64)
}

/// Reads and checks the program (step 9): header, then the one version resource.
pub fn read_program<R: Read + Seek>(r: &mut R) -> Result<ProgramInfo, PackageRule> {
    let len = r.seek(SeekFrom::End(0)).map_err(|_| PackageRule::Header)?;
    let mut f = File { r, len };
    if f.bytes(0, 2)? != b"MZ" {
        return Err(PackageRule::Header);
    }
    let p = f.u32(0x3C)? as u64;
    if f.bytes(p, 4)? != b"PE\0\0" {
        return Err(PackageRule::Header);
    }
    let machine = f.u16(p + 4)?;
    let sections_n = f.u16(p + 6)?;
    let opt_size = f.u16(p + 20)? as u64;
    let characteristics = f.u16(p + 22)?;
    let opt = p + 24;
    if machine != 0x8664 || characteristics & 0x2000 != 0 || opt_size < 136 {
        return Err(PackageRule::Header);
    }
    if f.u16(opt)? != 0x20B || f.u16(opt + 68)? != 2 || f.u32(opt + 108)? < 3 {
        return Err(PackageRule::Header);
    }
    let res_rva = f.u32(opt + 128)?;
    let res_size = f.u32(opt + 132)?;
    let mut sections = Vec::new();
    for i in 0..sections_n as u64 {
        let s = opt + opt_size + 40 * i;
        sections.push(Section {
            va: f.u32(s + 12)?,
            raw_size: f.u32(s + 16)?,
            raw_ptr: f.u32(s + 20)?,
        });
    }
    let v = PackageRule::Version;
    if res_rva == 0 || res_size < 16 {
        return Err(v);
    }
    let root = to_offset(&sections, res_rva).ok_or(v)?;
    // The tree: every offset counts from its start and stays inside `res_size`.
    let dir = |f: &mut File<R>, off: u32| -> Result<Vec<(u32, u32)>, PackageRule> {
        if off as u64 + 16 > res_size as u64 {
            return Err(v);
        }
        let named = f.u16(root + off as u64 + 12).map_err(|_| v)? as u64;
        let ids = f.u16(root + off as u64 + 14).map_err(|_| v)? as u64;
        let n = named + ids;
        if off as u64 + 16 + 8 * n > res_size as u64 {
            return Err(v);
        }
        let raw = f
            .bytes(root + off as u64 + 16, 8 * n as usize)
            .map_err(|_| v)?;
        Ok(raw
            .chunks(8)
            .map(|c| {
                (
                    u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
                )
            })
            .collect())
    };
    const SUB: u32 = 0x8000_0000;
    let mut data_entries = Vec::new();
    for (ty, off1) in dir(&mut f, 0)? {
        if ty != 16 {
            continue;
        }
        if off1 & SUB == 0 {
            return Err(v);
        }
        for (_, off2) in dir(&mut f, off1 & !SUB)? {
            if off2 & SUB == 0 {
                return Err(v);
            }
            for (_, off3) in dir(&mut f, off2 & !SUB)? {
                // A fourth level is refused (P7).
                if off3 & SUB != 0 {
                    return Err(v);
                }
                data_entries.push(off3);
            }
        }
    }
    // Exactly one version resource in one language (P5).
    let [entry] = data_entries[..] else {
        return Err(v);
    };
    if entry as u64 + 16 > res_size as u64 {
        return Err(v);
    }
    let data_rva = f.u32(root + entry as u64).map_err(|_| v)?;
    let data_size = f.u32(root + entry as u64 + 4).map_err(|_| v)?;
    if data_size > MAX_VERSION_RESOURCE || data_size == 0 {
        return Err(v);
    }
    // P9: the data must lie in a section, all of it.
    let data_off = to_offset(&sections, data_rva).ok_or(v)?;
    let end_ok = to_offset(&sections, data_rva + data_size - 1)
        .is_some_and(|e| e == data_off + data_size as u64 - 1);
    if !end_ok {
        return Err(v);
    }
    let res = f.bytes(data_off, data_size as usize).map_err(|_| v)?;
    parse_version_info(&res)
}

/// One record of the version resource.
struct Rec<'a> {
    key: Vec<u16>,
    value: &'a [u8],
    value_start: usize,
    children: (usize, usize),
    kind: u16,
    value_len: usize,
}

fn align4(x: usize) -> usize {
    (x + 3) & !3
}

fn rec(b: &[u8], start: usize, limit: usize) -> Option<Rec<'_>> {
    let len = u16::from_le_bytes(b.get(start..start + 2)?.try_into().ok()?) as usize;
    let value_len = u16::from_le_bytes(b.get(start + 2..start + 4)?.try_into().ok()?) as usize;
    let kind = u16::from_le_bytes(b.get(start + 4..start + 6)?.try_into().ok()?);
    let end = start + len;
    if len < 6 || end > limit {
        return None;
    }
    let mut key = Vec::new();
    let mut i = start + 6;
    loop {
        if i + 2 > end {
            return None;
        }
        let u = u16::from_le_bytes([b[i], b[i + 1]]);
        i += 2;
        if u == 0 {
            break;
        }
        key.push(u);
    }
    let value_start = align4(i).min(end);
    // Binary values are counted in bytes, text in UTF-16 units.
    let value_bytes = if kind == 1 { value_len * 2 } else { value_len };
    let children_start = align4(value_start + value_bytes).min(end);
    Some(Rec {
        key,
        value: &b[value_start..end],
        value_start,
        children: (children_start, end),
        kind,
        value_len,
    })
}

fn children(b: &[u8], (mut at, end): (usize, usize)) -> Option<Vec<Rec<'_>>> {
    let mut out = Vec::new();
    while at < end {
        // A padding tail shorter than a record ends the list.
        if end - at < 6 {
            break;
        }
        let r = rec(b, at, end)?;
        at = align4(r.children.1);
        out.push(r);
    }
    Some(out)
}

fn key_is(r: &Rec, text: &str) -> bool {
    r.key.iter().copied().eq(text.encode_utf16())
}

/// A string's text: to its first U+0000 or the end of its record; the stated length is not trusted (2.5).
fn string_value(r: &Rec) -> String {
    let units: Vec<u16> = r
        .value
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn parse_version_info(b: &[u8]) -> Result<ProgramInfo, PackageRule> {
    let v = PackageRule::Version;
    let root = rec(b, 0, b.len()).ok_or(v)?;
    if !key_is(&root, "VS_VERSION_INFO") || root.value_len < 52 || root.value.len() < 52 {
        return Err(v);
    }
    let fixed = &b[root.value_start..root.value_start + 52];
    let word = |i: usize| u32::from_le_bytes([fixed[i], fixed[i + 1], fixed[i + 2], fixed[i + 3]]);
    if word(0) != 0xFEEF_04BD {
        return Err(v);
    }
    let (ms, ls) = (word(8), word(12));
    let file_version = [(ms >> 16) as u16, ms as u16, (ls >> 16) as u16, ls as u16];
    let mut product_name = None;
    let mut file_version_text = None;
    for child in children(b, root.children).ok_or(v)? {
        if !key_is(&child, "StringFileInfo") {
            continue;
        }
        for table in children(b, child.children).ok_or(v)? {
            let name = String::from_utf16_lossy(&table.key);
            if !name.eq_ignore_ascii_case("040904B0") {
                continue;
            }
            for s in children(b, table.children).ok_or(v)? {
                let _ = s.kind;
                if key_is(&s, "ProductName") {
                    product_name = Some(string_value(&s));
                } else if key_is(&s, "FileVersion") {
                    file_version_text = Some(string_value(&s));
                }
            }
        }
    }
    Ok(ProgramInfo {
        file_version,
        product_name,
        file_version_text,
    })
}

/// Step 9 against the offer's version: header (already in [`read_program`]), file version, then `ProductName`.
pub fn check_program<R: Read + Seek>(
    r: &mut R,
    version: Version,
) -> Result<ProgramInfo, PackageRule> {
    let info = read_program(r)?;
    let want = version.0;
    if want.iter().any(|&p| p > 65535)
        || info
            .file_version
            .iter()
            .zip(want)
            .any(|(&a, b)| a as u32 != b)
    {
        return Err(PackageRule::Version);
    }
    let named = info.product_name.as_deref() == Some("Holm");
    let has_version = info
        .file_version_text
        .as_deref()
        .is_some_and(|t| !t.is_empty());
    if !named || !has_version {
        return Err(PackageRule::ProductName);
    }
    Ok(info)
}

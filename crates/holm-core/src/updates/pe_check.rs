use std::fmt;
use std::fs;
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VersionTuple {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    pub revision: u32,
}

impl VersionTuple {
    pub const fn new(major: u32, minor: u32, build: u32, revision: u32) -> Self {
        Self {
            major,
            minor,
            build,
            revision,
        }
    }

    /// Parses `"1.2.3"` or `"1.2.3.4"` (optionally prefixed with `'v'`), normalizing missing
    /// build/revision parts to `0`.
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        if s.is_empty() {
            return None;
        }
        let parts: Vec<&str> = s.split('.').collect();
        if !(2..=4).contains(&parts.len()) {
            return None;
        }
        let mut nums = [0u32; 4];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            nums[i] = part.parse().ok()?;
        }
        Some(Self::new(nums[0], nums[1], nums[2], nums[3]))
    }

    /// Parses strict stable release tag (`v?X.Y.Z(.W)?`).
    pub fn parse_stable_tag(tag: &str) -> Option<Self> {
        let s = tag.strip_prefix('v').unwrap_or(tag);
        let parts: Vec<&str> = s.split('.').collect();
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        let mut nums = [0u32; 4];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            nums[i] = part.parse().ok()?;
        }
        Some(Self::new(nums[0], nums[1], nums[2], nums[3]))
    }
}

impl fmt::Display for VersionTuple {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}.{}.{}",
            self.major, self.minor, self.build, self.revision
        )
    }
}

#[derive(Debug, Error)]
pub enum PeError {
    #[error("The update is not a Windows x64 application.")]
    NotWin64Gui,
    #[error("The executable does not match the advertised Holm version.")]
    VersionOrProductMismatch,
    #[error("I/O error reading executable: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeInfo {
    pub file_version: VersionTuple,
    pub product_name: Option<String>,
}

const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_DLL: u16 = 0x2000;
const PE32_PLUS_MAGIC: u16 = 0x020B;
const IMAGE_SUBSYSTEM_WINDOWS_GUI: u16 = 2;
const RT_VERSION: u32 = 16;
const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;

#[derive(Debug, Clone, Copy)]
struct Section {
    virtual_size: u32,
    virtual_address: u32,
    raw_size: u32,
    raw_ptr: u32,
}

impl Section {
    fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        let span = self.virtual_size.max(self.raw_size);
        if rva >= self.virtual_address && rva < self.virtual_address.checked_add(span)? {
            let delta = rva - self.virtual_address;
            if delta < self.raw_size {
                return self.raw_ptr.checked_add(delta).map(|v| v as usize);
            }
        }
        None
    }
}

/// Validates that `path` is a Windows x64 GUI (non-DLL) PE32+ executable whose embedded
/// `RT_VERSION` `VS_FIXEDFILEINFO` matches `expected_version` and `ProductName == "Holm"`.
pub fn validate_holm_executable(
    path: &Path,
    expected_version: &VersionTuple,
) -> Result<(), PeError> {
    let bytes = fs::read(path)?;
    let info = inspect_pe_bytes(&bytes)?;
    if info.file_version != *expected_version || info.product_name.as_deref() != Some("Holm") {
        return Err(PeError::VersionOrProductMismatch);
    }
    Ok(())
}

/// Parses PE32+ headers and `RT_VERSION` resource in pure Rust.
pub fn inspect_pe_bytes(data: &[u8]) -> Result<PeInfo, PeError> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Err(PeError::NotWin64Gui);
    }
    let pe_offset = read_u32(data, 0x3C).ok_or(PeError::NotWin64Gui)? as usize;
    if pe_offset.checked_add(24).is_none_or(|end| end > data.len())
        || &data[pe_offset..pe_offset + 4] != b"PE\0\0"
    {
        return Err(PeError::NotWin64Gui);
    }

    let coff = pe_offset + 4;
    let machine = read_u16(data, coff).ok_or(PeError::NotWin64Gui)?;
    let num_sections = read_u16(data, coff + 2).ok_or(PeError::NotWin64Gui)? as usize;
    let opt_size = read_u16(data, coff + 16).ok_or(PeError::NotWin64Gui)? as usize;
    let characteristics = read_u16(data, coff + 18).ok_or(PeError::NotWin64Gui)?;

    if machine != IMAGE_FILE_MACHINE_AMD64 || (characteristics & IMAGE_FILE_DLL) != 0 {
        return Err(PeError::NotWin64Gui);
    }

    let opt = coff + 20;
    if opt.checked_add(opt_size).is_none_or(|end| end > data.len()) || opt_size < 112 {
        return Err(PeError::NotWin64Gui);
    }
    let opt_magic = read_u16(data, opt).ok_or(PeError::NotWin64Gui)?;
    if opt_magic != PE32_PLUS_MAGIC {
        return Err(PeError::NotWin64Gui);
    }
    let subsystem = read_u16(data, opt + 68).ok_or(PeError::NotWin64Gui)?;
    if subsystem != IMAGE_SUBSYSTEM_WINDOWS_GUI {
        return Err(PeError::NotWin64Gui);
    }

    let num_rvas = read_u32(data, opt + 108).ok_or(PeError::NotWin64Gui)? as usize;
    if num_rvas <= 2 || opt_size < 112 + 3 * 8 {
        return Err(PeError::VersionOrProductMismatch);
    }
    let rsrc_rva = read_u32(data, opt + 112 + 2 * 8).ok_or(PeError::VersionOrProductMismatch)?;
    let rsrc_size = read_u32(data, opt + 112 + 2 * 8 + 4).ok_or(PeError::VersionOrProductMismatch)?;
    if rsrc_rva == 0 || rsrc_size == 0 {
        return Err(PeError::VersionOrProductMismatch);
    }

    let sec_table = opt + opt_size;
    let sec_bytes = num_sections
        .checked_mul(40)
        .ok_or(PeError::NotWin64Gui)?;
    if sec_table
        .checked_add(sec_bytes)
        .is_none_or(|end| end > data.len())
    {
        return Err(PeError::NotWin64Gui);
    }
    let mut sections = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let base = sec_table + i * 40;
        sections.push(Section {
            virtual_size: read_u32(data, base + 8).ok_or(PeError::NotWin64Gui)?,
            virtual_address: read_u32(data, base + 12).ok_or(PeError::NotWin64Gui)?,
            raw_size: read_u32(data, base + 16).ok_or(PeError::NotWin64Gui)?,
            raw_ptr: read_u32(data, base + 20).ok_or(PeError::NotWin64Gui)?,
        });
    }

    let rsrc_offset = rva_to_file_offset(&sections, rsrc_rva)
        .ok_or(PeError::VersionOrProductMismatch)?;
    let version_blob = find_rt_version_blob(data, &sections, rsrc_offset)
        .ok_or(PeError::VersionOrProductMismatch)?;

    parse_vs_version_info(version_blob).ok_or(PeError::VersionOrProductMismatch)
}

fn rva_to_file_offset(sections: &[Section], rva: u32) -> Option<usize> {
    sections.iter().find_map(|s| s.rva_to_offset(rva))
}

fn find_rt_version_blob<'a>(
    data: &'a [u8],
    sections: &[Section],
    rsrc_base: usize,
) -> Option<&'a [u8]> {
    // Level 1: Type == RT_VERSION (16)
    let type_dir = read_dir_entries(data, rsrc_base)?;
    let version_dir_rel = type_dir
        .into_iter()
        .find(|(id, is_dir, _)| *is_dir && *id == RT_VERSION)?
        .2;

    // Level 2: Name/ID (first entry)
    let name_dir = read_dir_entries(data, rsrc_base.checked_add(version_dir_rel)?)?;
    let lang_dir_rel = name_dir.into_iter().find(|(_, is_dir, _)| *is_dir)?.2;

    // Level 3: Language (first entry -> data entry)
    let lang_dir = read_dir_entries(data, rsrc_base.checked_add(lang_dir_rel)?)?;
    let data_entry_rel = lang_dir.into_iter().find(|(_, is_dir, _)| !*is_dir)?.2;

    let entry_off = rsrc_base.checked_add(data_entry_rel)?;
    let data_rva = read_u32(data, entry_off)?;
    let data_size = read_u32(data, entry_off + 4)? as usize;
    let file_off = rva_to_file_offset(sections, data_rva)?;
    let end = file_off.checked_add(data_size)?;
    data.get(file_off..end)
}

fn read_dir_entries(data: &[u8], dir_off: usize) -> Option<Vec<(u32, bool, usize)>> {
    if dir_off.checked_add(16).is_none_or(|e| e > data.len()) {
        return None;
    }
    let named_count = read_u16(data, dir_off + 12)? as usize;
    let id_count = read_u16(data, dir_off + 14)? as usize;
    let total = named_count.checked_add(id_count)?;
    let entries_start = dir_off + 16;
    if entries_start
        .checked_add(total.checked_mul(8)?)
        .is_none_or(|e| e > data.len())
    {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let off = entries_start + i * 8;
        let name_or_id = read_u32(data, off)?;
        let offset_val = read_u32(data, off + 4)?;
        let is_dir = (offset_val & 0x8000_0000) != 0;
        let rel = (offset_val & 0x7FFF_FFFF) as usize;
        out.push((name_or_id, is_dir, rel));
    }
    Some(out)
}

fn parse_vs_version_info(blob: &[u8]) -> Option<PeInfo> {
    let (total_len, value_len, _val_type, key, after_key) = read_version_block_header(blob, 0)?;
    if key != "VS_VERSION_INFO" || total_len > blob.len() {
        return None;
    }
    let value_off = align4(after_key);
    if (value_len as usize) < 52 || value_off.checked_add(52).is_none_or(|e| e > total_len) {
        return None;
    }
    let sig = read_u32(blob, value_off)?;
    if sig != VS_FFI_SIGNATURE {
        return None;
    }
    let ver_ms = read_u32(blob, value_off + 8)?;
    let ver_ls = read_u32(blob, value_off + 12)?;
    let file_version = VersionTuple::new(
        (ver_ms >> 16) & 0xFFFF,
        ver_ms & 0xFFFF,
        (ver_ls >> 16) & 0xFFFF,
        ver_ls & 0xFFFF,
    );

    let mut product_name: Option<String> = None;
    let mut child_off = align4(value_off + value_len as usize);
    while child_off < total_len {
        let Some((c_len, _c_vlen, _c_type, c_key, c_after_key)) =
            read_version_block_header(blob, child_off)
        else {
            break;
        };
        if c_len == 0 || child_off + c_len > total_len {
            break;
        }
        let c_end = child_off + c_len;
        if c_key == "StringFileInfo" {
            let mut tbl_off = align4(c_after_key);
            while tbl_off < c_end {
                let Some((t_len, _, _, _t_key, t_after_key)) =
                    read_version_block_header(blob, tbl_off)
                else {
                    break;
                };
                if t_len == 0 || tbl_off + t_len > c_end {
                    break;
                }
                let t_end = tbl_off + t_len;
                let mut str_off = align4(t_after_key);
                while str_off < t_end {
                    let Some((s_len, s_vlen, s_type, s_key, s_after_key)) =
                        read_version_block_header(blob, str_off)
                    else {
                        break;
                    };
                    if s_len == 0 || str_off + s_len > t_end {
                        break;
                    }
                    if s_key == "ProductName" && s_type == 1 {
                        let val_start = align4(s_after_key);
                        let byte_len = (s_vlen as usize) * 2;
                        let val_end = (val_start + byte_len).min(str_off + s_len);
                        if val_start <= val_end {
                            product_name = decode_utf16le_nul(&blob[val_start..val_end]);
                        }
                    }
                    str_off = align4(str_off + s_len);
                }
                tbl_off = align4(tbl_off + t_len);
            }
        }
        child_off = align4(child_off + c_len);
    }

    Some(PeInfo {
        file_version,
        product_name,
    })
}

fn read_version_block_header(
    blob: &[u8],
    offset: usize,
) -> Option<(usize, u16, u16, String, usize)> {
    if offset.checked_add(6).is_none_or(|e| e > blob.len()) {
        return None;
    }
    let w_len = read_u16(blob, offset)? as usize;
    let w_val_len = read_u16(blob, offset + 2)?;
    let w_type = read_u16(blob, offset + 4)?;
    let mut pos = offset + 6;
    let mut units = Vec::new();
    while pos + 1 < blob.len() {
        let u = u16::from_le_bytes([blob[pos], blob[pos + 1]]);
        pos += 2;
        if u == 0 {
            return Some((
                w_len,
                w_val_len,
                w_type,
                String::from_utf16(&units).ok()?,
                pos,
            ));
        }
        units.push(u);
    }
    None
}

fn decode_utf16le_nul(bytes: &[u8]) -> Option<String> {
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16(&units).ok()
}

const fn align4(v: usize) -> usize {
    (v + 3) & !3
}

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;

    fn push_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn pad4(buf: &mut Vec<u8>) {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    }

    fn encode_utf16_nul(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for u in s.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn build_version_block(
        key: &str,
        value: &[u8],
        value_len_in_words: bool,
        w_type: u16,
        children: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        push_u16(&mut buf, 0); // placeholder wLength
        let vlen = if value_len_in_words {
            (value.len() / 2) as u16
        } else {
            value.len() as u16
        };
        push_u16(&mut buf, vlen);
        push_u16(&mut buf, w_type);
        buf.extend_from_slice(&encode_utf16_nul(key));
        pad4(&mut buf);
        buf.extend_from_slice(value);
        for child in children {
            pad4(&mut buf);
            buf.extend_from_slice(child);
        }
        let total = buf.len() as u16;
        buf[0..2].copy_from_slice(&total.to_le_bytes());
        buf
    }

    pub fn build_synthetic_pe(
        machine: u16,
        characteristics: u16,
        opt_magic: u16,
        subsystem: u16,
        version: VersionTuple,
        product_name: &str,
    ) -> Vec<u8> {
        // Build VS_VERSION_INFO blob
        let mut fixed = Vec::with_capacity(52);
        push_u32(&mut fixed, VS_FFI_SIGNATURE);
        push_u32(&mut fixed, 0x0001_0000);
        push_u32(&mut fixed, (version.major << 16) | (version.minor & 0xFFFF));
        push_u32(&mut fixed, (version.build << 16) | (version.revision & 0xFFFF));
        push_u32(&mut fixed, (version.major << 16) | (version.minor & 0xFFFF));
        push_u32(&mut fixed, (version.build << 16) | (version.revision & 0xFFFF));
        push_u32(&mut fixed, 0x3F);
        push_u32(&mut fixed, 0);
        push_u32(&mut fixed, 0x40004);
        push_u32(&mut fixed, 1);
        push_u32(&mut fixed, 0);
        push_u32(&mut fixed, 0);
        push_u32(&mut fixed, 0);

        let prod_bytes = encode_utf16_nul(product_name);
        let prod_block = build_version_block("ProductName", &prod_bytes, true, 1, &[]);
        let str_table = build_version_block("040904b0", &[], false, 1, &[prod_block]);
        let str_file_info = build_version_block("StringFileInfo", &[], false, 1, &[str_table]);
        let vs_blob = build_version_block("VS_VERSION_INFO", &fixed, false, 0, &[str_file_info]);

        // Build .rsrc section at RVA 0x2000, file offset 0x400
        let rsrc_rva: u32 = 0x2000;
        let mut rsrc = Vec::new();
        // Level 1 dir (offset 0, 24 bytes: 16 hdr + 8 entry)
        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16(&mut rsrc, 1); // NumberOfIdEntries = 1
        push_u32(&mut rsrc, RT_VERSION);
        push_u32(&mut rsrc, 0x8000_0000 | 24);
        // Level 2 dir (offset 24, 24 bytes)
        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16(&mut rsrc, 1);
        push_u32(&mut rsrc, 1);
        push_u32(&mut rsrc, 0x8000_0000 | 48);
        // Level 3 dir (offset 48, 24 bytes)
        rsrc.extend_from_slice(&[0u8; 14]);
        push_u16(&mut rsrc, 1);
        push_u32(&mut rsrc, 0x0409);
        push_u32(&mut rsrc, 72); // data entry at offset 72
        // Data entry (offset 72, 16 bytes)
        let blob_rel = 88u32;
        push_u32(&mut rsrc, rsrc_rva + blob_rel);
        push_u32(&mut rsrc, vs_blob.len() as u32);
        push_u32(&mut rsrc, 1200);
        push_u32(&mut rsrc, 0);
        // Version blob (offset 88)
        rsrc.extend_from_slice(&vs_blob);
        while rsrc.len() < 0x200 {
            rsrc.push(0);
        }

        // PE headers at 0x80
        let mut pe = vec![0u8; 0x400];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        let off = 0x80usize;
        pe[off..off + 4].copy_from_slice(b"PE\0\0");
        let coff = off + 4;
        pe[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        let opt_size = 240u16;
        pe[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());
        pe[coff + 18..coff + 20].copy_from_slice(&characteristics.to_le_bytes());

        let opt = coff + 20;
        pe[opt..opt + 2].copy_from_slice(&opt_magic.to_le_bytes());
        pe[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
        pe[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes
        // DataDirectory[2] = Resource Table
        pe[opt + 112 + 2 * 8..opt + 112 + 2 * 8 + 4].copy_from_slice(&rsrc_rva.to_le_bytes());
        pe[opt + 112 + 2 * 8 + 4..opt + 112 + 2 * 8 + 8]
            .copy_from_slice(&(rsrc.len() as u32).to_le_bytes());

        // Section header: .rsrc
        let sec = opt + opt_size as usize;
        pe[sec..sec + 5].copy_from_slice(b".rsrc");
        pe[sec + 8..sec + 12].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&rsrc_rva.to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&(rsrc.len() as u32).to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&0x400u32.to_le_bytes());

        pe.extend_from_slice(&rsrc);
        pe
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::build_synthetic_pe;
    use super::*;

    #[test]
    fn validates_good_pe_and_rejects_bad_binaries() {
        let v = VersionTuple::new(2, 5, 0, 0);
        let good = build_synthetic_pe(
            IMAGE_FILE_MACHINE_AMD64,
            0x0022,
            PE32_PLUS_MAGIC,
            IMAGE_SUBSYSTEM_WINDOWS_GUI,
            v,
            "Holm",
        );
        let dir = std::env::temp_dir().join(format!(
            "holm-pe-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Holm.exe");
        fs::write(&p, &good).unwrap();
        assert!(validate_holm_executable(&p, &v).is_ok());

        // Wrong version
        assert!(matches!(
            validate_holm_executable(&p, &VersionTuple::new(2, 5, 1, 0)),
            Err(PeError::VersionOrProductMismatch)
        ));

        // ELF rejected
        assert!(matches!(
            inspect_pe_bytes(b"\x7fELF\x02\x01\x01\x00"),
            Err(PeError::NotWin64Gui)
        ));

        // 32-bit x86 rejected
        let x86 = build_synthetic_pe(0x014C, 0x0022, 0x010B, IMAGE_SUBSYSTEM_WINDOWS_GUI, v, "Holm");
        assert!(matches!(inspect_pe_bytes(&x86), Err(PeError::NotWin64Gui)));

        // DLL rejected
        let dll = build_synthetic_pe(
            IMAGE_FILE_MACHINE_AMD64,
            IMAGE_FILE_DLL,
            PE32_PLUS_MAGIC,
            IMAGE_SUBSYSTEM_WINDOWS_GUI,
            v,
            "Holm",
        );
        assert!(matches!(inspect_pe_bytes(&dll), Err(PeError::NotWin64Gui)));

        // Console subsystem rejected
        let console = build_synthetic_pe(IMAGE_FILE_MACHINE_AMD64, 0x0022, PE32_PLUS_MAGIC, 3, v, "Holm");
        assert!(matches!(inspect_pe_bytes(&console), Err(PeError::NotWin64Gui)));

        // Wrong ProductName rejected
        let other_prod = build_synthetic_pe(
            IMAGE_FILE_MACHINE_AMD64,
            0x0022,
            PE32_PLUS_MAGIC,
            IMAGE_SUBSYSTEM_WINDOWS_GUI,
            v,
            "NotHolm",
        );
        let p_other = dir.join("Other.exe");
        fs::write(&p_other, &other_prod).unwrap();
        assert!(matches!(
            validate_holm_executable(&p_other, &v),
            Err(PeError::VersionOrProductMismatch)
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_missing_rsrc_rt_version_truncated_headers_and_bad_ffi_signature() {
        let v = VersionTuple::new(2, 5, 0, 0);
        let good = build_synthetic_pe(
            IMAGE_FILE_MACHINE_AMD64,
            0x0022,
            PE32_PLUS_MAGIC,
            IMAGE_SUBSYSTEM_WINDOWS_GUI,
            v,
            "Holm",
        );

        // 1. Truncated PE headers at multiple boundaries
        for len in [0usize, 10, 0x3F, 0x80, 0x90, 0xA0, 0x150, 0x190] {
            assert!(
                matches!(inspect_pe_bytes(&good[..len]), Err(PeError::NotWin64Gui)),
                "expected NotWin64Gui for len={len}"
            );
        }
        // e_lfanew pointing past EOF
        let mut bad_lfanew = good.clone();
        bad_lfanew[0x3C..0x40].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        assert!(matches!(
            inspect_pe_bytes(&bad_lfanew),
            Err(PeError::NotWin64Gui)
        ));

        // 2. Missing .rsrc (DataDirectory[2] zeroed)
        let mut no_rsrc = good.clone();
        let opt = 0x80 + 4 + 20;
        no_rsrc[opt + 112 + 2 * 8..opt + 112 + 2 * 8 + 8].fill(0);
        assert!(matches!(
            inspect_pe_bytes(&no_rsrc),
            Err(PeError::VersionOrProductMismatch)
        ));

        // Missing RT_VERSION inside .rsrc (change type ID 16 -> 3 RT_ICON)
        let mut no_rt_version = good.clone();
        // Level 1 entry starts at rsrc_offset (0x400) + 16
        no_rt_version[0x400 + 16..0x400 + 20].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(
            inspect_pe_bytes(&no_rt_version),
            Err(PeError::VersionOrProductMismatch)
        ));

        // 3. Invalid VS_FIXEDFILEINFO signature (replace 0xFEEF04BD with 0xDEADBEEF)
        let mut bad_sig = good.clone();
        let sig_bytes = VS_FFI_SIGNATURE.to_le_bytes();
        let pos = bad_sig
            .windows(4)
            .position(|w| w == sig_bytes)
            .expect("VS_FFI_SIGNATURE in synthetic PE");
        bad_sig[pos..pos + 4].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        assert!(matches!(
            inspect_pe_bytes(&bad_sig),
            Err(PeError::VersionOrProductMismatch)
        ));
    }
}

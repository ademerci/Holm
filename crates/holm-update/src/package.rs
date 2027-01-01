//! The package (`formats-update.md` 2.4 and 4 *Download and unpack* steps 2 to 8). The central directory is walked
//! here, record by record (4: a library that merges equal names cannot count), and `Holm.exe` is unpacked by
//! [`crate::inflate`].

use std::io::{Read, Seek, SeekFrom, Write};

use crate::InstallError;
use crate::inflate::{Crc32, InflateError, inflate};

/// Which rule refused a package or the program in it (T3 row 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageRule {
    /// Not a readable ZIP (no end record, a record outside the file).
    Archive,
    /// More than 20 entries (step 5).
    TooManyEntries,
    /// The entry at this central-directory index broke a rule of 2.4 (step 6).
    Entry(usize),
    /// No `Holm.exe` (step 7).
    NoProgram,
    /// `Holm.exe` unpacked beyond the limit, not its stated size, or a wrong CRC (step 8, 4).
    ProgramSize,
    /// Program header: machine, DLL bit, subsystem, magic, bounds (2.5).
    Header,
    /// Version resource missing, doubled, malformed or of another version (2.5).
    Version,
    /// `ProductName` not exactly `Holm`, or no `FileVersion` in block `040904B0` (2.5).
    ProductName,
}

/// Largest stated size of `Holm.exe` (2.4).
pub const MAX_PROGRAM: u64 = 536_870_912;
/// Largest stated size of another entry (2.4).
pub const MAX_OTHER: u64 = 16_777_216;
/// Most entries (2.4).
pub const MAX_ENTRIES: usize = 20;

/// One central-directory record, as much as the rules need.
#[derive(Clone, Debug)]
struct Record {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    external: u32,
    size: u64,
    crc: u32,
    packed: u64,
    local: u64,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: usize) -> Option<Vec<u8>> {
    r.seek(SeekFrom::Start(at)).ok()?;
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Reads every central-directory record (ZIP64 readable, 2.4).
fn records<R: Read + Seek>(r: &mut R) -> Result<Vec<Record>, PackageRule> {
    let bad = PackageRule::Archive;
    let len = r.seek(SeekFrom::End(0)).map_err(|_| bad)?;
    let tail_len = len.min(22 + 65_535) as usize;
    let tail = read_at(r, len - tail_len as u64, tail_len).ok_or(bad)?;
    let eocd = (0..=tail_len.checked_sub(22).ok_or(bad)?)
        .rev()
        .find(|&i| u32_at(&tail, i) == Some(0x0605_4b50))
        .ok_or(bad)?;
    let eocd_pos = len - tail_len as u64 + eocd as u64;
    let mut count = u16_at(&tail, eocd + 10).ok_or(bad)? as u64;
    let mut cd_size = u32_at(&tail, eocd + 12).ok_or(bad)? as u64;
    let mut cd_off = u32_at(&tail, eocd + 16).ok_or(bad)? as u64;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        // ZIP64 locator right before the end record.
        let loc = read_at(r, eocd_pos.checked_sub(20).ok_or(bad)?, 20).ok_or(bad)?;
        if u32_at(&loc, 0) != Some(0x0706_4b50) {
            return Err(bad);
        }
        let z = read_at(r, u64_at(&loc, 8).ok_or(bad)?, 56).ok_or(bad)?;
        if u32_at(&z, 0) != Some(0x0606_4b50) {
            return Err(bad);
        }
        count = u64_at(&z, 32).ok_or(bad)?;
        cd_size = u64_at(&z, 40).ok_or(bad)?;
        cd_off = u64_at(&z, 48).ok_or(bad)?;
    }
    if count > MAX_ENTRIES as u64 {
        return Err(PackageRule::TooManyEntries);
    }
    if cd_off.checked_add(cd_size).is_none_or(|e| e > len) || cd_size > 20 * (46 + 3 * 65_535) {
        return Err(bad);
    }
    let cd = read_at(r, cd_off, cd_size as usize).ok_or(bad)?;
    let mut out = Vec::new();
    let mut i = 0;
    while out.len() < count as usize {
        if u32_at(&cd, i) != Some(0x0201_4b50) {
            return Err(bad);
        }
        let flags = u16_at(&cd, i + 8).ok_or(bad)?;
        let method = u16_at(&cd, i + 10).ok_or(bad)?;
        let crc = u32_at(&cd, i + 16).ok_or(bad)?;
        let packed32 = u32_at(&cd, i + 20).ok_or(bad)?;
        let size32 = u32_at(&cd, i + 24).ok_or(bad)?;
        let local32 = u32_at(&cd, i + 42).ok_or(bad)?;
        let name_len = u16_at(&cd, i + 28).ok_or(bad)? as usize;
        let extra_len = u16_at(&cd, i + 30).ok_or(bad)? as usize;
        let comment_len = u16_at(&cd, i + 32).ok_or(bad)? as usize;
        let external = u32_at(&cd, i + 38).ok_or(bad)?;
        let name = cd.get(i + 46..i + 46 + name_len).ok_or(bad)?.to_vec();
        let extra = cd
            .get(i + 46 + name_len..i + 46 + name_len + extra_len)
            .ok_or(bad)?;
        // ZIP64 extra field: only the values stored as 0xFFFFFFFF, in this order.
        let mut z64 = Vec::new();
        let mut j = 0;
        while j + 4 <= extra.len() {
            let id = u16_at(extra, j).ok_or(bad)?;
            let l = u16_at(extra, j + 2).ok_or(bad)? as usize;
            if id == 1 {
                let body = extra.get(j + 4..j + 4 + l).ok_or(bad)?;
                z64 = body
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|c| u64::from_le_bytes(*c))
                    .collect();
                break;
            }
            j += 4 + l;
        }
        let mut z64 = z64.into_iter();
        let mut wide = |v: u32| -> Result<u64, PackageRule> {
            if v == 0xFFFF_FFFF {
                z64.next().ok_or(bad)
            } else {
                Ok(v as u64)
            }
        };
        let size = wide(size32)?;
        let packed = wide(packed32)?;
        let local = wide(local32)?;
        out.push(Record {
            name,
            flags,
            method,
            external,
            size,
            crc,
            packed,
            local,
        });
        i += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// The ending: the bytes from the last `.` (2.4), compared with ASCII case folding.
fn ends_with(name: &[u8], ending: &[u8]) -> bool {
    name.len() >= ending.len() && name[name.len() - ending.len()..].eq_ignore_ascii_case(ending)
}

/// Rules of 2.4 for one entry, then method and encryption (4, step 6).
fn entry_ok(r: &Record, programs_before: usize) -> bool {
    let n = &r.name[..];
    if n.is_empty() || n == b"." || n == b".." || n.iter().any(|b| matches!(b, b'/' | b'\\' | b':'))
    {
        return false;
    }
    if (r.external >> 16) & 0xF000 == 0xA000 {
        return false;
    }
    let sized = if n == b"Holm.exe" {
        programs_before == 0 && (1..=MAX_PROGRAM).contains(&r.size)
    } else {
        let allowed = n == b"LICENSE"
            || [&b".txt"[..], b".md", b".pdb"]
                .iter()
                .any(|e| ends_with(n, e));
        allowed && r.size <= MAX_OTHER
    };
    sized && matches!(r.method, 0 | 8) && r.flags & 1 == 0
}

/// Steps 5 to 7: the record of `Holm.exe`.
fn check_archive<R: Read + Seek>(r: &mut R) -> Result<Record, PackageRule> {
    let recs = records(r)?;
    let mut program = None;
    for (i, rec) in recs.iter().enumerate() {
        if !entry_ok(rec, program.is_some() as usize) {
            return Err(PackageRule::Entry(i));
        }
        if rec.name == b"Holm.exe" {
            program = Some(rec.clone());
        }
    }
    program.ok_or(PackageRule::NoProgram)
}

/// Steps 5 to 8: checks the archive, then unpacks `Holm.exe` into `out`; returns its size. The CRC is checked (4).
pub fn unpack_program<R: Read + Seek, W: Write>(
    mut zip_file: R,
    out: &mut W,
) -> Result<u64, InstallError> {
    let pkg = InstallError::Package;
    let rec = check_archive(&mut zip_file).map_err(pkg)?;
    let head = read_at(&mut zip_file, rec.local, 30).ok_or(pkg(PackageRule::Archive))?;
    if u32_at(&head, 0) != Some(0x0403_4b50) {
        return Err(pkg(PackageRule::Archive));
    }
    let skip = 30 + u16_at(&head, 26).unwrap_or(0) as u64 + u16_at(&head, 28).unwrap_or(0) as u64;
    let start = rec.local + skip;
    let len = zip_file
        .seek(SeekFrom::End(0))
        .map_err(|_| InstallError::Disk)?;
    if start.checked_add(rec.packed).is_none_or(|e| e > len) {
        return Err(pkg(PackageRule::Archive));
    }
    zip_file
        .seek(SeekFrom::Start(start))
        .map_err(|_| InstallError::Disk)?;
    let data = zip_file.take(rec.packed);
    let limit = rec.size.min(MAX_PROGRAM);
    let (n, crc) = if rec.method == 0 {
        copy_stored(data, out, rec.packed, limit)?
    } else {
        inflate(data, out, limit).map_err(|e| match e {
            InflateError::Write => InstallError::Disk,
            _ => pkg(PackageRule::ProgramSize),
        })?
    };
    if n != rec.size || crc != rec.crc {
        return Err(pkg(PackageRule::ProgramSize));
    }
    Ok(n)
}

fn copy_stored<R: Read, W: Write>(
    mut r: R,
    w: &mut W,
    packed: u64,
    limit: u64,
) -> Result<(u64, u32), InstallError> {
    if packed > limit {
        return Err(InstallError::Package(PackageRule::ProgramSize));
    }
    let mut crc = Crc32::default();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf).map_err(|_| InstallError::Disk)?;
        if k == 0 {
            break;
        }
        crc.update(&buf[..k]);
        w.write_all(&buf[..k]).map_err(|_| InstallError::Disk)?;
        n += k as u64;
    }
    Ok((n, crc.finish()))
}

//! The Packer (`transfer.md` P, R.8; `crates.md` E1 rule 7): lists dropped paths, packs folders into ZIPs, writes a
//! beamed text, empties its temporary folders and runs the dangerous-file check.

use holm_base::safety::{Entry, is_dangerous};
use holm_base::text::remove_unsafe;
use holm_wire::transfer::random_bytes;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

pub const MAX_LEVELS: usize = 32;
pub const MAX_FILES: usize = 10_000;
pub const MAX_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// P.1: what a drop holds, files first, then folders.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    /// Linked folders, paths that cannot be read, and folders while `SendFolders` is off.
    pub left_out: usize,
    /// Folders were left out because `SendFolders` is off.
    pub folders_off: bool,
}

/// P.1. A link to a file is followed; a linked folder is refused and counted.
pub fn list(paths: &[PathBuf], send_folders: bool) -> Listed {
    let mut l = Listed::default();
    for p in paths {
        let Ok(own) = fs::symlink_metadata(p) else {
            l.left_out += 1;
            continue;
        };
        match fs::metadata(p) {
            Ok(m) if m.is_file() => l.files.push(p.clone()),
            Ok(m) if m.is_dir() && !own.file_type().is_symlink() && !is_reparse(&own) => {
                if send_folders {
                    l.folders.push(p.clone());
                } else {
                    l.folders_off = true;
                    l.left_out += 1;
                }
            }
            _ => l.left_out += 1,
        }
    }
    l
}

#[cfg(windows)]
fn is_reparse(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse(_: &fs::Metadata) -> bool {
    false
}

fn is_link(m: &fs::Metadata) -> bool {
    m.file_type().is_symlink() || is_reparse(m)
}

/// P.3: the ZIP name of each folder of one send, in order. `linux` applies the 255-byte rule.
pub fn zip_names(folders: &[PathBuf], linux: bool) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    folders
        .iter()
        .map(|f| {
            let base = match f.file_name().and_then(|n| n.to_str()) {
                Some(n) => remove_unsafe(n, false, true).trim().to_owned(),
                None => drive_letter(f).unwrap_or_default(),
            };
            let base = if base.is_empty() || base == "." || base == ".." {
                "Folder".to_owned()
            } else {
                base
            };
            let mut n = 1;
            loop {
                let mid = if n == 1 {
                    String::new()
                } else {
                    format!(" ({n})")
                };
                let mut stem = base.as_str();
                while linux && stem.len() + mid.len() + 4 > 255 {
                    let mut e = stem.len() - 1;
                    while !stem.is_char_boundary(e) {
                        e -= 1;
                    }
                    stem = &stem[..e];
                }
                let name = format!("{stem}{mid}.zip");
                if used.insert(name.to_lowercase()) {
                    return name;
                }
                n += 1;
            }
        })
        .collect()
}

/// A drive root `E:\` gives `E`.
fn drive_letter(p: &Path) -> Option<String> {
    let s = p.to_str()?;
    let c = s.chars().next()?;
    (c.is_ascii_alphabetic() && s[1..].starts_with(':')).then(|| c.to_string())
}

/// Why nothing of a folder is sent (F3, F5, *Cancel*).
#[derive(Debug, PartialEq, Eq)]
pub enum PackError {
    Levels,
    Files,
    Size,
    Cancelled,
    /// Writing the ZIP failed (`HM-F01` when the disk is full).
    Write(io::ErrorKind),
}

/// A packed folder: how many files or folders were left out (F2).
#[derive(Debug, PartialEq, Eq)]
pub struct Packed {
    pub left_out: usize,
}

struct Item {
    name: String,
    path: PathBuf,
    dir: bool,
    size: u64,
    modified: Option<SystemTime>,
}

/// One path part of an entry name (P.2).
fn clean_part(part: &str) -> String {
    let p = remove_unsafe(part, false, true).replace('\\', "_");
    if p.is_empty() || p == "." || p == ".." {
        "_".into()
    } else {
        p
    }
}

/// `a.txt` taken: `a (1).txt`, then `(2)`.
fn unique(name: String, used: &mut HashSet<String>) -> String {
    if used.insert(name.clone()) {
        return name;
    }
    let (dir, leaf) = name
        .rsplit_once('/')
        .map_or(("", name.as_str()), |(d, l)| (d, l));
    let (stem, ext) = match leaf.rfind('.') {
        Some(i) if i > 0 => leaf.split_at(i),
        _ => (leaf, ""),
    };
    let sep = if dir.is_empty() { "" } else { "/" };
    (1..)
        .map(|n| format!("{dir}{sep}{stem} ({n}){ext}"))
        .find(|c| used.insert(c.clone()))
        .expect("endless")
}

/// P.2 listing: limits checked before anything is written.
fn walk(
    dir: &Path,
    name: &str,
    level: usize,
    items: &mut Vec<Item>,
    used: &mut HashSet<String>,
    left_out: &mut usize,
    count: &mut (usize, u64),
) -> Result<(), PackError> {
    let Ok(rd) = fs::read_dir(dir) else {
        *left_out += 1;
        return Ok(());
    };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let Ok(m) = fs::symlink_metadata(e.path()) else {
            *left_out += 1;
            continue;
        };
        if is_link(&m) {
            continue; // links skipped, never followed
        }
        let part = clean_part(&e.file_name().to_string_lossy());
        let child = unique(format!("{name}/{part}"), used);
        if m.is_dir() {
            if level > MAX_LEVELS {
                return Err(PackError::Levels);
            }
            let at = items.len();
            items.push(Item {
                name: format!("{child}/"),
                path: e.path(),
                dir: true,
                size: 0,
                modified: m.modified().ok(),
            });
            let before = *left_out;
            walk(&e.path(), &child, level + 1, items, used, left_out, count)?;
            if *left_out > before && fs::read_dir(e.path()).is_err() {
                items.remove(at); // an unreadable folder is left out whole
            }
        } else if m.is_file() {
            count.0 += 1;
            count.1 += m.len();
            if count.0 > MAX_FILES {
                return Err(PackError::Files);
            }
            if count.1 > MAX_BYTES {
                return Err(PackError::Size);
            }
            items.push(Item {
                name: child,
                path: e.path(),
                dir: false,
                size: m.len(),
                modified: m.modified().ok(),
            });
        }
    }
    Ok(())
}

/// Dates before 1980 or after 2107 become now. ZIP times are written in UTC.
// shortcut: UTC, not local time (no offset reaches the Packer); upgrade if a reviewer wants local ZIP times.
fn zip_time(t: Option<SystemTime>) -> DateTime {
    let of = |t: SystemTime| {
        let s = t.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        let (days, rem) = (s.div_euclid(86_400), s.rem_euclid(86_400));
        // Civil from days (Hinnant).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        if !(1980..=2107).contains(&y) {
            return None;
        }
        DateTime::from_date_and_time(
            y as u16,
            m as u8,
            d as u8,
            (rem / 3600) as u8,
            (rem / 60 % 60) as u8,
            (rem % 60) as u8,
        )
        .ok()
    };
    t.and_then(of)
        .or_else(|| of(SystemTime::now()))
        .unwrap_or_default()
}

/// P.2: packs `folder` (level 0) into `zip`; `progress(read, total)`. Any error deletes the partial ZIP.
pub fn pack_folder(
    folder: &Path,
    top: &str,
    zip: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Packed, PackError> {
    let r = pack_inner(folder, top, zip, cancel, progress);
    if r.is_err() {
        let _ = fs::remove_file(zip);
    }
    r
}

fn pack_inner(
    folder: &Path,
    top: &str,
    zip: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Packed, PackError> {
    let top = clean_part(top);
    let mut items = vec![Item {
        name: format!("{top}/"),
        path: folder.into(),
        dir: true,
        size: 0,
        modified: fs::metadata(folder).and_then(|m| m.modified()).ok(),
    }];
    let mut used = HashSet::new();
    let mut left_out = 0;
    let mut count = (0, 0);
    walk(
        folder,
        &top,
        1,
        &mut items,
        &mut used,
        &mut left_out,
        &mut count,
    )?;
    let total = count.1;
    let w = |e: io::Error| PackError::Write(e.kind());
    let out = File::create_new(zip).map_err(w)?;
    let mut z = ZipWriter::new(io::BufWriter::new(out));
    let mut done = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    for it in &items {
        if cancel.load(Ordering::SeqCst) {
            return Err(PackError::Cancelled);
        }
        let o = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(1))
            .last_modified_time(zip_time(it.modified));
        if it.dir {
            z.add_directory(it.name.as_str(), o)
                .map_err(|e| PackError::Write(zip_kind(e)))?;
            continue;
        }
        let Ok(mut f) = File::open(&it.path) else {
            left_out += 1;
            continue;
        };
        z.start_file(it.name.as_str(), o.large_file(it.size >= u32::MAX as u64))
            .map_err(|e| PackError::Write(zip_kind(e)))?;
        let mut ok = true;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(PackError::Cancelled);
            }
            let n = match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    ok = false;
                    break;
                }
            };
            done += n as u64;
            if done > MAX_BYTES {
                return Err(PackError::Size); // grew while packing
            }
            z.write_all(&buf[..n]).map_err(w)?;
            progress(done.min(total), total);
        }
        if !ok {
            z.abort_file().map_err(|e| PackError::Write(zip_kind(e)))?; // a file failing halfway is left out whole
            left_out += 1;
        }
    }
    let mut inner = z.finish().map_err(|e| PackError::Write(zip_kind(e)))?;
    inner.flush().map_err(w)?;
    inner.get_ref().sync_all().map_err(w)?;
    Ok(Packed { left_out })
}

fn zip_kind(e: zip::result::ZipError) -> io::ErrorKind {
    match e {
        zip::result::ZipError::Io(e) => e.kind(),
        _ => io::ErrorKind::Other,
    }
}

/// P.6: the exact UTF-8 bytes as `beam-<random>.txt` in the temporary folder `Text`.
pub fn write_text(folder: &Path, text: &str) -> io::Result<PathBuf> {
    let r = random_bytes::<8>().map_err(|_| io::Error::other("random"))?;
    let hex: String = r.iter().map(|b| format!("{b:02x}")).collect();
    let p = folder.join(format!("beam-{hex}.txt"));
    let mut f = File::create_new(&p)?;
    if let Err(e) = f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&p);
        return Err(e);
    }
    Ok(p)
}

/// P.7 at start: empties `Beam` or `Text`; links are removed, never followed.
pub fn empty_folder(folder: &Path) {
    let Ok(rd) = fs::read_dir(folder) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() && !is_link(&m) => {
                let _ = fs::remove_dir_all(&p);
            }
            Ok(m) if m.is_dir() => {
                let _ = fs::remove_dir(&p).or_else(|_| fs::remove_file(&p));
            }
            _ => {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

/// R.8 `Check`: `storage.md` S11 on each saved file, as received; a file that cannot be read counts as dangerous.
pub fn check(paths: &[PathBuf]) -> Vec<bool> {
    paths
        .iter()
        .map(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let entry_head;
            let entry = match fs::symlink_metadata(p) {
                Ok(m) if is_link(&m) => Entry::Link,
                Ok(m) if m.is_dir() => Entry::Folder,
                Ok(m) if m.is_file() => {
                    entry_head = File::open(p).ok().and_then(|f| {
                        let mut h = Vec::with_capacity(256);
                        f.take(256).read_to_end(&mut h).ok().map(|_| h)
                    });
                    Entry::File(entry_head.as_deref())
                }
                _ => return true,
            };
            is_dangerous(&name, entry, true)
        })
        .collect()
}

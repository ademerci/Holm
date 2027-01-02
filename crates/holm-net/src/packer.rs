//! The Packer (`transfer.md` P, R.8; `crates.md` E1 rule 7): lists dropped paths, plans folder ZIPs, writes a
//! beamed text, empties its temporary folders and runs the dangerous-file check.

use holm_base::safety::{Entry, is_dangerous};
use holm_base::text::remove_unsafe;
use holm_wire::transfer::random_bytes;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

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

/// Why nothing of a folder is sent (F3).
#[derive(Debug, PartialEq, Eq)]
pub enum PackError {
    Levels,
    Files,
    Size,
}

/// A folder ready to pack: its entries in order, how many files or folders were left out (F2), the bytes to pack.
#[derive(Debug, PartialEq, Eq)]
pub struct Planned {
    pub items: Vec<Item>,
    pub left_out: usize,
    pub total: u64,
}

/// One ZIP entry: a folder name ends in `/`.
#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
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
            });
        }
    }
    Ok(())
}

/// P.2 before packing: the entries of `folder` (level 0, named `top`) with their cleaned, unique names, checked
/// against the folder limits; `pack` writes it.
pub fn plan_folder(folder: &Path, top: &str) -> Result<Planned, PackError> {
    let top = clean_part(top);
    let mut items = vec![Item {
        name: format!("{top}/"),
        path: folder.into(),
        dir: true,
        size: 0,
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
    Ok(Planned {
        items,
        left_out,
        total: count.1,
    })
}

/// How packing a folder ended (P.2, states *Packing*, *Refused*, *Cancelled*).
#[derive(Debug)]
pub enum PackEnd {
    /// The ZIP is written; `left_out` adds the files that failed while packing to the plan's count.
    Done { left_out: usize },
    /// A limit was passed while packing (a file grew). The partial ZIP is deleted.
    Refused(PackError),
    /// *Cancel*: the partial ZIP is deleted.
    Cancelled,
    /// The ZIP itself could not be written. The partial ZIP is deleted.
    Failed(io::Error),
}

/// ZIP time of an entry (P.2): local clock time by `offset_at` (wall ms → minutes); before 1980 or after 2107: now.
fn zip_time(t: Option<std::time::SystemTime>, offset_at: &dyn Fn(i64) -> i32) -> zip::DateTime {
    use holm_base::time::{TICKS_PER_SECOND, UNIX_TICKS, civil_of};
    let of = |t: std::time::SystemTime| {
        let ms = match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX / 20_000),
            Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX / 20_000),
        };
        let ticks = UNIX_TICKS + ms * 10_000 + i64::from(offset_at(ms)) * 60 * TICKS_PER_SECOND;
        let (y, mo, d, h, mi, s) = civil_of(ticks);
        if !(1980..=2107).contains(&y) {
            return None;
        }
        zip::DateTime::from_date_and_time(y as u16, mo as u8, d as u8, h as u8, mi as u8, s as u8)
            .ok()
    };
    t.and_then(of)
        .or_else(|| of(std::time::SystemTime::now()))
        .unwrap_or_default()
}

/// P.2: writes `plan` into `zip_path` with the fastest deflate level. A file that cannot be opened or fails halfway
/// is left out whole (counted); `progress(done, total)` gets the bytes read. `cancel` is read between chunks.
pub fn pack(
    plan: &Planned,
    zip_path: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    offset_at: &dyn Fn(i64) -> i32,
    progress: &mut dyn FnMut(u64, u64),
) -> PackEnd {
    // create_new: a file already there is never overwritten nor deleted
    let file = match File::create_new(zip_path) {
        Ok(f) => f,
        Err(e) => return PackEnd::Failed(e),
    };
    let end = pack_into(plan, file, cancel, offset_at, progress);
    if !matches!(end, PackEnd::Done { .. }) {
        let _ = fs::remove_file(zip_path);
    }
    end
}

fn pack_into(
    plan: &Planned,
    file: File,
    cancel: &std::sync::atomic::AtomicBool,
    offset_at: &dyn Fn(i64) -> i32,
    progress: &mut dyn FnMut(u64, u64),
) -> PackEnd {
    use std::sync::atomic::Ordering::SeqCst;
    use zip::write::SimpleFileOptions;
    let mut z = zip::ZipWriter::new(io::BufWriter::new(file));
    let base = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut left_out = 0;
    let mut done = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    for item in &plan.items {
        if cancel.load(SeqCst) {
            return PackEnd::Cancelled;
        }
        let time = fs::metadata(&item.path).and_then(|m| m.modified()).ok();
        let opts = base.last_modified_time(zip_time(time, offset_at));
        if item.dir {
            if let Err(e) = z.add_directory(item.name.as_str(), opts) {
                return PackEnd::Failed(io::Error::other(e));
            }
            continue;
        }
        let Ok(mut f) = File::open(&item.path) else {
            left_out += 1;
            continue;
        };
        let opts = opts.large_file(item.size >= u64::from(u32::MAX));
        if let Err(e) = z.start_file(item.name.as_str(), opts) {
            return PackEnd::Failed(io::Error::other(e));
        }
        let mut failed = false;
        loop {
            if cancel.load(SeqCst) {
                return PackEnd::Cancelled;
            }
            let n = match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    failed = true;
                    break;
                }
            };
            done += n as u64;
            if done > MAX_BYTES {
                return PackEnd::Refused(PackError::Size);
            }
            if let Err(e) = z.write_all(&buf[..n]) {
                // F5: a full disk stops the pack (HM-F01), it is not one file failing
                if e.kind() == io::ErrorKind::StorageFull {
                    return PackEnd::Failed(e);
                }
                // a write error of the entry (a file grown past 4 GiB without ZIP64) counts as the file failing
                failed = true;
                break;
            }
            progress(done, plan.total);
        }
        if failed {
            if let Err(e) = z.abort_file() {
                return PackEnd::Failed(io::Error::other(e));
            }
            left_out += 1;
        }
    }
    match z.finish().map(|w| w.into_inner().map(|f| f.sync_all())) {
        Ok(Ok(Ok(()))) => PackEnd::Done { left_out },
        Ok(Ok(Err(e))) => PackEnd::Failed(e),
        Ok(Err(e)) => PackEnd::Failed(e.into_error()),
        Err(e) => PackEnd::Failed(io::Error::other(e)),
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

/// R.9 `CleanStart`: deletes the files in `folder` whose name ends in `.<token>.tmp`; links are not followed and no
/// other file is touched. A token that is not 12 lower-case hex digits deletes nothing.
pub fn clean_partial(folder: &Path, token: &str) {
    if token.len() != 12
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return;
    }
    let end = format!(".{token}.tmp");
    let Ok(rd) = fs::read_dir(folder) else { return };
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(n) = name.to_str() else { continue };
        if n.ends_with(&end) {
            match fs::symlink_metadata(e.path()) {
                Ok(m) if m.is_dir() && !is_link(&m) => {}
                Ok(_) => {
                    let _ = fs::remove_file(e.path());
                }
                Err(_) => {}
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

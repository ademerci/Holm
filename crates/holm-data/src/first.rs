//! The disk side of `first-start.md` P2: the kind of start (step 1), the checked backup (steps 5 to 7), the
//! write permit the disk thread holds, and the removal of left-over `.partial` folders (step 6 and 9.3).

use crate::{fsx, hex};
use holm_crypto::Sha256;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

/// The literal folder name of `formats-files.md` 10.7 (conflict 6).
pub const BACKUP: &str = "backup-before-3.0.0";
/// The last number of the name search (*Limits*).
pub const MAX_NAME: u32 = 999;
/// Room needed beyond the sum of the sizes (*Limits*).
pub const SPARE: u64 = 16 * 1024 * 1024;
/// A running backup checks the stop time after each such block.
const BLOCK: usize = 1024 * 1024;

/// The kind of start (*State*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartKind {
    Unknown,
    New,
    Same,
    NewVersion,
    TakeOver,
}

/// The permit as the disk thread and the core's copy hold it (*State*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermitState {
    Quiet,
    BackingUp,
    Open,
    Never,
}

/// Why a backup failed (`BackupFailed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupCause {
    NoSpace,
    NoRights,
    Changed,
    Mismatch,
    Other,
}

impl BackupCause {
    /// The <cause> words of `first.backup-failed` (*proposals*).
    pub fn words(self) -> &'static str {
        match self {
            BackupCause::NoSpace => "not enough space",
            BackupCause::NoRights => "no rights",
            BackupCause::Changed => "a file changed",
            BackupCause::Mismatch => "the copy didn't match",
            BackupCause::Other => "an error",
        }
    }
}

/// What the disk thread knows of `settings.json` after reading it with no permit (step 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsSeen {
    /// Missing or failed for good (damaged, too large, a link).
    Absent,
    /// Failed with a passing cause (busy, no rights).
    Passing,
    /// Loaded; the raw value of `Holm3`, `None` when the member is missing or not a text.
    Loaded(Option<String>),
}

/// P2, step 1. `any_data`: at least one data file exists (`data_files` is not empty).
pub fn decide_kind(settings: &SettingsSeen, any_data: bool, this_version: &str) -> StartKind {
    if !any_data {
        return StartKind::New;
    }
    match settings {
        SettingsSeen::Passing => StartKind::Unknown,
        SettingsSeen::Loaded(Some(v)) if v == this_version => StartKind::Same,
        SettingsSeen::Loaded(Some(v)) if version_ok(v) => StartKind::NewVersion,
        _ => StartKind::TakeOver,
    }
}

/// `MAJOR.MINOR.PATCH`, each part digits only (`formats-files.md` 5.6).
pub fn version_ok(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The first permit of the disk thread (step 1): `never` for the self-test and `Unsure`.
pub fn first_permit(kind: StartKind, never: bool, store_unfinished: bool) -> PermitState {
    if never {
        PermitState::Never
    } else if kind == StartKind::Same && !store_unfinished {
        PermitState::Open
    } else {
        PermitState::Quiet
    }
}

/// The permit the disk thread holds. Only `Open` lets a save through (`storage.md` S2).
#[derive(Debug)]
pub struct Permit {
    pub kind: StartKind,
    pub state: PermitState,
    /// The last backup of this start succeeded.
    pub backed_up: bool,
}

impl Permit {
    pub fn new(kind: StartKind, never: bool) -> Self {
        Self {
            kind,
            state: first_permit(kind, never, false),
            backed_up: false,
        }
    }
    /// `Disk::Backup` taken: `BackingUp` from that moment (effects table).
    pub fn backing_up(&mut self) {
        if self.state != PermitState::Never {
            self.state = PermitState::BackingUp;
        }
    }
    pub fn backup_result(&mut self, ok: bool) {
        self.backed_up = ok;
    }
    /// `Disk::OpenPermit`: ignored on a take-over unless the last backup succeeded, and never out of `Never`.
    /// Returns true when the permit changed to `Open`.
    pub fn open(&mut self) -> bool {
        let refuse = self.state == PermitState::Never
            || self.state == PermitState::Open
            || self.kind == StartKind::Unknown
            || (self.kind == StartKind::TakeOver && !self.backed_up);
        if refuse {
            return false;
        }
        self.state = PermitState::Open;
        true
    }
    pub fn may_save(&self) -> bool {
        self.state == PermitState::Open
    }
}

/// One data file: its path relative to the data folder with `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFile {
    pub rel: String,
    pub path: PathBuf,
}

const TOP: [&str; 6] = [
    "settings.json",
    "chats.json",
    "account.json",
    "totp.json",
    "achievements.json",
    "secret.key",
];

/// A set-aside copy of 2.10.1 or of new Holm (`formats-files.md` 10.6).
fn set_aside(name: &str) -> bool {
    TOP[..5].iter().any(|f| {
        name.strip_prefix(f).is_some_and(|rest| {
            rest == ".corrupt" || rest == ".unreadable" || rest.starts_with(".unreadable-")
        })
    })
}

/// The data files of *State*, sorted by path ordinal, and the number of links left out. Only regular files count;
/// links are never followed.
pub fn data_files(folder: &Path) -> io::Result<(Vec<DataFile>, usize)> {
    let mut out = Vec::new();
    let mut links = 0;
    for e in read_dir_sorted(folder)? {
        let name = e.0;
        let m = fsx::lstat(&e.1)?;
        let Some(m) = m else { continue };
        if (name == "designs" || name == "Later") && !fsx::is_link(&m) && m.is_dir() {
            walk(&e.1, &name, &mut out, &mut links)?;
        } else if TOP.contains(&name.as_str()) || set_aside(&name) {
            if fsx::is_link(&m) {
                links += 1;
            } else if m.is_file() {
                out.push(DataFile {
                    rel: name,
                    path: e.1,
                });
            }
        } else if (name == "designs" || name == "Later") && fsx::is_link(&m) {
            links += 1;
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok((out, links))
}

fn read_dir_sorted(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        // shortcut: names that are not UTF-8 are left out; such files are no data files of Holm.
        if let Some(n) = e.file_name().to_str() {
            v.push((n.to_string(), e.path()));
        }
    }
    v.sort();
    Ok(v)
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<DataFile>, links: &mut usize) -> io::Result<()> {
    for (name, path) in read_dir_sorted(dir)? {
        let Some(m) = fsx::lstat(&path)? else {
            continue;
        };
        let r = format!("{rel}/{name}");
        if fsx::is_link(&m) {
            *links += 1;
        } else if m.is_dir() {
            walk(&path, &r, out, links)?;
        } else if m.is_file() {
            out.push(DataFile { rel: r, path });
        }
    }
    Ok(())
}

/// Size and lower-case hex SHA-256 of a file, opened without following links.
pub fn sum(path: &Path, stop: &dyn Fn() -> bool) -> Result<(u64, String), BackupCause> {
    let mut f = fsx::open_nofollow(path).map_err(|e| match e {
        fsx::OpenFault::Io(e) => cause(&e),
        _ => BackupCause::Changed,
    })?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; BLOCK];
    let mut size = 0u64;
    loop {
        if stop() {
            return Err(BackupCause::Other);
        }
        let n = f.read(&mut buf).map_err(|e| cause(&e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((size, hex(&h.finish())))
}

fn cause(e: &io::Error) -> BackupCause {
    match fsx::save_error(e) {
        crate::SaveError::DiskFull => BackupCause::NoSpace,
        crate::SaveError::NoRights => BackupCause::NoRights,
        _ => BackupCause::Other,
    }
}

/// One line of `contents.txt` (`storage.md` S8).
pub type Line = (String, u64, String);

/// The text of `contents.txt`: `<sha256> <size> <path>` LF, sorted by path ordinal.
pub fn contents_text(lines: &[Line]) -> String {
    let mut v: Vec<&Line> = lines.iter().collect();
    v.sort_by(|a, b| a.2.cmp(&b.2));
    v.iter().map(|(h, s, p)| format!("{h} {s} {p}\n")).collect()
}

/// Parses `contents.txt`; `None` when a line is not of that form.
pub fn parse_contents(text: &str) -> Option<Vec<Line>> {
    text.lines()
        .map(|l| {
            let mut it = l.splitn(3, ' ');
            let h = it.next()?;
            let s = it.next()?.parse().ok()?;
            let p = it.next()?;
            (h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
                .then(|| (h.to_string(), s, p.to_string()))
        })
        .collect()
}

/// `backup-before-3.0.0`, then `-2` … `-999`.
pub fn backup_name(n: u32) -> String {
    if n <= 1 {
        BACKUP.to_string()
    } else {
        format!("{BACKUP}-{n}")
    }
}

/// The finished backup folders by number, highest last; a `.partial` is never one.
pub fn finished_backups(folder: &Path) -> Vec<(u32, String)> {
    let mut v: Vec<(u32, String)> = read_dir_sorted(folder)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(n, p)| {
            let num = if n == BACKUP {
                1
            } else {
                n.strip_prefix(BACKUP)?
                    .strip_prefix('-')
                    .filter(|d| !d.starts_with('0') && d.bytes().all(|b| b.is_ascii_digit()))?
                    .parse()
                    .ok()
                    .filter(|x| (2..=MAX_NAME).contains(x))?
            };
            let m = fsx::lstat(&p).ok()??;
            (m.is_dir() && !fsx::is_link(&m)).then_some((num, n))
        })
        .collect();
    v.sort();
    v
}

/// The newest finished backup, for `Started` and the General page.
pub fn newest_backup(folder: &Path) -> Option<String> {
    finished_backups(folder).pop().map(|x| x.1)
}

fn partial(name: &str) -> bool {
    name.strip_prefix(BACKUP)
        .and_then(|r| r.strip_prefix(".partial-"))
        .is_some_and(|h| h.len() == 12 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Removes the unfinished folders of this document's pattern: regular files and folders only, links not followed.
pub fn remove_partials(folder: &Path) -> usize {
    let mut n = 0;
    for (name, path) in read_dir_sorted(folder).unwrap_or_default() {
        if partial(&name)
            && matches!(fsx::lstat(&path), Ok(Some(m)) if m.is_dir() && !fsx::is_link(&m))
            && remove_tree(&path).is_ok()
        {
            n += 1;
        }
    }
    n
}

fn remove_tree(dir: &Path) -> io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        match fsx::lstat(&p)? {
            // A link inside is removed as an entry, never followed.
            Some(m) if m.is_dir() && !fsx::is_link(&m) => remove_tree(&p)?,
            Some(m) if m.is_dir() => std::fs::remove_dir(&p)?,
            Some(_) => std::fs::remove_file(&p)?,
            None => {}
        }
    }
    std::fs::remove_dir(dir)
}

/// A finished backup.
#[derive(Debug, PartialEq, Eq)]
pub struct Done {
    pub name: String,
    /// Links left out (one `error.log` line `backup-link-skipped`).
    pub links_skipped: bool,
}

/// Steps 5 to 7. `free_space` answers the free bytes of the volume (`None`: the check is skipped); `stop` is the
/// shared stop time of P3, step 4; `random` gives the 12 hex digits of the `.partial` name.
pub fn backup(
    folder: &Path,
    free_space: &dyn Fn(&Path) -> Option<u64>,
    stop: &dyn Fn() -> bool,
    random: [u8; 6],
) -> Result<Done, BackupCause> {
    let (files, links) = data_files(folder).map_err(|e| cause(&e))?;
    let links_skipped = links > 0;
    // Step 5.
    let mut lines: Vec<Line> = Vec::with_capacity(files.len());
    for f in &files {
        let (s, h) = sum(&f.path, stop)?;
        lines.push((h, s, f.rel.clone()));
    }
    let want = contents_text(&lines);
    for (_, name) in finished_backups(folder) {
        if matches(&folder.join(&name), &want, &lines, stop) {
            return Ok(Done {
                name,
                links_skipped,
            });
        }
    }
    // Step 6.
    remove_partials(folder);
    let total: u64 = lines.iter().map(|l| l.1).sum();
    if free_space(folder).is_some_and(|free| free < total.saturating_add(SPARE)) {
        return Err(BackupCause::NoSpace);
    }
    let part = folder.join(format!("{BACKUP}.partial-{}", hex(&random)));
    fsx::ensure_private_dir(&part).map_err(|e| cause(&e))?;
    for (f, (h, _, rel)) in files.iter().zip(&lines) {
        copy_one(&f.path, &part, rel, stop)?;
        let (_, back) = sum(&part.join(rel), stop)?;
        if &back != h {
            return Err(BackupCause::Mismatch);
        }
    }
    // Step 7.
    for (f, (h, s, _)) in files.iter().zip(&lines) {
        if sum(&f.path, stop)? != (*s, h.clone()) {
            return Err(BackupCause::Changed);
        }
    }
    write_new(&part.join("contents.txt"), want.as_bytes())?;
    fsx::sync_dir(&part).map_err(|e| cause(&e))?;
    for n in 1..=MAX_NAME {
        let name = backup_name(n);
        let target = folder.join(&name);
        if fsx::lstat(&target).map_err(|e| cause(&e))?.is_some() {
            continue;
        }
        // shortcut: the free name is checked, then renamed; a name made in between by another program can be
        // taken over only if it is an empty folder (Linux). Use renameat2(RENAME_NOREPLACE) once holm-data may.
        std::fs::rename(&part, &target).map_err(|e| cause(&e))?;
        let _ = fsx::sync_dir(folder);
        return Ok(Done {
            name,
            links_skipped,
        });
    }
    Err(BackupCause::Other)
}

/// Step 5: the backup lists exactly these lines and each copy is there with that size and sum.
fn matches(dir: &Path, want: &str, lines: &[Line], stop: &dyn Fn() -> bool) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join("contents.txt")) else {
        return false;
    };
    if parse_contents(&text).is_none() || text != want {
        return false;
    }
    lines
        .iter()
        .all(|(h, s, rel)| sum(&dir.join(rel), stop).is_ok_and(|(s2, h2)| s2 == *s && &h2 == h))
}

fn copy_one(
    src: &Path,
    root: &Path,
    rel: &str,
    stop: &dyn Fn() -> bool,
) -> Result<(), BackupCause> {
    let mut dir = root.to_path_buf();
    let parts: Vec<&str> = rel.split('/').collect();
    for p in &parts[..parts.len() - 1] {
        dir.push(p);
        fsx::ensure_private_dir(&dir).map_err(|e| cause(&e))?;
    }
    let mut from = fsx::open_nofollow(src).map_err(|e| match e {
        fsx::OpenFault::Io(e) => cause(&e),
        _ => BackupCause::Changed,
    })?;
    let mut to =
        fsx::create_private_new(&dir.join(parts[parts.len() - 1])).map_err(|e| cause(&e))?;
    let mut buf = vec![0u8; BLOCK];
    loop {
        if stop() {
            return Err(BackupCause::Other);
        }
        let n = from.read(&mut buf).map_err(|e| cause(&e))?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n]).map_err(|e| cause(&e))?;
    }
    to.sync_all().map_err(|e| cause(&e))?;
    if parts.len() > 1 {
        let _ = fsx::sync_dir(&dir);
    }
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), BackupCause> {
    let mut f = fsx::create_private_new(path).map_err(|e| cause(&e))?;
    f.write_all(bytes).map_err(|e| cause(&e))?;
    f.sync_all().map_err(|e| cause(&e))
}

#[cfg(test)]
mod tests;

//! Folder watches (C.26): the records of `ReadDirectoryChangesW`, and which events a change, a start or a lost batch
//! sends for the Downloads folder and the Screenshots folder.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use holm_platform::PlatformEvent;

const ADDED: u32 = 1;
const REMOVED: u32 = 2;
const RENAMED_OLD: u32 = 4;
const RENAMED_NEW: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added(String),
    Removed(String),
    Renamed(String, String),
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Parses `FILE_NOTIFY_INFORMATION` records (next offset, action, name length in bytes, UTF-16 name). A rename is one
/// change; an old name without its new one counts as removed, a new one alone as added. A broken record ends the list.
pub fn parse(buf: &[u8]) -> Vec<Change> {
    let mut out = Vec::new();
    let mut old: Option<String> = None;
    let mut at = 0usize;
    while let (Some(next), Some(action), Some(len)) =
        (u32_at(buf, at), u32_at(buf, at + 4), u32_at(buf, at + 8))
    {
        let Some(raw) = buf.get(at + 12..at + 12 + len as usize) else {
            break;
        };
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let name = String::from_utf16_lossy(&units);
        // Not recursive: a name with a separator is not directly in the folder.
        if !name.is_empty() && !name.contains('\\') {
            match action {
                ADDED => out.push(Change::Added(name)),
                REMOVED => out.push(Change::Removed(name)),
                RENAMED_OLD => {
                    if let Some(o) = old.replace(name) {
                        out.push(Change::Removed(o));
                    }
                }
                RENAMED_NEW => out.push(match old.take() {
                    Some(o) => Change::Renamed(o, name),
                    None => Change::Added(name),
                }),
                _ => {}
            }
        }
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    if let Some(o) = old {
        out.push(Change::Removed(o));
    }
    out
}

pub fn is_png(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".png")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Downloads,
    Screenshots,
}

/// One watch's last listing, so a lost batch can be compared.
pub struct Tracker {
    pub kind: Kind,
    pub dir: PathBuf,
    names: BTreeSet<String>,
}

impl Tracker {
    pub fn new(kind: Kind, dir: &Path) -> Self {
        Tracker {
            kind,
            dir: dir.to_path_buf(),
            names: BTreeSet::new(),
        }
    }

    fn path(&self, n: &str) -> PathBuf {
        self.dir.join(n)
    }

    /// The folder is there at the start of the watch.
    pub fn found(&mut self, names: BTreeSet<String>) -> Vec<PlatformEvent> {
        self.names = names;
        match self.kind {
            Kind::Downloads => vec![PlatformEvent::FolderListing(
                self.names.iter().map(|n| self.path(n)).collect(),
            )],
            Kind::Screenshots => vec![PlatformEvent::ShotFolderChanged {
                path: self.dir.clone(),
                named_only: false,
            }],
        }
    }

    /// The folder is missing at the start: its parent is watched.
    pub fn missing(&mut self) -> Vec<PlatformEvent> {
        match self.kind {
            Kind::Downloads => vec![PlatformEvent::FolderListing(Vec::new())],
            Kind::Screenshots => Vec::new(),
        }
    }

    /// The missing folder appeared, holding `names`.
    pub fn appeared(&mut self, names: BTreeSet<String>) -> Vec<PlatformEvent> {
        self.names = names;
        let mut out = Vec::new();
        if self.kind == Kind::Screenshots {
            out.push(PlatformEvent::ShotFolderChanged {
                path: self.dir.clone(),
                named_only: false,
            });
        }
        out.extend(self.names.iter().filter_map(|n| self.new_file(n)));
        out
    }

    fn new_file(&self, n: &str) -> Option<PlatformEvent> {
        match self.kind {
            Kind::Downloads => Some(PlatformEvent::FileAppeared(self.path(n))),
            Kind::Screenshots => is_png(n).then(|| PlatformEvent::ShotFile(self.path(n))),
        }
    }

    pub fn changes(&mut self, changes: Vec<Change>) -> Vec<PlatformEvent> {
        let mut out = Vec::new();
        for c in changes {
            match c {
                Change::Added(n) => {
                    out.extend(self.new_file(&n));
                    self.names.insert(n);
                }
                Change::Removed(n) => {
                    self.names.remove(&n);
                    if self.kind == Kind::Downloads {
                        out.push(PlatformEvent::FileDeleted(self.path(&n)));
                    }
                }
                Change::Renamed(o, n) => {
                    self.names.remove(&o);
                    match self.kind {
                        Kind::Downloads => {
                            out.push(PlatformEvent::FileRenamed(self.path(&o), self.path(&n)))
                        }
                        Kind::Screenshots => out.extend(self.new_file(&n)),
                    }
                    self.names.insert(n);
                }
            }
        }
        out
    }

    /// A lost batch: the new listing compared with the last one.
    pub fn relisted(&mut self, names: BTreeSet<String>) -> Vec<PlatformEvent> {
        let mut changes: Vec<Change> = self
            .names
            .difference(&names)
            .map(|n| Change::Removed(n.clone()))
            .collect();
        changes.extend(
            names
                .difference(&self.names)
                .map(|n| Change::Added(n.clone())),
        );
        self.changes(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(next: u32, action: u32, name: &str) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut r = Vec::new();
        r.extend(next.to_le_bytes());
        r.extend(action.to_le_bytes());
        r.extend((units.len() as u32).to_le_bytes());
        r.extend(units);
        r
    }

    fn chain(recs: &[(u32, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, (a, n)) in recs.iter().enumerate() {
            let mut r = record(0, *a, n);
            while !r.len().is_multiple_of(4) {
                r.push(0);
            }
            if i + 1 < recs.len() {
                let len = r.len() as u32;
                r[..4].copy_from_slice(&len.to_le_bytes());
            }
            out.extend(r);
        }
        out
    }

    #[test]
    fn records() {
        let b = chain(&[
            (ADDED, "a.zip"),
            (3, "a.zip"),
            (RENAMED_OLD, "a.zip"),
            (RENAMED_NEW, "b.zip"),
            (REMOVED, "c"),
            (ADDED, "sub\\x"),
            (RENAMED_OLD, "lonely"),
        ]);
        assert_eq!(
            parse(&b),
            [
                Change::Added("a.zip".into()),
                Change::Renamed("a.zip".into(), "b.zip".into()),
                Change::Removed("c".into()),
                Change::Removed("lonely".into()),
            ]
        );
        // A length past the end stops without a panic.
        let mut bad = record(0, ADDED, "abc");
        bad[8] = 200;
        assert!(parse(&bad).is_empty());
        assert!(parse(&[1, 2, 3]).is_empty());
    }

    fn set(n: &[&str]) -> BTreeSet<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn downloads() {
        let d = Path::new("D");
        let mut t = Tracker::new(Kind::Downloads, d);
        assert_eq!(t.missing(), [PlatformEvent::FolderListing(vec![])]);
        assert_eq!(
            t.appeared(set(&["x"])),
            [PlatformEvent::FileAppeared(d.join("x"))]
        );
        assert_eq!(
            t.changes(vec![Change::Renamed("x".into(), "y".into())]),
            [PlatformEvent::FileRenamed(d.join("x"), d.join("y"))]
        );
        assert_eq!(
            t.relisted(set(&["z"])),
            [
                PlatformEvent::FileDeleted(d.join("y")),
                PlatformEvent::FileAppeared(d.join("z"))
            ]
        );
        assert_eq!(
            t.found(set(&["a"])),
            [PlatformEvent::FolderListing(vec![d.join("a")])]
        );
    }

    #[test]
    fn screenshots() {
        let d = Path::new("S");
        let mut t = Tracker::new(Kind::Screenshots, d);
        assert!(t.missing().is_empty());
        let shot = PlatformEvent::ShotFolderChanged {
            path: d.to_path_buf(),
            named_only: false,
        };
        assert_eq!(
            t.appeared(set(&["a.PNG", "b.txt"])),
            [shot.clone(), PlatformEvent::ShotFile(d.join("a.PNG"))]
        );
        assert_eq!(
            t.changes(vec![
                Change::Added("c.png".into()),
                Change::Renamed("tmp".into(), "d.png".into()),
                Change::Removed("a.PNG".into()),
            ]),
            [
                PlatformEvent::ShotFile(d.join("c.png")),
                PlatformEvent::ShotFile(d.join("d.png"))
            ]
        );
        assert_eq!(t.found(set(&["old.png"])), [shot]);
    }
}

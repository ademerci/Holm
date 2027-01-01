//! The clipboard history and its rules (`tools.md` C1 to C6, TLA-016 to TLA-020, TLA-035).

use crate::common::units;
use unicode_segmentation::UnicodeSegmentation;

/// Entries kept (TLA-016).
pub const MAX_ENTRIES: usize = 20;
pub const MAX_TEXT: usize = 200_000;
pub const MAX_PIXELS: u64 = 40_000_000;
pub const PREVIEW: usize = 90;
/// Earlier numbers an entry keeps (C6).
const EARLIER: usize = 4;

/// The class of a copy by its format names (C1 step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Private,
    Skip,
    Ordinary,
}

/// Classes format names, compared exactly; `can_include` is the raw value of `CanIncludeInClipboardHistory`,
/// `None` when it could not be read. Private wins.
pub fn classify(names: &[&str], can_include: Option<&[u8]>) -> Mark {
    let has = |n: &str| names.contains(&n);
    if has("ExcludeClipboardContentFromMonitorProcessing") || has("x-kde-passwordManagerHint") {
        return Mark::Private;
    }
    let refused = has("CanIncludeInClipboardHistory")
        && can_include.is_none_or(|b| b.len() < 4 || b[..4] == [0, 0, 0, 0]);
    if has("Clipboard Viewer Ignore") || refused {
        Mark::Skip
    } else {
        Mark::Ordinary
    }
}

/// Whether the clipboard is watched at all (C1).
pub fn watched(
    history: bool,
    clear_passwords: bool,
    beam: bool,
    screenshots: bool,
    totp: bool,
) -> bool {
    history || clear_passwords || beam || screenshots || totp
}

/// One line of a text (C4): runs of white space and control characters become one space, trimmed, cut at a
/// whole character within `limit` UTF-16 code units, "…" without a space.
pub fn preview(text: &str, limit: usize) -> String {
    let mut flat = String::with_capacity(text.len().min(limit * 4));
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            if !flat.ends_with(' ') {
                flat.push(' ');
            }
        } else {
            flat.push(c);
        }
    }
    let flat = flat.trim();
    if units(flat) <= limit {
        return flat.to_owned();
    }
    let mut out = String::new();
    let mut n = 0;
    for g in flat.graphemes(true) {
        n += units(g);
        if n > limit {
            break;
        }
        out.push_str(g);
    }
    format!("{}…", out.trim_end())
}

/// The age of an entry, cut, not rounded (C4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    Now,
    Minutes(i64),
    Hours(i64),
    Days(i64),
}

pub fn age(ms: i64) -> Age {
    let s = ms.max(0) / 1000;
    match s {
        0..60 => Age::Now,
        60..3600 => Age::Minutes(s / 60),
        3600..86_400 => Age::Hours(s / 3600),
        _ => Age::Days(s / 86_400),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Picture(Picture),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub seq: u64,
    /// `Mono` time the entry last reached the top.
    pub time: i64,
    pub content: Content,
    /// Earlier clipboard numbers, newest last (C6).
    pub earlier: Vec<u64>,
}

impl Entry {
    fn renumber(&mut self, seq: u64, time: i64) {
        if self.seq != seq {
            self.earlier.push(self.seq);
            if self.earlier.len() > EARLIER {
                self.earlier.remove(0);
            }
        }
        self.seq = seq;
        self.time = time;
    }

    fn file(&self) -> Option<String> {
        match &self.content {
            Content::Picture(p) => Some(p.file.clone()),
            Content::Text(_) => None,
        }
    }
}

/// The history, newest first. Functions return the picture files to delete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub entries: Vec<Entry>,
    next_id: u64,
}

/// Whether a picture is small enough to record (C2).
pub fn picture_fits(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) <= MAX_PIXELS
}

impl History {
    fn trim(&mut self) -> Vec<String> {
        let gone = if self.entries.len() > MAX_ENTRIES {
            self.entries.split_off(MAX_ENTRIES)
        } else {
            Vec::new()
        };
        gone.iter().filter_map(Entry::file).collect()
    }

    fn new_entry(&mut self, seq: u64, time: i64, content: Content) -> Entry {
        self.next_id += 1;
        Entry {
            id: self.next_id,
            seq,
            time,
            content,
            earlier: Vec::new(),
        }
    }

    /// An Ordinary text read for change `seq` (C2). `own` is the number of Holm's last put-back.
    pub fn record_text(
        &mut self,
        seq: u64,
        text: &str,
        time: i64,
        own: Option<u64>,
    ) -> Vec<String> {
        if own == Some(seq) || text.trim().is_empty() || units(text) > MAX_TEXT {
            return Vec::new();
        }
        if let Some(p) = self
            .entries
            .iter()
            .position(|e| matches!(&e.content, Content::Text(t) if t == text))
        {
            let mut e = self.entries.remove(p);
            e.renumber(seq, time);
            self.entries.insert(0, e);
            return Vec::new();
        }
        let e = self.new_entry(seq, time, Content::Text(text.to_owned()));
        self.entries.insert(0, e);
        self.trim()
    }

    /// A saved picture arrives (`PictureSaved`): placed by its `seq`; one with the same size and digest goes.
    pub fn record_picture(&mut self, seq: u64, picture: Picture, time: i64) -> Vec<String> {
        let mut gone = Vec::new();
        if let Some(p) = self.entries.iter().position(|e| {
            matches!(&e.content, Content::Picture(o)
                if o.width == picture.width && o.height == picture.height && o.digest == picture.digest)
        }) {
            gone.extend(self.entries.remove(p).file());
        }
        let at = self
            .entries
            .iter()
            .position(|e| e.seq < seq)
            .unwrap_or(self.entries.len());
        let e = self.new_entry(seq, time, Content::Picture(picture));
        self.entries.insert(at, e);
        gone.extend(self.trim());
        gone
    }

    /// A put-back was written with number `seq` (C4): it moves to the top.
    pub fn put_back(&mut self, id: u64, seq: u64, time: i64) {
        if let Some(p) = self.entries.iter().position(|e| e.id == id) {
            let mut e = self.entries.remove(p);
            e.renumber(seq, time);
            self.entries.insert(0, e);
        }
    }

    pub fn remove(&mut self, id: u64) -> Vec<String> {
        match self.entries.iter().position(|e| e.id == id) {
            Some(p) => self.entries.remove(p).file().into_iter().collect(),
            None => Vec::new(),
        }
    }

    pub fn clear(&mut self) -> Vec<String> {
        std::mem::take(&mut self.entries)
            .iter()
            .filter_map(Entry::file)
            .collect()
    }

    /// `KeyTaken(seq)` (C6): removes the entry that has or had `seq`. Returns the numbers to clear (`seq`, and
    /// the entry's own if newer) and the file to delete.
    pub fn key_taken(&mut self, seq: u64) -> (Vec<u64>, Vec<String>) {
        let mut clears = vec![seq];
        let Some(p) = self
            .entries
            .iter()
            .position(|e| e.seq == seq || e.earlier.contains(&seq))
        else {
            return (clears, Vec::new());
        };
        let e = self.entries.remove(p);
        if e.seq > seq {
            clears.push(e.seq);
        }
        (clears, e.file().into_iter().collect())
    }
}

/// The password wipe of C3 (wipe state table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Wipe {
    #[default]
    Idle,
    Waiting(u64),
    Clearing(u64),
}

/// What a wipe event asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WipeDo {
    Nothing,
    /// Arm `Tools(Wipe)` 30 s from now (re-armed on a new password).
    Arm,
    Disarm,
    /// `ClearClipboard(if_seq)`.
    Clear(u64),
    /// "Password cleared from the clipboard".
    Cleared,
    /// The failure card.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WipeEvent {
    Check(u64, Mark),
    Fired,
    Cleared,
    Moved,
    Busy,
    SwitchOff,
    Ending,
}

/// 30 s after the password was copied.
pub const WIPE_AFTER: i64 = 30_000;

impl Wipe {
    pub fn on(self, ev: WipeEvent) -> (Wipe, WipeDo) {
        use {Wipe::*, WipeEvent as E};
        match (self, ev) {
            (_, E::Check(seq, Mark::Private)) => (Waiting(seq), WipeDo::Arm),
            (Waiting(_), E::Check(..)) => (Idle, WipeDo::Disarm),
            (Waiting(seq), E::Fired) => (Clearing(seq), WipeDo::Clear(seq)),
            (Waiting(_), E::SwitchOff) => (Idle, WipeDo::Disarm),
            (Waiting(seq), E::Ending) => (Idle, WipeDo::Clear(seq)),
            (Clearing(_), E::Cleared) => (Idle, WipeDo::Cleared),
            (Clearing(_), E::Moved) => (Idle, WipeDo::Nothing),
            (Clearing(_), E::Busy) => (Idle, WipeDo::Failed),
            (Clearing(_), E::SwitchOff) => (Idle, WipeDo::Nothing),
            (s, _) => (s, WipeDo::Nothing),
        }
    }
}

#[cfg(test)]
mod tests;

//! `holm-data`: the files of the data folder (`docs/design/storage.md`, `formats-files.md`). It never finds the data
//! folder by itself: every function gets its path from the caller (`storage.md` S2, step 4).

pub mod aside;
pub mod chats;
pub mod doc;
pub mod first;
pub mod folder;
pub mod fsx;
pub mod gifs;
pub mod helpers;
pub mod log;
pub mod read;
pub mod seal;
pub mod settings;
pub mod totp;
pub mod write;

/// The units that are loaded and kept as a whole (`storage.md` *State*), in the order of that list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Settings,
    Identity,
    Chats,
    Account,
    Codes,
    Trophies,
    Designs,
    Holm3,
}

impl Part {
    /// The file that holds the part; `Designs` is a folder.
    pub fn file(self) -> &'static str {
        match self {
            Part::Settings | Part::Identity => "settings.json",
            Part::Chats => "chats.json",
            Part::Account => "account.json",
            Part::Codes => "totp.json",
            Part::Trophies => "achievements.json",
            Part::Designs => "designs",
            Part::Holm3 => "holm3.json",
        }
    }

    /// The read limit of *Limits* (proposals, conflict 2).
    pub fn limit(self) -> u64 {
        const MIB: u64 = 1024 * 1024;
        match self {
            Part::Settings | Part::Identity => 32 * MIB,
            Part::Chats => 128 * MIB,
            Part::Account => 16 * MIB,
            Part::Codes => 4 * MIB,
            Part::Trophies => MIB,
            Part::Designs => 64 * 1024,
            Part::Holm3 => 8 * MIB,
        }
    }
}

/// `sync.journal`'s limit (*Limits*).
pub const JOURNAL_LIMIT: u64 = 48 * 1024 * 1024;

/// Why a part could not be read: exactly the reasons of `storage.md` *Inputs and outputs*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadFailure {
    Link,
    NoFolder,
    TooLarge,
    Busy,
    NoRights,
    Damaged,
    Waiting,
    NoKey,
}

/// Why a save failed: exactly `SaveError` of `storage.md` *Inputs and outputs*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveError {
    Link,
    Changed,
    Seal,
    DiskFull,
    NoRights,
    Busy,
    TooLarge,
    /// The operating system's error number.
    Other(i32),
}

impl SaveError {
    /// The reason words of the row "A save keeps failing" (`storage.md` S6, rule 6).
    pub fn words(self) -> String {
        match self {
            SaveError::DiskFull => "disk full".into(),
            SaveError::NoRights => "no rights".into(),
            SaveError::Busy => "the file is in use".into(),
            SaveError::Link => "the file is a link".into(),
            SaveError::Other(n) => format!("error {n}"),
            SaveError::Changed | SaveError::Seal | SaveError::TooLarge => String::new(),
        }
    }
}

/// Lower-case hex of bytes.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Read and save retries: 1, 5 and 30 s, then every 5 minutes (`architecture.md` 7.5), in milliseconds.
pub fn retry_after(attempt: u32) -> u64 {
    match attempt {
        0 => 1_000,
        1 => 5_000,
        2 => 30_000,
        _ => 300_000,
    }
}

#[cfg(test)]
mod tests;

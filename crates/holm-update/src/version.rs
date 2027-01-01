//! Versions: the tag pattern of `formats-update.md` 2.1 and the label of `update.md` G.

use std::fmt;

/// Four whole numbers, compared part by part; a three-part tag is completed with `.0` (2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub [u32; 4]);

impl Version {
    /// Reads a tag by `\Av?[0-9]+\.[0-9]+\.[0-9]+(?:\.[0-9]+)?\z`, each part a signed 32-bit number.
    pub fn from_tag(tag: &str) -> Option<Version> {
        let rest = tag.strip_prefix('v').unwrap_or(tag);
        let parts: Vec<&str> = rest.split('.').collect();
        if !(3..=4).contains(&parts.len()) {
            return None;
        }
        let mut v = [0u32; 4];
        for (i, p) in parts.iter().enumerate() {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n: u64 = p.trim_start_matches('0').parse().unwrap_or(0);
            // A long run of leading zeros still fits: only the value counts.
            if p.trim_start_matches('0').len() > 10 || n > i32::MAX as u64 {
                return None;
            }
            v[i] = n as u32;
        }
        Some(Version(v))
    }

    /// The version of a build (`update.md` G): `X.Y.Z`, each part at most 65535.
    pub fn from_build(text: &str) -> Option<Version> {
        let v = Version::from_tag(text)?;
        let three = text.split('.').count() == 3 && !text.starts_with('v');
        (three && v.0.iter().all(|&p| p <= 65535)).then_some(v)
    }

    /// `VS_FIXEDFILEINFO` numbers `(dwFileVersionMS, dwFileVersionLS)` (`formats-update.md` 2.5); `None` past 65535.
    pub fn file_version(&self) -> Option<(u32, u32)> {
        if self.0.iter().any(|&p| p > 65535) {
            return None;
        }
        Some((self.0[0] << 16 | self.0[1], self.0[2] << 16 | self.0[3]))
    }
}

impl fmt::Display for Version {
    /// `X.Y.Z`, or four parts when the fourth is not 0.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d] = self.0;
        if d == 0 {
            write!(f, "{a}.{b}.{c}")
        } else {
            write!(f, "{a}.{b}.{c}.{d}")
        }
    }
}

/// The label of the Holm window (`update.md` G, UPD-014): `X.Y.Z • <island>`, or `X.Y.Z` without an island.
pub fn label(version: &str, island: &str) -> String {
    if island.is_empty() {
        version.to_owned()
    } else {
        format!("{version} \u{2022} {island}")
    }
}

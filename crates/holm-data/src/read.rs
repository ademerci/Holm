//! Reading one file of a part (`storage.md` S3, steps 1 to 4).

use crate::LoadFailure;
use crate::fsx::{self, OpenFault};
use std::io::Read as _;
use std::path::Path;

/// What one read gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    /// No file: a good read of "nothing".
    Missing,
    /// The bytes and their SHA-256, the "last seen" of S5, step 5.
    Got {
        bytes: Vec<u8>,
        sha256: [u8; 32],
    },
    Failed(LoadFailure),
}

/// Opens once without following links, checks type and size on the handle, then reads at most `limit` bytes.
pub fn read_file(path: &Path, limit: u64) -> Read {
    let f = match fsx::open_nofollow(path) {
        Ok(f) => f,
        Err(OpenFault::Missing) => return Read::Missing,
        Err(OpenFault::Link) => return Read::Failed(LoadFailure::Link),
        Err(OpenFault::Io(e)) => return Read::Failed(fsx::load_failure(&e)),
    };
    let m = match f.metadata() {
        Ok(m) => m,
        Err(e) => return Read::Failed(fsx::load_failure(&e)),
    };
    if !m.is_file() {
        return Read::Failed(LoadFailure::Damaged);
    }
    if m.len() > limit {
        return Read::Failed(LoadFailure::TooLarge);
    }
    let mut bytes = Vec::with_capacity(m.len() as usize);
    // One byte more than the limit tells a file that grew while it was read.
    match f.take(limit + 1).read_to_end(&mut bytes) {
        Ok(_) if bytes.len() as u64 > limit => Read::Failed(LoadFailure::TooLarge),
        Ok(_) => {
            let sha256 = holm_crypto::sha256(&[&bytes]);
            Read::Got { bytes, sha256 }
        }
        Err(e) => Read::Failed(fsx::load_failure(&e)),
    }
}

/// The SHA-256 of a file as it stands now: `Ok(None)` when it is missing (S5, step 5).
pub fn current_sha(path: &Path) -> Result<Option<[u8; 32]>, LoadFailure> {
    match read_file(path, u64::MAX / 2) {
        Read::Missing => Ok(None),
        Read::Got { sha256, .. } => Ok(Some(sha256)),
        Read::Failed(f) => Err(f),
    }
}

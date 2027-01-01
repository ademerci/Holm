//! `holm-update`: the Judge of `docs/design/update.md`. It opens no file or socket; it reads and writes only through
//! readers, writers and bytes handed to it. The program crate `holm` carries out the file and process work it orders.
//!
//! - [`judge`]: GitHub's answer into a [`CheckVerdict`] (A.6); [`redirect_target`] for every hop (2.3).
//! - [`sig::verify`]: the signature asset (E.7).
//! - [`DownloadCheck`], [`package::unpack_program`], [`verify_program`]: the download and the package (C.3, C.4).
//! - [`check_staged`]: the copy beside the program (C.7).
//! - [`plan`]: the plan (S5) and its paths (S3); [`helper`]: the helper's phases (D, T6).
//! - [`cleanup`]: the left-over names (H, T7). [`version`]: versions and the label (G).

mod check;
pub mod cleanup;
pub mod helper;
pub mod inflate;
pub mod package;
pub mod pe;
pub mod plan;
pub mod sig;
#[cfg(any(test, feature = "update-test"))]
pub mod test_keys;
pub mod version;

#[cfg(test)]
mod tests;

use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

pub use check::{
    BadAddress, CHECK_HEADERS, CheckError, CheckVerdict, DOWNLOAD_HEADER, LATEST_URL, MAX_ANSWER,
    MAX_PACKAGE, MAX_SIGNATURE, Offer, REPOSITORY, check_address, judge, page_url, redirect_target,
};
pub use package::PackageRule;
pub use plan::{Id, Plan};
pub use version::{Version, label};

/// Why an install stopped (`update.md` S2), each with its row of table T3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallError {
    Network,
    DownloadFolder,
    Digest,
    Package(PackageRule),
    Signature,
    NotNewer,
    ProgramFolder,
    Disk,
    Helper,
}

impl InstallError {
    /// The row of table T3.
    pub fn row(self) -> u8 {
        match self {
            InstallError::Network | InstallError::DownloadFolder => 3,
            InstallError::Digest | InstallError::Package(_) => 4,
            InstallError::Signature => 5,
            InstallError::NotNewer => 6,
            InstallError::ProgramFolder => 7,
            InstallError::Disk => 8,
            InstallError::Helper => 9,
        }
    }
    /// The code of table T3.
    pub fn code(self) -> &'static str {
        match self {
            InstallError::Network | InstallError::DownloadFolder => "HM-I01",
            InstallError::Digest | InstallError::Signature => "HM-C01",
            InstallError::Package(_) | InstallError::NotNewer => "HM-P01",
            InstallError::ProgramFolder | InstallError::Disk | InstallError::Helper => "HM-F01",
        }
    }
}

/// Checks a download while it arrives (`formats-update.md` 4 *Download* steps 2 to 4, `update.md` C.4).
pub struct DownloadCheck {
    size: u64,
    want: [u8; 32],
    got: u64,
    hash: holm_crypto::Sha256,
    percent: u8,
}

impl DownloadCheck {
    /// Step 2: a `Content-Length` that is present must equal the size of the offer.
    pub fn new(offer: &Offer, content_length: Option<u64>) -> Result<DownloadCheck, InstallError> {
        if content_length.is_some_and(|n| n != offer.size()) {
            return Err(InstallError::Network);
        }
        Ok(DownloadCheck {
            size: offer.size(),
            want: *offer.sha256(),
            got: 0,
            hash: holm_crypto::Sha256::new(),
            percent: 0,
        })
    }

    /// Step 3: more bytes than the size end the download at once. Returns a new whole percent, if one was reached.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Option<u8>, InstallError> {
        self.got += bytes.len() as u64;
        if self.got > self.size {
            return Err(InstallError::Network);
        }
        self.hash.update(bytes);
        let p = (self.got * 100 / self.size) as u8;
        if p > self.percent {
            self.percent = p;
            return Ok(Some(p));
        }
        Ok(None)
    }

    /// Steps 3 and 4: fewer bytes at the end, then the digest.
    pub fn finish(self) -> Result<(), InstallError> {
        if self.got != self.size {
            return Err(InstallError::Network);
        }
        if self.hash.finish() != self.want {
            return Err(InstallError::Digest);
        }
        Ok(())
    }
}

/// C.2: the offer must be strictly higher than the running version.
pub fn still_newer(offer: &Offer, running: Version) -> Result<(), InstallError> {
    if offer.version() > running {
        Ok(())
    } else {
        Err(InstallError::NotNewer)
    }
}

/// A `Holm.exe` in `<temp>` that passed every check of C.4 (`update.md` S2). Only [`verify_program`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedPackage {
    id: Id,
    path: PathBuf,
    size: u64,
    sha256: [u8; 32],
    version: Version,
}

impl VerifiedPackage {
    pub fn id(&self) -> &Id {
        &self.id
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }
    pub fn version(&self) -> Version {
        self.version
    }
}

fn hash_all<R: Read>(r: &mut R) -> Result<(u64, [u8; 32]), InstallError> {
    let mut h = holm_crypto::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf).map_err(|_| InstallError::Disk)?;
        if k == 0 {
            return Ok((n, h.finish()));
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
}

/// Step 9 on the unpacked program at `path` (`<temp>/Holm-update-<id>/<id>/Holm.exe`, read through `exe`).
pub fn verify_program<R: Read + Seek>(
    offer: &Offer,
    id: Id,
    path: PathBuf,
    mut exe: R,
) -> Result<VerifiedPackage, InstallError> {
    pe::check_program(&mut exe, offer.version()).map_err(InstallError::Package)?;
    exe.seek(std::io::SeekFrom::Start(0))
        .map_err(|_| InstallError::Disk)?;
    let (size, sha256) = hash_all(&mut exe)?;
    Ok(VerifiedPackage {
        id,
        path,
        size,
        sha256,
        version: offer.version(),
    })
}

/// C.7: the staged copy again: digest and size (row 8), PE rules (row 4), strictly higher (row 6).
pub fn check_staged<R: Read + Seek>(
    package: &VerifiedPackage,
    running: Version,
    mut staged: R,
) -> Result<(), InstallError> {
    let (size, sha256) = hash_all(&mut staged)?;
    if size != package.size || sha256 != package.sha256 {
        return Err(InstallError::Disk);
    }
    staged
        .seek(std::io::SeekFrom::Start(0))
        .map_err(|_| InstallError::Disk)?;
    pe::check_program(&mut staged, package.version).map_err(InstallError::Package)?;
    if package.version <= running {
        return Err(InstallError::NotNewer);
    }
    Ok(())
}

/// Lower-case hex of a digest.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

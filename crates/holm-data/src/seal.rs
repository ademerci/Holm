//! Sealing at rest (`storage.md` S7, `formats-files.md` 4). No cryptography here: the Linux seal goes through
//! `holm-crypto`, the Windows seal (`CryptProtectData`) is handed in by the backend (`crates.md` E1 rule 5).

use holm_crypto::{CryptoError, LocalKey, Purpose, SecretBytes};

/// The system seal for the current user.
pub trait SystemSeal: Send + Sync {
    fn seal(&self, purpose: Purpose, plain: &[u8]) -> Result<Vec<u8>, CryptoError>;
    /// A seal that does not open (another user, another computer, wrong purpose) is refused.
    fn open(&self, purpose: Purpose, sealed: &[u8]) -> Result<SecretBytes, CryptoError>;
}

/// The Linux seal with `secret.key` (4.3).
pub struct KeyFileSeal(pub LocalKey);

impl SystemSeal for KeyFileSeal {
    fn seal(&self, purpose: Purpose, plain: &[u8]) -> Result<Vec<u8>, CryptoError> {
        holm_crypto::seal_local(&self.0, purpose, plain)
    }
    fn open(&self, purpose: Purpose, sealed: &[u8]) -> Result<SecretBytes, CryptoError> {
        holm_crypto::open_local(&self.0, purpose, sealed)
    }
}

/// The 4.4 text of a sealed value: standard Base64 with padding.
pub fn seal_text(
    s: &dyn SystemSeal,
    purpose: Purpose,
    plain: &[u8],
) -> Result<String, CryptoError> {
    Ok(holm_base::base64::encode(&s.seal(purpose, plain)?))
}

/// Opens a 4.4 text; bad Base64 is `Damaged`.
pub fn open_text(
    s: &dyn SystemSeal,
    purpose: Purpose,
    text: &str,
) -> Result<SecretBytes, CryptoError> {
    let b = holm_base::base64::decode(text).ok_or(CryptoError::Damaged)?;
    s.open(purpose, &b)
}

const TOTP_MARK: &str = "HOLMTOTP1.";

/// `totp.json` (8): `HOLMTOTP1.` + Base64 of the seal of the UTF-8 JSON list. Never written unsealed.
pub fn totp_file(s: &dyn SystemSeal, list_json: &[u8]) -> Result<Vec<u8>, CryptoError> {
    Ok(format!(
        "{TOTP_MARK}{}",
        seal_text(s, Purpose::TotpStore, list_json)?
    )
    .into_bytes())
}

/// Opens `totp.json`: white space at both ends removed, the mark, Base64, the seal. Any failure refuses the file.
pub fn open_totp_file(s: &dyn SystemSeal, file: &[u8]) -> Result<SecretBytes, CryptoError> {
    let text = std::str::from_utf8(file).map_err(|_| CryptoError::Damaged)?;
    let rest = text
        .trim()
        .strip_prefix(TOTP_MARK)
        .ok_or(CryptoError::Damaged)?;
    open_text(s, Purpose::TotpStore, rest)
}

#[cfg(unix)]
pub use key::*;

#[cfg(unix)]
mod key {
    use crate::{fsx, hex};
    use holm_crypto::LocalKey;
    use std::io::{Read as _, Write as _};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    /// What `secret.key` is (4.3).
    pub enum KeyFile {
        Missing,
        Accepted(LocalKey),
        /// Never replaced and never changed.
        Refused,
    }

    fn euid() -> Option<u32> {
        std::fs::metadata("/proc/self").ok().map(|m| m.uid())
    }

    /// The data folder must not be a link, must be a folder of the effective user; it is set to 0700 through its handle.
    pub fn folder_ok(folder: &Path) -> bool {
        let Ok(Some(m)) = fsx::lstat(folder) else {
            return false;
        };
        if fsx::is_link(&m) || !m.is_dir() || Some(m.uid()) != euid() {
            return false;
        }
        std::fs::File::open(folder)
            .and_then(|f| f.set_permissions(std::fs::Permissions::from_mode(0o700)))
            .is_ok()
    }

    /// Reads `secret.key` by the checks of 4.3, on the opened file, not by path. Opening never creates a key.
    pub fn load_key(folder: &Path) -> KeyFile {
        if !folder_ok(folder) {
            return KeyFile::Refused;
        }
        let f = match fsx::open_nofollow(&folder.join("secret.key")) {
            Ok(f) => f,
            Err(fsx::OpenFault::Missing) => return KeyFile::Missing,
            Err(_) => return KeyFile::Refused,
        };
        let Ok(m) = f.metadata() else {
            return KeyFile::Refused;
        };
        if !m.is_file() || Some(m.uid()) != euid() || m.mode() & 0o077 != 0 || m.len() != 32 {
            return KeyFile::Refused;
        }
        let mut b = [0u8; 32];
        let mut extra = [0u8; 1];
        let mut r = f;
        if r.read_exact(&mut b).is_err() || r.read(&mut extra).map_or(true, |n| n != 0) {
            return KeyFile::Refused;
        }
        KeyFile::Accepted(LocalKey::from_bytes(b))
    }

    /// Makes a new `secret.key` (4.3): a private helper `.secret-<16 hex>.tmp`, forced to the disk, published with
    /// `link(2)`; when the name exists another process won and its key is used. Only on a file system without hard
    /// links a rename that does not overwrite is tried. The helper is deleted in every case; then the folder is
    /// forced to the disk. The caller has checked that no sealed value exists (`storage.md` S7, step 3).
    pub fn create_key(folder: &Path) -> Option<LocalKey> {
        if !folder_ok(folder) {
            return None;
        }
        let key = holm_crypto::random_bytes::<32>().ok()?;
        let tag = holm_crypto::random_bytes::<8>().ok()?;
        let helper = folder.join(format!(".secret-{}.tmp", hex(&tag)));
        let target = folder.join("secret.key");
        let written = fsx::create_private_new(&helper).and_then(|mut f| {
            f.write_all(&key)?;
            f.sync_all()
        });
        let published = written.and_then(|_| match std::fs::hard_link(&helper, &target) {
            Err(e) if matches!(e.raw_os_error(), Some(1 | 18 | 31 | 95 | 38)) => {
                rename_noreplace(&helper, &target)
            }
            r => r,
        });
        let _ = std::fs::remove_file(&helper);
        match published {
            Ok(()) => {
                fsx::sync_dir(folder).ok()?;
                Some(LocalKey::from_bytes(key))
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match load_key(folder) {
                KeyFile::Accepted(k) => Some(k),
                _ => None,
            },
            Err(_) => None,
        }
    }

    /// A rename that never overwrites: `create_new` checks, then rename. shortcut: not atomic against a
    /// racing writer; only reached on file systems without hard links. Upgrade to `renameat2(RENAME_NOREPLACE)`
    /// once a crate row allows `rustix`.
    fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
        if fsx::lstat(to)?.is_some() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        std::fs::rename(from, to)
    }
}

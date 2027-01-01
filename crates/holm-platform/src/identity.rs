use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
#[cfg(unix)]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use zeroize::Zeroizing;

static KEY_GATE: Mutex<()> = Mutex::new(());

const VERSION_V1: u8 = 0x01;
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 1 + NONCE_LEN + TAG_LEN;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("{0}")]
    Crypto(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Keeping per-user secrets sealed to this computer/account and resolving the user's display name.
pub trait IdentityPlatform: Send + Sync {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError>;
    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError>;
    fn account_name(&self) -> String;
}

/// Unix/portable `secret.key` AES-256-GCM identity sealing (`[0x01][12B nonce][16B tag][ct]`).
#[derive(Debug, Clone)]
pub struct UnixIdentityPlatform {
    key_file: PathBuf,
}

impl UnixIdentityPlatform {
    pub fn new(folder: impl AsRef<Path>) -> Self {
        Self {
            key_file: folder.as_ref().join("secret.key"),
        }
    }

    /// Uses `<config_root>/Holm` matching C# `NoPlatformServices` (`SpecialFolder.ApplicationData` + `"Holm"`).
    pub fn default_for_user() -> Self {
        Self::new(default_config_root().join("Holm"))
    }

    pub fn key_file(&self) -> &Path {
        &self.key_file
    }

    /// Whether a Linux directory is a real directory (not a link) owned by this effective user
    /// (used for `XDG_RUNTIME_DIR`). Returns `false` on non-Linux systems.
    pub fn is_owned_by_current_user(directory: impl AsRef<Path>) -> bool {
        #[cfg(target_os = "linux")]
        {
            let path = directory.as_ref();
            let Some(s) = path.to_str() else {
                return false;
            };
            if s.trim().is_empty() || s.contains('\0') {
                return false;
            }
            let Ok(file) = open_linux_dir_nofollow(path) else {
                return false;
            };
            let Ok(meta) = file.metadata() else {
                return false;
            };
            use std::os::unix::fs::MetadataExt;
            meta.is_dir() && meta.uid() == linux_geteuid()
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = directory;
            false
        }
    }

    /// Parses the trimmed first comma-delimited GECOS field from `/etc/passwd` text for `username`.
    /// Does not truncate at 40 characters (matching `Holm.Platform/IIdentityPlatform.cs`).
    pub fn parse_gecos_name(passwd_text: &str, username: &str) -> Option<String> {
        if username.is_empty() {
            return None;
        }
        for line in passwd_text.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() > 4 && fields[0] == username {
                let full = fields[4].split(',').next().unwrap_or("").trim();
                if !full.is_empty() {
                    return Some(full.to_string());
                }
            }
        }
        None
    }

    fn load_or_create_key(&self, create: bool) -> Result<Zeroizing<[u8; KEY_LEN]>, IdentityError> {
        let _gate = KEY_GATE.lock().unwrap_or_else(|e| e.into_inner());

        let dir = self
            .key_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));

        if !create {
            match fs::symlink_metadata(dir) {
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    return Err(IdentityError::Crypto("No key on this computer."));
                }
                Err(e) => return Err(IdentityError::Io(e)),
                Ok(_) => {}
            }
        }
        ensure_private_directory(dir)?;

        if let Some(existing) = self.try_read_key()? {
            return Ok(existing);
        }
        if !create {
            return Err(IdentityError::Crypto("No key on this computer."));
        }

        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        aws_lc_rs::rand::fill(&mut *key)
            .map_err(|_| IdentityError::Crypto("Random generation failed."))?;

        let mut suffix = [0u8; 8];
        aws_lc_rs::rand::fill(&mut suffix)
            .map_err(|_| IdentityError::Crypto("Random generation failed."))?;
        let temp = dir.join(format!(".secret-{}.tmp", hex_lower(&suffix)));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        let write_res: Result<(), IdentityError> = (|| {
            let mut file = opts.open(&temp)?;
            file.write_all(&*key)?;
            file.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })();

        if let Err(err) = write_res {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }

        match fs::hard_link(&temp, &self.key_file) {
            Ok(()) => {
                let _ = fs::remove_file(&temp);
                Ok(key)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&temp);
                self.try_read_key()?.ok_or(IdentityError::Crypto(
                    "The identity key disappeared while it was being created.",
                ))
            }
            Err(e) => {
                if is_linux_no_hardlink_error(&e) {
                    if let Err(rename_err) = fs::rename(&temp, &self.key_file) {
                        let _ = fs::remove_file(&temp);
                        if fs::symlink_metadata(&self.key_file).is_ok() {
                            return self.try_read_key()?.ok_or(IdentityError::Crypto(
                                "The identity key disappeared while it was being created.",
                            ));
                        }
                        return Err(IdentityError::Io(rename_err));
                    }
                    Ok(key)
                } else if fs::symlink_metadata(&self.key_file).is_ok() {
                    let _ = fs::remove_file(&temp);
                    self.try_read_key()?.ok_or(IdentityError::Crypto(
                        "The identity key disappeared while it was being created.",
                    ))
                } else {
                    let _ = fs::remove_file(&temp);
                    Err(IdentityError::Io(e))
                }
            }
        }
    }

    fn try_read_key(&self) -> Result<Option<Zeroizing<[u8; KEY_LEN]>>, IdentityError> {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut opts = OpenOptions::new();
            opts.read(true)
                .custom_flags(LINUX_O_NOFOLLOW | LINUX_O_NONBLOCK);
            let mut file = match opts.open(&self.key_file) {
                Ok(f) => f,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) if e.raw_os_error() == Some(LINUX_ELOOP) => {
                    return Err(IdentityError::Crypto("Key file must not be a symlink."));
                }
                Err(e) => return Err(IdentityError::Io(e)),
            };
            verify_linux_handle(&file, false)?;
            let meta = file.metadata()?;
            if meta.len() != KEY_LEN as u64 {
                return Err(IdentityError::Crypto("Key file is invalid."));
            }
            let mut buf = Zeroizing::new([0u8; KEY_LEN + 1]);
            let mut total = 0usize;
            while total < buf.len() {
                let n = file.read(&mut buf[total..])?;
                if n == 0 {
                    break;
                }
                total += n;
            }
            if total != KEY_LEN {
                return Err(IdentityError::Crypto("Key file is invalid."));
            }
            let mut key = Zeroizing::new([0u8; KEY_LEN]);
            key.copy_from_slice(&buf[..KEY_LEN]);
            Ok(Some(key))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let meta = match fs::symlink_metadata(&self.key_file) {
                Ok(m) => m,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(IdentityError::Io(e)),
            };
            if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
                return Err(IdentityError::Crypto("Key file must not be a symlink."));
            }
            if !meta.is_file() {
                return Err(IdentityError::Crypto("Key file is invalid."));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if (meta.permissions().mode() & 0o077) != 0 {
                    return Err(IdentityError::Crypto("Key file permissions are too broad."));
                }
            }
            let bytes = Zeroizing::new(fs::read(&self.key_file)?);
            if bytes.len() != KEY_LEN {
                return Err(IdentityError::Crypto("Key file is invalid."));
            }
            let mut key = Zeroizing::new([0u8; KEY_LEN]);
            key.copy_from_slice(&bytes);
            Ok(Some(key))
        }
    }
}

impl IdentityPlatform for UnixIdentityPlatform {
    fn protect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
        let key = self.load_or_create_key(true)?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        aws_lc_rs::rand::fill(&mut nonce_bytes)
            .map_err(|_| IdentityError::Crypto("Random generation failed."))?;

        let unbound = UnboundKey::new(&AES_256_GCM, &*key)
            .map_err(|_| IdentityError::Crypto("Invalid key."))?;
        let aead = LessSafeKey::new(unbound);

        let mut sealed = data.to_vec();
        let tag = aead
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(entropy),
                &mut sealed,
            )
            .map_err(|_| IdentityError::Crypto("Encryption failed."))?;

        let mut result = Vec::with_capacity(HEADER_LEN + sealed.len());
        result.push(VERSION_V1);
        result.extend_from_slice(&nonce_bytes);
        result.extend_from_slice(tag.as_ref());
        result.extend_from_slice(&sealed);
        Ok(result)
    }

    fn unprotect(&self, data: &[u8], entropy: &[u8]) -> Result<Vec<u8>, IdentityError> {
        if data.len() < HEADER_LEN || data[0] != VERSION_V1 {
            return Err(IdentityError::Crypto("Not sealed here."));
        }

        let key = self.load_or_create_key(false)?;
        let nonce = Nonce::try_assume_unique_for_key(&data[1..1 + NONCE_LEN])
            .map_err(|_| IdentityError::Crypto("Not sealed here."))?;
        let tag = &data[1 + NONCE_LEN..HEADER_LEN];
        let ciphertext = &data[HEADER_LEN..];

        let unbound = UnboundKey::new(&AES_256_GCM, &*key)
            .map_err(|_| IdentityError::Crypto("Invalid key."))?;
        let aead = LessSafeKey::new(unbound);

        let mut plain = vec![0u8; ciphertext.len()];
        aead.open_separate_gather(nonce, Aad::from(entropy), ciphertext, tag, &mut plain)
            .map_err(|_| IdentityError::Crypto("Unsealing failed."))?;
        Ok(plain)
    }

    fn account_name(&self) -> String {
        let passwd = fs::read_to_string("/etc/passwd").ok();
        let env_user = std::env::var("USER")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("LOGNAME").ok().filter(|s| !s.is_empty()))
            .or_else(|| std::env::var("USERNAME").ok().filter(|s| !s.is_empty()));

        if let Some(username) = env_user {
            if let Some(ref text) = passwd
                && let Some(full) = Self::parse_gecos_name(text, &username)
            {
                return full;
            }
            return username;
        }

        if let Some(uid) = current_real_uid_from_proc()
            && let Some(ref text) = passwd
            && let Some(username) = username_for_uid(text, uid)
        {
            return Self::parse_gecos_name(text, &username).unwrap_or(username);
        }

        String::new()
    }
}

fn current_real_uid_from_proc() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    parse_real_uid_from_proc_status(&status)
}

fn parse_real_uid_from_proc_status(status: &str) -> Option<u32> {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            return rest.split_whitespace().next()?.parse::<u32>().ok();
        }
    }
    None
}

fn username_for_uid(passwd_text: &str, uid: u32) -> Option<String> {
    let uid_str = uid.to_string();
    for line in passwd_text.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() > 2 && fields[2] == uid_str && !fields[0].is_empty() {
            return Some(fields[0].to_string());
        }
    }
    None
}

fn ensure_private_directory(dir: &Path) -> Result<(), IdentityError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
                return Err(IdentityError::Crypto(
                    "Key directory must not be a symlink.",
                ));
            }
            if !meta.is_dir() {
                return Err(IdentityError::Io(std::io::Error::new(
                    ErrorKind::AlreadyExists,
                    "Key directory path is not a directory.",
                )));
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(dir)?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(dir)?;
            }
        }
        Err(e) => return Err(IdentityError::Io(e)),
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = match open_linux_dir_nofollow(dir) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(LINUX_ELOOP) => {
                return Err(IdentityError::Crypto(
                    "Key directory must not be a symlink.",
                ));
            }
            Err(e) if e.raw_os_error() == Some(LINUX_ENOTDIR) => {
                return Err(IdentityError::Io(std::io::Error::new(
                    ErrorKind::AlreadyExists,
                    "Key directory path is not a directory.",
                )));
            }
            Err(e) => return Err(IdentityError::Io(e)),
        };
        verify_linux_handle(&file, true)?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o700));
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
const LINUX_ELOOP: i32 = 40;
#[cfg(target_os = "linux")]
const LINUX_ENOTDIR: i32 = 20;
#[cfg(target_os = "linux")]
const LINUX_O_NONBLOCK: i32 = 0x800;
#[cfg(all(target_os = "linux", any(target_arch = "arm", target_arch = "aarch64")))]
const LINUX_O_DIRECTORY: i32 = 0x4000;
#[cfg(all(target_os = "linux", any(target_arch = "arm", target_arch = "aarch64")))]
const LINUX_O_NOFOLLOW: i32 = 0x8000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "arm", target_arch = "aarch64"))
))]
const LINUX_O_DIRECTORY: i32 = 0x10000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "arm", target_arch = "aarch64"))
))]
const LINUX_O_NOFOLLOW: i32 = 0x20000;

#[cfg(target_os = "linux")]
fn linux_geteuid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    unsafe { geteuid() }
}

#[cfg(target_os = "linux")]
fn open_linux_dir_nofollow(dir: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(LINUX_O_DIRECTORY | LINUX_O_NOFOLLOW | LINUX_O_NONBLOCK)
        .open(dir)
}

#[cfg(target_os = "linux")]
fn verify_linux_handle(file: &fs::File, directory: bool) -> Result<(), IdentityError> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    if directory {
        if !meta.is_dir() {
            return Err(IdentityError::Io(std::io::Error::new(
                ErrorKind::AlreadyExists,
                "Key directory path is not a directory.",
            )));
        }
    } else if !meta.is_file() {
        return Err(IdentityError::Crypto(
            "Holm's identity key is not a regular private file.",
        ));
    }
    if meta.uid() != linux_geteuid() {
        return Err(IdentityError::Crypto(
            "Holm's identity key belongs to another user.",
        ));
    }
    if !directory && (meta.mode() & 0o077) != 0 {
        return Err(IdentityError::Crypto(
            "Key file permissions are too broad.",
        ));
    }
    Ok(())
}

fn is_linux_no_hardlink_error(err: &std::io::Error) -> bool {
    if err.kind() == ErrorKind::Unsupported {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        // EPERM (1), EXDEV (18), EMLINK (31), ENOSYS (38), EOPNOTSUPP (95)
        matches!(err.raw_os_error(), Some(1 | 18 | 31 | 38 | 95))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn is_windows_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn default_config_root() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(appdata);
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(profile).join("AppData").join("Roaming");
        }
        std::env::temp_dir()
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg);
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join(".config");
        }
        std::env::temp_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "holm_platform_test_{}_{}_{}",
                label,
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn protect_unprotect_roundtrip_and_wire_format() {
        let dir = TempDir::new("roundtrip");
        let id = UnixIdentityPlatform::new(dir.path());
        let entropy = b"WinNotch friends key";

        let plain = b"hello holm identity secret \x00\xff\x7f";
        let sealed1 = id.protect(plain, entropy).unwrap();
        let sealed2 = id.protect(plain, entropy).unwrap();

        assert_eq!(sealed1[0], 0x01);
        assert_eq!(sealed1.len(), 29 + plain.len());
        assert_ne!(&sealed1[1..13], &sealed2[1..13]);
        assert_eq!(id.unprotect(&sealed1, entropy).unwrap(), plain);
        assert_eq!(id.unprotect(&sealed2, entropy).unwrap(), plain);

        // Empty plaintext (0 bytes) produces exact 29-byte envelope.
        let empty_sealed = id.protect(&[], entropy).unwrap();
        assert_eq!(empty_sealed.len(), 29);
        assert_eq!(empty_sealed[0], 0x01);
        assert!(id.unprotect(&empty_sealed, entropy).unwrap().is_empty());
    }

    #[test]
    fn unprotect_rejects_wrong_entropy_aad() {
        let dir = TempDir::new("wrong_aad");
        let id = UnixIdentityPlatform::new(dir.path());
        let sealed = id.protect(b"secret", b"WinNotch friends key").unwrap();
        assert!(id.unprotect(&sealed, b"Holm account").is_err());
    }

    #[test]
    fn unprotect_rejects_tampered_nonce_tag_ciphertext_and_version() {
        let dir = TempDir::new("tamper");
        let id = UnixIdentityPlatform::new(dir.path());
        let entropy = b"WinNotch friends key";
        let sealed = id.protect(b"payload-data", entropy).unwrap();

        // Tamper version
        let mut bad_ver = sealed.clone();
        bad_ver[0] = 0x02;
        assert!(id.unprotect(&bad_ver, entropy).is_err());

        // Too short (< 29)
        assert!(id.unprotect(&sealed[..28], entropy).is_err());

        // Tamper nonce byte
        let mut bad_nonce = sealed.clone();
        bad_nonce[1] ^= 0x01;
        assert!(id.unprotect(&bad_nonce, entropy).is_err());

        // Tamper tag byte
        let mut bad_tag = sealed.clone();
        bad_tag[13] ^= 0x80;
        assert!(id.unprotect(&bad_tag, entropy).is_err());

        // Tamper ciphertext byte
        let mut bad_ct = sealed.clone();
        bad_ct[29] ^= 0x01;
        assert!(id.unprotect(&bad_ct, entropy).is_err());
    }

    #[test]
    fn unprotect_does_not_create_key_and_rejects_invalid_len() {
        let dir = TempDir::new("missing_key");
        let id = UnixIdentityPlatform::new(dir.path());
        let fake_blob = vec![0x01; 32];
        assert!(id.unprotect(&fake_blob, b"e").is_err());
        assert!(!dir.path().join("secret.key").exists());

        for bad_len in [31usize, 33usize] {
            let key_path = dir.path().join("secret.key");
            fs::write(&key_path, vec![0xAB; bad_len]).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600)).unwrap();
            }
            assert!(id.protect(b"x", b"e").is_err());
            assert!(id.unprotect(&fake_blob, b"e").is_err());
            fs::remove_file(&key_path).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_permissions_and_symlink_guards() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        // 1. Fresh subdir created with 0700 and secret.key with 0600
        let root = TempDir::new("unix_perms");
        let nested = root.path().join("sub");
        let id = UnixIdentityPlatform::new(&nested);
        let sealed = id.protect(b"hello", b"ent").unwrap();
        assert_eq!(id.unprotect(&sealed, b"ent").unwrap(), b"hello");

        let dir_mode = fs::symlink_metadata(&nested).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::symlink_metadata(nested.join("secret.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);

        // 2. Broad permissions (0644, 0640) rejected
        for broad in [0o644u32, 0o640u32] {
            fs::set_permissions(nested.join("secret.key"), fs::Permissions::from_mode(broad))
                .unwrap();
            let err = id.protect(b"a", b"b").unwrap_err().to_string();
            assert!(err.contains("permissions"), "unexpected err: {err}");
        }

        // 3. Symlinked secret.key rejected (both live and broken)
        let target = root.path().join("other.key");
        fs::write(&target, [7u8; 32]).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

        let sym_dir = root.path().join("sym_file");
        fs::create_dir_all(&sym_dir).unwrap();
        symlink(&target, sym_dir.join("secret.key")).unwrap();
        let sym_id = UnixIdentityPlatform::new(&sym_dir);
        let err = sym_id.protect(b"a", b"b").unwrap_err().to_string();
        assert!(err.contains("symlink"), "unexpected err: {err}");

        // Broken symlink
        fs::remove_file(&target).unwrap();
        let err_broken = sym_id.protect(b"a", b"b").unwrap_err().to_string();
        assert!(err_broken.contains("symlink"), "unexpected err: {err_broken}");
        let err_broken_unprotect = sym_id.unprotect(&sealed, b"ent").unwrap_err().to_string();
        assert!(
            err_broken_unprotect.contains("symlink"),
            "unexpected err: {err_broken_unprotect}"
        );

        // 4. Symlinked parent directory rejected
        let real_dir = root.path().join("real_dir");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = root.path().join("link_dir");
        symlink(&real_dir, &link_dir).unwrap();
        let link_dir_id = UnixIdentityPlatform::new(&link_dir);
        let err_dir = link_dir_id.protect(b"a", b"b").unwrap_err().to_string();
        assert!(err_dir.contains("symlink"), "unexpected err: {err_dir}");
    }

    #[test]
    fn concurrent_protect_creates_single_key() {
        let root = TempDir::new("concurrent");
        let target_dir = root.path().join("vault");
        let id = Arc::new(UnixIdentityPlatform::new(&target_dir));
        let entropy = b"WinNotch friends key";

        let mut handles = Vec::new();
        for i in 0..8usize {
            let id = Arc::clone(&id);
            handles.push(thread::spawn(move || {
                let msg = format!("worker-secret-{i}");
                let sealed = id.protect(msg.as_bytes(), entropy).unwrap();
                (msg, sealed)
            }));
        }

        let results: Vec<(String, Vec<u8>)> =
            handles.into_iter().map(|h| h.join().unwrap()).collect();
        for (msg, sealed) in &results {
            assert_eq!(id.unprotect(sealed, entropy).unwrap(), msg.as_bytes());
        }

        let entries: Vec<String> = fs::read_dir(&target_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["secret.key".to_string()]);
    }

    #[test]
    fn gecos_parser_and_proc_uid_fallback() {
        let passwd = "\
root:x:0:0:root:/root:/bin/bash
lena:x:1000:1000:Lena Hoffmann,Room 4,,:/home/lena:/bin/bash
blank:x:1001:1001:  ,,,:/home/blank:/bin/bash
short:x:1002:1002
long:x:1003:1003:Maximilian Alexander von Mustermann-Schulze-Bergmann,,,:/home/long:/bin/bash
";
        assert_eq!(
            UnixIdentityPlatform::parse_gecos_name(passwd, "lena"),
            Some("Lena Hoffmann".to_string())
        );
        assert_eq!(UnixIdentityPlatform::parse_gecos_name(passwd, "blank"), None);
        assert_eq!(
            UnixIdentityPlatform::parse_gecos_name(passwd, "missing"),
            None
        );
        assert_eq!(UnixIdentityPlatform::parse_gecos_name(passwd, "short"), None);
        // Must NOT truncate at 40 chars in UnixIdentityPlatform
        let long = UnixIdentityPlatform::parse_gecos_name(passwd, "long").unwrap();
        assert!(long.len() > 40);
        assert_eq!(long, "Maximilian Alexander von Mustermann-Schulze-Bergmann");

        let proc_status = "Name:\tholm\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\n";
        let uid = parse_real_uid_from_proc_status(proc_status).unwrap();
        assert_eq!(uid, 1000);
        assert_eq!(username_for_uid(passwd, uid), Some("lena".to_string()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn is_owned_by_current_user_checks_real_directory_only() {
        use std::os::unix::fs::symlink;

        let root = TempDir::new("owned_dir");
        let real = root.path().join("real");
        fs::create_dir_all(&real).unwrap();
        assert!(UnixIdentityPlatform::is_owned_by_current_user(&real));

        let link = root.path().join("link");
        symlink(&real, &link).unwrap();
        assert!(!UnixIdentityPlatform::is_owned_by_current_user(&link));

        let file = root.path().join("file");
        fs::write(&file, b"hi").unwrap();
        assert!(!UnixIdentityPlatform::is_owned_by_current_user(&file));
        assert!(!UnixIdentityPlatform::is_owned_by_current_user(
            root.path().join("missing")
        ));
        assert!(!UnixIdentityPlatform::is_owned_by_current_user(""));
        assert!(!UnixIdentityPlatform::is_owned_by_current_user("   "));
        assert!(!UnixIdentityPlatform::is_owned_by_current_user("bad\0dir"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rejects_fifo_and_widens_dir_mode_through_open_handle() {
        use std::ffi::CString;
        use std::os::unix::fs::PermissionsExt;

        unsafe extern "C" {
            fn mkfifo(path: *const std::ffi::c_char, mode: u32) -> i32;
        }

        let root = TempDir::new("fifo_key");
        let vault = root.path().join("vault");
        fs::create_dir_all(&vault).unwrap();
        fs::set_permissions(&vault, fs::Permissions::from_mode(0o755)).unwrap();

        let fifo = vault.join("secret.key");
        let c_fifo = CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

        let id = UnixIdentityPlatform::new(&vault);
        assert!(id.protect(b"abc", b"ent").is_err());

        // Vault directory permissions were tightened to 0o700 via fchmod on open fd.
        let dir_mode = fs::symlink_metadata(&vault).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
    }
}

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use aws_lc_rs::agreement::{ECDH_P256, ParsedPublicKey, ParsedPublicKeyFormat, UnparsedPublicKey};
use der::Decode;
use rand::{Rng, RngExt};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use spki::{ObjectIdentifier, SubjectPublicKeyInfoRef};
use url::{Host, Url};

use crate::diag::Diag;

static ALLOW_LOOPBACK_FOR_TESTS: AtomicBool = AtomicBool::new(false);
pub static TEST_LOOPBACK_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

static DANGEROUS_OPEN_EXTENSIONS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        // Windows executables, libraries, scripts, shortcuts, installers, control-panel & shell items
        ".exe",
        ".dll",
        ".bat",
        ".cmd",
        ".com",
        ".pif",
        ".scr",
        ".msi",
        ".msp",
        ".msix",
        ".appx",
        ".ps1",
        ".psm1",
        ".psd1",
        ".ps2",
        ".ps1xml",
        ".vbs",
        ".vbe",
        ".vb",
        ".js",
        ".jse",
        ".wsf",
        ".wsh",
        ".ws",
        ".wsc",
        ".hta",
        ".lnk",
        ".url",
        ".reg",
        ".inf",
        ".cpl",
        ".msc",
        ".chm",
        ".gadget",
        ".scf",
        ".settingcontent-ms",
        ".library-ms",
        ".application",
        ".jnlp",
        ".sct",
        ".shb",
        ".shs",
        ".appref-ms",
        ".psc1",
        ".job",
        ".ins",
        ".isp",
        ".ocx",
        ".sys",
        ".drv",
        ".ahk",
        ".au3",
        ".website",
        // Cross-platform / Unix / macOS / mobile executables, launchers, scripts & packages
        ".desktop",
        ".sh",
        ".bash",
        ".zsh",
        ".csh",
        ".ksh",
        ".fish",
        ".appimage",
        ".jar",
        ".py",
        ".pyw",
        ".pyc",
        ".rb",
        ".pl",
        ".pm",
        ".lua",
        ".tcl",
        ".php",
        ".phtml",
        ".command",
        ".app",
        ".apk",
        ".dmg",
        ".pkg",
        ".deb",
        ".rpm",
        ".run",
        ".bin",
        ".snap",
        ".flatpak",
        ".webloc",
        // systemd units: executable service entries a file manager may hand to systemctl
        ".service",
        ".socket",
        ".timer",
        ".target",
        ".mount",
        ".automount",
        ".swap",
        ".path",
        // Disk images that auto-mount and bypass MotW or host payloads
        ".iso",
        ".img",
        ".vhd",
        ".vhdx",
    ]
    .into_iter()
    .collect()
});

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6",
    "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const INVALID_ON_WINDOWS: &str = "\"<>|:*?\\/";

/// Shared security primitives for Holm: SSRF IP/URI guards, dangerous file-open extension
/// blocking, private Unix directory/file permissions (`0700`/`0600`), strict NIST P-256 SPKI
/// validation, and safe filename sanitization.
pub struct SecurityGuards;

impl SecurityGuards {
    pub const NIST_P256_OID: &'static str = "1.2.840.10045.3.1.7";
    const EC_PUBLIC_KEY_OID: &'static str = "1.2.840.10045.2.1";

    pub fn allow_loopback_for_tests() -> bool {
        ALLOW_LOOPBACK_FOR_TESTS.load(Ordering::Relaxed)
    }

    pub fn set_allow_loopback_for_tests(allow: bool) {
        ALLOW_LOOPBACK_FOR_TESTS.store(allow, Ordering::Relaxed);
    }

    pub fn test_loopback_lock() -> &'static Mutex<()> {
        &TEST_LOOPBACK_LOCK
    }

    /// True if opening `path_or_name` with the OS default handler could execute code,
    /// run a script, follow a shortcut/launcher, or mount a disk image.
    pub fn is_dangerous_open_extension(path_or_name: Option<&str>) -> bool {
        let Some(raw) = path_or_name else {
            return true;
        };
        if raw.trim().is_empty() {
            return true;
        }
        let trimmed = raw.trim().trim_end_matches(['.', ' ']);
        if trimmed.is_empty() {
            return true;
        }
        let file_part = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
        let Some(dot) = file_part.rfind('.') else {
            return false;
        };
        let ext = &file_part[dot..];
        if ext.len() <= 1 {
            return false;
        }
        DANGEROUS_OPEN_EXTENSIONS.contains(ext.to_ascii_lowercase().as_str())
    }

    /// True only for globally routable public IPv4/IPv6 addresses.
    pub fn is_public_ip(address: Option<IpAddr>) -> bool {
        let Some(addr) = address else {
            return false;
        };
        let addr = match addr {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            },
            IpAddr::V4(v4) => IpAddr::V4(v4),
        };

        match addr {
            IpAddr::V4(v4) => {
                let b = v4.octets();
                if b[0] == 0 {
                    return false; // 0.0.0.0/8 unspecified
                }
                if b[0] == 10 {
                    return false; // 10.0.0.0/8 RFC1918
                }
                if b[0] == 100 && (b[1] & 0xC0) == 64 {
                    return false; // 100.64.0.0/10 CGNAT
                }
                if b[0] == 127 {
                    return false; // 127.0.0.0/8 loopback
                }
                if b[0] == 169 && b[1] == 254 {
                    return false; // 169.254.0.0/16 link-local / cloud IMDS
                }
                if b[0] == 172 && (16..=31).contains(&b[1]) {
                    return false; // 172.16.0.0/12 RFC1918
                }
                if b[0] == 192 && b[1] == 0 && b[2] == 0 {
                    return false; // 192.0.0.0/24 IETF protocol assignments
                }
                if b[0] == 192 && b[1] == 0 && b[2] == 2 {
                    return false; // 192.0.2.0/24 TEST-NET-1
                }
                if b[0] == 192 && b[1] == 168 {
                    return false; // 192.168.0.0/16 RFC1918
                }
                if b[0] == 198 && (b[1] == 18 || b[1] == 19) {
                    return false; // 198.18.0.0/15 benchmarking
                }
                if b[0] == 198 && b[1] == 51 && b[2] == 100 {
                    return false; // 198.51.100.0/24 TEST-NET-2
                }
                if b[0] == 203 && b[1] == 0 && b[2] == 113 {
                    return false; // 203.0.113.0/24 TEST-NET-3
                }
                if b[0] >= 224 {
                    return false; // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved
                }
                true
            }
            IpAddr::V6(v6) => {
                if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                    return false;
                }
                let b = v6.octets();
                if (b[0] & 0xFE) == 0xFC {
                    return false; // fc00::/7 ULA
                }
                if b[0] == 0xFE && (b[1] & 0xC0) == 0x80 {
                    return false; // fe80::/10 link-local
                }
                if b[0] == 0xFF {
                    return false; // ff00::/8 multicast
                }
                // Only global unicast (2000::/3) is globally routable
                if (b[0] & 0xE0) != 0x20 {
                    return false;
                }
                if b[0] == 0x20 && b[1] == 0x01 && b[2] == 0x0D && b[3] == 0xB8 {
                    return false; // 2001:db8::/32 documentation
                }
                if b[0] == 0x20 && b[1] == 0x01 && b[2] == 0x00 && b[3] == 0x00 {
                    return false; // 2001::/32 Teredo
                }
                if b[0] == 0x20 && b[1] == 0x02 {
                    return false; // 2002::/16 6to4
                }
                true
            }
        }
    }

    fn is_loopback_ip(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
        }
    }

    pub fn is_allowed_connect_ip(ip: IpAddr, loopback_allowed: bool) -> bool {
        Self::is_public_ip(Some(ip)) || (loopback_allowed && Self::is_loopback_ip(ip))
    }

    /// Validates that `raw_url` is an absolute HTTPS URL without userinfo, query, or fragment,
    /// targeting a public host/IP (or loopback HTTP when `allow_loopback_when_testing` and the
    /// internal test hook are enabled).
    pub fn is_safe_public_https_uri(
        raw_url: Option<&str>,
        allow_loopback_when_testing: bool,
    ) -> bool {
        let loopback_allowed = allow_loopback_when_testing && Self::allow_loopback_for_tests();
        Self::is_safe_public_https_uri_with_loopback(raw_url, loopback_allowed)
    }

    /// Deterministic variant taking the resolved `loopback_allowed` boolean directly.
    pub fn is_safe_public_https_uri_with_loopback(
        raw_url: Option<&str>,
        loopback_allowed: bool,
    ) -> bool {
        let Some(raw) = raw_url else {
            return false;
        };
        let utf16_len = raw.encode_utf16().count();
        if raw.trim().is_empty()
            || !(8..=2048).contains(&utf16_len)
            || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return false;
        }
        // Reject empty '@', '?' and '#' markers too.
        if raw.contains('@') || raw.contains('?') || raw.contains('#') {
            return false;
        }
        let Ok(uri) = Url::parse(raw) else {
            return false;
        };
        if !uri.has_authority()
            || !uri.username().is_empty()
            || uri.password().is_some()
            || uri.query().is_some()
            || uri.fragment().is_some()
        {
            return false;
        }

        if uri.scheme() == "http" {
            if !loopback_allowed {
                return false;
            }
            return match uri.host() {
                Some(Host::Ipv4(v4)) => v4.is_loopback(),
                Some(Host::Ipv6(v6)) => Self::is_loopback_ip(IpAddr::V6(v6)),
                Some(Host::Domain(d)) => d.trim_end_matches('.').eq_ignore_ascii_case("localhost"),
                None => false,
            };
        }
        if uri.scheme() != "https" {
            return false;
        }

        match uri.host() {
            Some(Host::Ipv4(v4)) => {
                Self::is_allowed_connect_ip(IpAddr::V4(v4), loopback_allowed)
            }
            Some(Host::Ipv6(v6)) => {
                Self::is_allowed_connect_ip(IpAddr::V6(v6), loopback_allowed)
            }
            Some(Host::Domain(dom)) => {
                let host = dom.trim_end_matches('.');
                if host.eq_ignore_ascii_case("localhost") {
                    return loopback_allowed;
                }
                let lower = host.to_ascii_lowercase();
                !(!lower.contains('.')
                    || lower.ends_with(".local")
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".lan")
                    || lower.ends_with(".internal")
                    || lower.ends_with(".home")
                    || lower.ends_with(".test")
                    || lower.ends_with(".invalid"))
            }
            None => false,
        }
    }

    /// True if `server` belongs to third-party forks (HolyNotch / elifox) that Holm refuses to contact or accept cards from.
    pub fn is_blocked_fork_server(server: Option<&str>) -> bool {
        let Some(raw) = server else {
            return false;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Ok(uri) = Url::parse(trimmed) else {
            return false;
        };
        let Some(host_raw) = uri.host_str() else {
            return false;
        };
        let host = host_raw
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        host.contains("holynotch")
            || host == "elifox.ch"
            || host.ends_with(".elifox.ch")
            || host == "62-83-85-236.sslip.io"
            || host.ends_with(".62-83-85-236.sslip.io")
    }

    /// Alias of [`Self::is_blocked_fork_server`] matching C# `FriendIdentity.IsBlockedServer`.
    pub fn is_blocked_server(server: Option<&str>) -> bool {
        Self::is_blocked_fork_server(server)
    }

    /// True when `meta` describes a symbolic link or Windows reparse point.
    pub fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            meta.file_type().is_symlink()
                || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        }
        #[cfg(not(windows))]
        {
            meta.file_type().is_symlink()
        }
    }

    /// True when `path` is a symbolic link or reparse point (including a dangling link).
    /// A path that does not exist is not a link; an unreadable path is treated as untrusted (`true`).
    pub fn is_link(path: &Path) -> bool {
        match fs::symlink_metadata(path) {
            Ok(meta) => Self::is_reparse_or_symlink(&meta),
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(_) => true,
        }
    }

    /// Creates `path` and enforces mode `0700` on Unix, rejecting symlinks.
    pub fn ensure_private_directory(path: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            fs::create_dir_all(path)
        }
        #[cfg(unix)]
        {
            use std::fs::DirBuilder;
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

            match fs::symlink_metadata(path) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "Refusing to use symlinked private directory.",
                        ));
                    }
                    if !meta.is_dir() {
                        return Err(io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            "Private directory path exists and is not a directory.",
                        ));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    DirBuilder::new().recursive(true).mode(0o700).create(path)?;
                }
                Err(e) => return Err(e),
            }
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
            Ok(())
        }
    }

    /// Enforces mode `0600` on `path` on Unix (no-op on Windows). Symlinks are left untouched.
    pub fn set_private_permissions(path: &Path) {
        #[cfg(unix)]
        {
            if Self::is_link(path) {
                return;
            }
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        #[cfg(not(unix))]
        let _ = path;
    }

    /// Enforces mode `0600` through an open file handle (`fchmod`) on Unix (no-op on Windows).
    pub fn set_private_permissions_file(file: &File) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        }
        #[cfg(not(unix))]
        let _ = file;
    }

    /// Tightens existing non-symlink entries in Holm's data folder (`0700` for dirs, `0600` for files)
    /// on Unix without following symlinks (no-op on Windows).
    pub fn secure_data_folder(folder: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if Self::ensure_private_directory(folder).is_err() {
                return;
            }
            let Ok(entries) = fs::read_dir(folder) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                let mode = if meta.is_dir() { 0o700 } else { 0o600 };
                let _ = fs::set_permissions(&path, fs::Permissions::from_mode(mode));
            }
        }
        #[cfg(not(unix))]
        let _ = folder;
    }

    /// Creates a brand-new file with `O_CREAT | O_EXCL` and `0600` permissions on Unix.
    pub fn open_new_private_file(path: &Path) -> io::Result<File> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(path)
    }

    /// Atomically writes UTF-8 text to `path` via a `.tmp` sibling with `0600` permissions on Unix.
    pub fn write_private_text(path: &Path, content: &str) -> io::Result<()> {
        Self::write_private_file(path, content.as_bytes())
    }

    /// Atomically writes bytes to `path` via a `.tmp` sibling with `0600` permissions on Unix.
    pub fn write_private_file(path: &Path, content: &[u8]) -> io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let mut rnd = [0u8; 6];
        rand::rng().fill_bytes(&mut rnd);
        let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let mut temp_os = OsString::from(path.as_os_str());
        temp_os.push(format!(".{hex}.tmp"));
        let temp = PathBuf::from(temp_os);

        let write_res = (|| -> io::Result<()> {
            let mut f = Self::open_new_private_file(&temp)?;
            Self::set_private_permissions_file(&f);
            f.write_all(content)?;
            f.flush()?;
            drop(f);
            fs::rename(&temp, path)?;
            Self::set_private_permissions(path);
            Ok(())
        })();

        if write_res.is_err() {
            let _ = fs::remove_file(&temp);
        }
        write_res
    }

    /// Creates a uniquely named file inside `directory` using randomized naming,
    /// `create_new`, and `0600` permissions on Unix.
    pub fn create_private_temp_file(
        directory: &Path,
        extension: &str,
        prefix: Option<&str>,
    ) -> io::Result<(PathBuf, File)> {
        Self::ensure_private_directory(directory)?;
        let ext = if extension.is_empty() {
            String::new()
        } else if extension.starts_with('.') {
            extension.to_string()
        } else {
            format!(".{extension}")
        };
        let name_prefix = prefix.unwrap_or("");
        const ALPHANUM: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

        for attempt in 0..16 {
            let mut rng = rand::rng();
            let random: String = (0..11)
                .map(|_| ALPHANUM[rng.random_range(0..ALPHANUM.len())] as char)
                .collect();
            let candidate = directory.join(format!("{name_prefix}{random}{ext}"));
            match Self::open_new_private_file(&candidate) {
                Ok(file) => return Ok((candidate, file)),
                Err(_) if attempt < 15 => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("Couldn't create a private temporary file."))
    }

    /// Returns a user-private temporary directory for `sub_folder`.
    /// On Unix, prefers `$XDG_RUNTIME_DIR/holm/<sub_folder>` when verified non-symlink,
    /// mode `0700` (no group/other bits), and owned by the current user; otherwise falls back to
    /// `<Diag::folder()>/tmp/<sub_folder>` (`0700`).
    pub fn get_private_temp_directory(sub_folder: &str) -> io::Result<PathBuf> {
        Self::get_private_temp_directory_in(sub_folder, &Diag::folder())
    }

    pub fn get_private_temp_directory_in(
        sub_folder: &str,
        diag_folder: &Path,
    ) -> io::Result<PathBuf> {
        #[cfg(windows)]
        {
            let _ = diag_folder; // Windows keeps temp files under %TEMP%\Holm.
            let win_dir = std::env::temp_dir().join("Holm").join(sub_folder);
            fs::create_dir_all(&win_dir)?;
            Ok(win_dir)
        }
        #[cfg(unix)]
        {
            if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
                && Self::is_owned_private_dir(&xdg)
            {
                let root = xdg.join("holm");
                if Self::ensure_private_directory(&root).is_ok() {
                    let dir = root.join(sub_folder);
                    if Self::ensure_private_directory(&dir).is_ok() {
                        return Ok(dir);
                    }
                }
            }

            Self::ensure_private_directory(diag_folder)?;
            let tmp_root = diag_folder.join("tmp");
            Self::ensure_private_directory(&tmp_root)?;
            let fallback = tmp_root.join(sub_folder);
            Self::ensure_private_directory(&fallback)?;
            Ok(fallback)
        }
    }

    #[cfg(unix)]
    fn is_owned_private_dir(path: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;

        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return false;
        }
        let mode = meta.permissions().mode();
        if (mode & 0o077) != 0 {
            return false;
        }
        // POSIX chmod(2) succeeds only when the calling process owns the directory (or is root).
        fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777)).is_ok()
    }

    /// Strictly parses and validates a DER-encoded NIST P-256 `SubjectPublicKeyInfo` key:
    /// exact DER length (no trailing bytes), `id-ecPublicKey` algorithm OID, exact curve OID
    /// `1.2.840.10045.3.1.7`, and valid curve point on NIST P-256.
    pub fn import_p256_public_key(spki: &[u8]) -> Result<ParsedPublicKey, &'static str> {
        let info = SubjectPublicKeyInfoRef::from_der(spki)
            .map_err(|_| "Key is not valid DER SubjectPublicKeyInfo.")?;
        let ec_oid = ObjectIdentifier::new_unwrap(Self::EC_PUBLIC_KEY_OID);
        let p256_oid = ObjectIdentifier::new_unwrap(Self::NIST_P256_OID);

        if info.algorithm.oid != ec_oid {
            return Err("Key is not an EC public key.");
        }
        let Some(params) = info.algorithm.parameters else {
            return Err("Key curve parameters are missing.");
        };
        let Ok(curve_oid) = params.decode_as::<ObjectIdentifier>() else {
            return Err("Key curve is not a named curve OID.");
        };
        if curve_oid != p256_oid {
            return Err("Key curve is not NIST P-256.");
        }

        let parsed = ParsedPublicKey::try_from(&UnparsedPublicKey::new(&ECDH_P256, spki))
            .map_err(|_| "Key is not a valid NIST P-256 point.")?;
        if parsed.format() != ParsedPublicKeyFormat::X509 || parsed.alg() != &ECDH_P256 {
            return Err("Key is not NIST P-256 SPKI.");
        }
        Ok(parsed)
    }

    /// True iff `spki` is a valid DER-encoded NIST P-256 `SubjectPublicKeyInfo` key.
    pub fn is_p256_spki(spki: &[u8]) -> bool {
        Self::import_p256_public_key(spki).is_ok()
    }

    /// A plain filename that can only land in a target folder: strips path separators,
    /// replaces control chars, bidi direction marks, and Windows-forbidden chars with `'_'`,
    /// handles Windows reserved device names, and clips to 150 chars preserving extension.
    pub fn safe_file_name(name: Option<&str>) -> String {
        let normalized = name.unwrap_or("").replace('\\', "/");
        let base = match normalized.rfind('/') {
            Some(idx) => &normalized[idx + 1..],
            None => normalized.as_str(),
        };

        let mut cleaned: String = base
            .chars()
            .map(|c| {
                if c.is_control() || is_direction_mark(c) || INVALID_ON_WINDOWS.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();

        cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
        if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
            cleaned = "file".to_string();
        }

        let stem = match cleaned.rfind('.') {
            Some(idx) => &cleaned[..idx],
            None => cleaned.as_str(),
        };
        let upper_stem = stem.trim_end_matches([' ', '.']).to_ascii_uppercase();
        if RESERVED_WINDOWS_NAMES.contains(&upper_stem.as_str()) {
            cleaned.insert(0, '_');
        }

        if cleaned.chars().count() > 150 {
            let mut ext = match cleaned.rfind('.') {
                Some(idx) if idx + 1 < cleaned.len() => &cleaned[idx..],
                _ => "",
            };
            if ext.chars().count() > 20 {
                ext = "";
            }
            let keep = 150 - ext.chars().count();
            let prefix: String = cleaned.chars().take(keep).collect();
            cleaned = format!("{prefix}{ext}");
        }

        cleaned
    }
}

/// SSRF-hardened DNS resolver for `reqwest::Client`.
///
/// Validates IP literals and every DNS-resolved `SocketAddr` against
/// [`SecurityGuards::is_allowed_connect_ip`], rejecting empty results or any
/// resolution containing a non-allowed IP with `io::ErrorKind::PermissionDenied`.
#[derive(Debug, Clone, Copy)]
pub struct SafeDnsResolver {
    allow_loopback_when_testing: bool,
    force_allow_loopback: Option<bool>,
}

impl SafeDnsResolver {
    pub fn new(allow_loopback_when_testing: bool) -> Self {
        Self {
            allow_loopback_when_testing,
            force_allow_loopback: None,
        }
    }

    pub fn with_loopback_allowed(loopback_allowed: bool) -> Self {
        Self {
            allow_loopback_when_testing: loopback_allowed,
            force_allow_loopback: Some(loopback_allowed),
        }
    }

    fn loopback_allowed(&self) -> bool {
        self.force_allow_loopback
            .unwrap_or_else(|| self.allow_loopback_when_testing && SecurityGuards::allow_loopback_for_tests())
    }

    pub async fn resolve_and_validate(&self, host: &str) -> io::Result<Vec<SocketAddr>> {
        let stripped = host
            .trim()
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or_else(|| host.trim());
        if stripped.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Empty DNS hostname.",
            ));
        }

        let allow_loopback = self.loopback_allowed();
        if let Ok(ip) = IpAddr::from_str(stripped) {
            if SecurityGuards::is_allowed_connect_ip(ip, allow_loopback) {
                return Ok(vec![SocketAddr::new(ip, 0)]);
            }
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("Refusing connection to non-public address {ip}"),
            ));
        }

        let resolved: Vec<SocketAddr> = tokio::net::lookup_host((stripped, 0)).await?.collect();
        if resolved.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Host {stripped} resolved to no addresses"),
            ));
        }

        for addr in &resolved {
            if !SecurityGuards::is_allowed_connect_ip(addr.ip(), allow_loopback) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "Refusing connection to {stripped}: resolved to disallowed address {}",
                        addr.ip()
                    ),
                ));
            }
        }

        Ok(resolved)
    }
}

impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let resolver = *self;
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs = resolver.resolve_and_validate(&host).await?;
            let iter: Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn is_direction_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::agreement::EphemeralPrivateKey;
    use aws_lc_rs::rand::SystemRandom;
    use der::Encode;
    use spki::AlgorithmIdentifierRef;

    fn make_spki_from_uncompressed(curve_oid: &str, point: &[u8]) -> Vec<u8> {
        let alg = ObjectIdentifier::new_unwrap(SecurityGuards::EC_PUBLIC_KEY_OID);
        let curve = ObjectIdentifier::new_unwrap(curve_oid);
        let mut curve_buf = [0u8; 32];
        let curve_der = curve.encode_to_slice(&mut curve_buf).unwrap();
        let params = der::AnyRef::from_der(curve_der).unwrap();
        let info = SubjectPublicKeyInfoRef {
            algorithm: AlgorithmIdentifierRef {
                oid: alg,
                parameters: Some(params),
            },
            subject_public_key: der::asn1::BitStringRef::from_bytes(point).unwrap(),
        };
        let mut out_buf = [0u8; 256];
        info.encode_to_slice(&mut out_buf).unwrap().to_vec()
    }

    #[test]
    fn is_public_ip_classifies_addresses_strictly() {
        let cases = [
            ("1.1.1.1", true),
            ("8.8.8.8", true),
            ("93.184.216.34", true),
            ("172.15.255.255", true),
            ("172.32.0.1", true),
            ("100.63.255.255", true),
            ("100.128.0.1", true),
            ("2606:4700:4700::1111", true),
            ("::ffff:1.1.1.1", true),
            ("127.0.0.1", false),
            ("127.255.255.254", false),
            ("::1", false),
            ("::ffff:127.0.0.1", false),
            ("10.0.0.1", false),
            ("10.255.255.255", false),
            ("172.16.0.1", false),
            ("172.31.255.254", false),
            ("192.168.0.1", false),
            ("192.168.255.254", false),
            ("::ffff:10.0.0.1", false),
            ("::ffff:172.16.0.1", false),
            ("::ffff:192.168.1.1", false),
            ("169.254.169.254", false),
            ("169.254.0.1", false),
            ("fe80::1", false),
            ("::ffff:169.254.169.254", false),
            ("100.64.0.1", false),
            ("100.100.100.100", false),
            ("100.127.255.254", false),
            ("fc00::1", false),
            ("fd12:3456:789a::1", false),
            ("0.0.0.0", false),
            ("::", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
            ("ff02::1", false),
            ("192.0.0.1", false),
            ("192.0.2.1", false),
            ("198.18.0.1", false),
            ("198.19.255.255", false),
            ("198.51.100.1", false),
            ("203.0.113.1", false),
            ("2001:db8::1", false),
            ("2001::1", false),
            ("2002:0a00:0001::1", false),
        ];

        for (ip_str, expected) in cases {
            let ip: IpAddr = ip_str.parse().unwrap();
            assert_eq!(
                SecurityGuards::is_public_ip(Some(ip)),
                expected,
                "ip={ip_str}"
            );
        }
        assert!(!SecurityGuards::is_public_ip(None));
    }

    #[test]
    fn is_dangerous_open_extension_blocks_executables_and_allows_safe_files() {
        let cases = [
            (Some("payload.exe"), true),
            (Some("PAYLOAD.EXE"), true),
            (Some("library.dll"), true),
            (Some("run.bat"), true),
            (Some("run.cmd"), true),
            (Some("script.ps1"), true),
            (Some("script.vbs"), true),
            (Some("script.js"), true),
            (Some("script.jse"), true),
            (Some("script.wsf"), true),
            (Some("script.wsh"), true),
            (Some("app.hta"), true),
            (Some("shortcut.lnk"), true),
            (Some("site.url"), true),
            (Some("launcher.desktop"), true),
            (Some("install.sh"), true),
            (Some("Holm.AppImage"), true),
            (Some("setup.msi"), true),
            (Some("screen.scr"), true),
            (Some("archive.jar"), true),
            (Some("tool.py"), true),
            (Some("disk.iso"), true),
            (Some("evil.exe. "), true),
            (Some(""), true),
            (Some("   "), true),
            (None, true),
            (Some("photo.png"), false),
            (Some("vacation.jpg"), false),
            (Some("document.pdf"), false),
            (Some("notes.txt"), false),
            (Some("clip.mp4"), false),
            (Some("bundle.zip"), false),
            (Some("README"), false),
            (Some("dir.exe/README"), false),
        ];

        for (name, dangerous) in cases {
            assert_eq!(
                SecurityGuards::is_dangerous_open_extension(name),
                dangerous,
                "name={name:?}"
            );
        }
    }

    #[test]
    fn safe_https_uri_rejects_unsafe_targets() {
        assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("https://relay.holmnotch.ch"),
            false
        ));

        let bad = [
            "http://relay.holmnotch.ch",
            "http://192.168.1.5:8080",
            "https://192.168.1.5",
            "https://10.0.0.1",
            "https://172.16.0.2",
            "https://169.254.169.254",
            "https://100.64.0.1",
            "https://[fc00::1]",
            "https://user:pass@relay.holmnotch.ch",
            "https://relay.holmnotch.ch?foo=bar",
            "https://relay.holmnotch.ch#frag",
            "https://mybox.local",
            "https://service.internal",
            "https://service.lan",
            "https://box.localhost",
            "https://intranet",
            "ftp://relay.holmnotch.ch",
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "https://127.0.0.1",
            "https://localhost",
        ];
        for url in bad {
            assert!(
                !SecurityGuards::is_safe_public_https_uri_with_loopback(Some(url), false),
                "should reject {url}"
            );
        }

        assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("http://127.0.0.1:8080"),
            true
        ));
        assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("http://localhost:8080"),
            true
        ));

        let mapped_loopback: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert!(!SecurityGuards::is_allowed_connect_ip(mapped_loopback, false));
        assert!(SecurityGuards::is_allowed_connect_ip(mapped_loopback, true));
        assert!(!SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("https://[::ffff:127.0.0.1]"),
            false
        ));
        assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("https://[::ffff:127.0.0.1]"),
            true
        ));
        assert!(!SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("http://[::ffff:127.0.0.1]:8080"),
            false
        ));
        assert!(SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("http://[::ffff:127.0.0.1]:8080"),
            true
        ));
        assert!(!SecurityGuards::is_safe_public_https_uri_with_loopback(
            Some("https://[::ffff:10.0.0.1]"),
            true
        ));
    }

    #[test]
    fn p256_spki_validation_accepts_nist_p256_and_rejects_other_curves_and_garbage() {
        let rng = SystemRandom::new();
        let priv_key = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let pub_bytes = priv_key.compute_public_key().unwrap();
        let valid_spki = make_spki_from_uncompressed(SecurityGuards::NIST_P256_OID, pub_bytes.as_ref());

        assert!(SecurityGuards::is_p256_spki(&valid_spki));
        assert!(SecurityGuards::import_p256_public_key(&valid_spki).is_ok());

        // Trailing bytes rejected
        let mut trailing = valid_spki.clone();
        trailing.push(0x00);
        assert!(!SecurityGuards::is_p256_spki(&trailing));

        // P-384 rejected
        let p384_priv = EphemeralPrivateKey::generate(&aws_lc_rs::agreement::ECDH_P384, &rng).unwrap();
        let p384_pub = p384_priv.compute_public_key().unwrap();
        let p384_spki = make_spki_from_uncompressed("1.3.132.0.34", p384_pub.as_ref());
        assert!(!SecurityGuards::is_p256_spki(&p384_spki));

        // secp256k1 (OID 1.3.132.0.10, generator point G) from C# test vector rejected
        let secp256k1_hex = concat!(
            "3056301006072A8648CE3D020106052B8104000A03420004",
            "79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798",
            "483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8"
        );
        let secp256k1_spki: Vec<u8> = (0..secp256k1_hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&secp256k1_hex[i..i + 2], 16).unwrap())
            .collect();
        assert!(!SecurityGuards::is_p256_spki(&secp256k1_spki));

        // Raw uncompressed point (not SPKI) rejected
        assert!(!SecurityGuards::is_p256_spki(pub_bytes.as_ref()));

        // Garbage & empty rejected
        assert!(!SecurityGuards::is_p256_spki(&[1, 2, 3, 4, 5]));
        assert!(!SecurityGuards::is_p256_spki(&[]));
    }

    #[test]
    fn safe_file_name_keeps_only_plain_name_and_truncates_preserving_ext() {
        let cases = [
            (Some(r"..\..\evil.txt"), "evil.txt"),
            (Some(r"C:\Windows\System32\drivers\etc\hosts"), "hosts"),
            (Some("CON"), "_CON"),
            (Some("nul.txt"), "_nul.txt"),
            (Some("x:y?.txt"), "x_y_.txt"),
            (Some("..."), "file"),
            (Some("  spaced.txt  "), "spaced.txt"),
            (Some(""), "file"),
            (None, "file"),
            (Some("trailing.dot."), "trailing.dot"),
            (Some("holiday\u{202E}gpj.exe"), "holiday_gpj.exe"),
        ];
        for (input, expected) in cases {
            assert_eq!(SecurityGuards::safe_file_name(input), expected, "input={input:?}");
        }

        let long = format!("{}.pdf", "a".repeat(400));
        let safe = SecurityGuards::safe_file_name(Some(&long));
        assert_eq!(safe.len(), 150);
        assert!(safe.ends_with(".pdf"));
    }

    #[cfg(unix)]
    #[test]
    fn private_directory_rejects_symlink_and_write_private_file_sets_0600() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = std::env::temp_dir().join(format!(
            "holm-sec-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&root).unwrap();

        let target = root.join("real");
        fs::create_dir_all(&target).unwrap();
        let link = root.join("link");
        symlink(&target, &link).unwrap();

        let err = SecurityGuards::ensure_private_directory(&link).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

        let file_path = target.join("secret.txt");
        SecurityGuards::write_private_text(&file_path, "top-secret").unwrap();
        assert_eq!(fs::read_to_string(&file_path).unwrap(), "top-secret");
        let mode = fs::metadata(&file_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let (tmp_path, _tmp_file) =
            SecurityGuards::create_private_temp_file(&target, "bin", Some("chunk-")).unwrap();
        assert!(tmp_path.exists());
        assert_eq!(
            fs::metadata(&tmp_path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let priv_tmp_dir =
            SecurityGuards::get_private_temp_directory_in("beam", &target).unwrap();
        assert!(priv_tmp_dir.exists());
        assert_eq!(
            fs::metadata(&priv_tmp_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn safe_dns_resolver_validates_ip_literals_and_loopback_policy() {
        let strict = SafeDnsResolver::with_loopback_allowed(false);
        assert_eq!(
            strict.resolve_and_validate("1.1.1.1").await.unwrap(),
            vec![SocketAddr::from(([1, 1, 1, 1], 0))]
        );
        assert_eq!(
            strict
                .resolve_and_validate("[2606:4700:4700::1111]")
                .await
                .unwrap(),
            vec![SocketAddr::new(
                "2606:4700:4700::1111".parse().unwrap(),
                0
            )]
        );

        for blocked in [
            "127.0.0.1",
            "::1",
            "[::1]",
            "::ffff:127.0.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.5",
            "100.64.0.1",
            "fc00::1",
        ] {
            let err = strict.resolve_and_validate(blocked).await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "host={blocked}");
        }

        let err = strict.resolve_and_validate("").await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

        let permissive = SafeDnsResolver::with_loopback_allowed(true);
        assert_eq!(
            permissive.resolve_and_validate("127.0.0.1").await.unwrap(),
            vec![SocketAddr::from(([127, 0, 0, 1], 0))]
        );
        assert_eq!(
            permissive.resolve_and_validate("::1").await.unwrap(),
            vec![SocketAddr::new("::1".parse().unwrap(), 0)]
        );
        // Non-loopback private IPs remain blocked even when loopback is allowed.
        assert_eq!(
            permissive
                .resolve_and_validate("169.254.169.254")
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            permissive
                .resolve_and_validate("10.0.0.1")
                .await
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn safe_dns_resolver_checks_localhost_and_global_test_hook() {
        let _guard = SecurityGuards::test_loopback_lock()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let prev = SecurityGuards::allow_loopback_for_tests();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            SecurityGuards::set_allow_loopback_for_tests(false);
            let resolver = SafeDnsResolver::new(true);
            let err = resolver.resolve_and_validate("localhost").await.unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

            SecurityGuards::set_allow_loopback_for_tests(true);
            let addrs = resolver.resolve_and_validate("localhost").await.unwrap();
            assert!(!addrs.is_empty());
            assert!(addrs.iter().all(|a| a.ip().is_loopback()));

            let prod = SafeDnsResolver::new(false);
            let prod_err = prod.resolve_and_validate("localhost").await.unwrap_err();
            assert_eq!(prod_err.kind(), io::ErrorKind::PermissionDenied);
        });

        SecurityGuards::set_allow_loopback_for_tests(prev);
    }

    #[tokio::test]
    async fn reqwest_client_with_safe_dns_resolver_blocks_localhost_requests() {
        use std::sync::Arc;

        crate::ensure_rustls_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let client = reqwest::Client::builder()
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(false)))
            .build()
            .unwrap();

        let err = client
            .get(format!("http://localhost:{port}/test"))
            .send()
            .await
            .unwrap_err();
        assert!(err.is_connect(), "expected connect/DNS error, got: {err:?}");
    }

    #[test]
    fn blocked_fork_servers_and_extended_https_and_extension_guards() {
        let blocked = [
            ("https://holynotch.62-83-85-236.sslip.io", true),
            ("https://holynotch.elifox.ch", true),
            ("https://sites.elifox.ch/holynotch", true),
            ("https://elifox.ch", true),
            ("https://api.elifox.ch", true),
            ("https://62-83-85-236.sslip.io", true),
            ("https://relay.holmnotch.ch", false),
            ("https://ntfy.sh", false),
        ];
        for (url, expected) in blocked {
            assert_eq!(SecurityGuards::is_blocked_fork_server(Some(url)), expected, "url={url}");
        }
        assert!(!SecurityGuards::is_blocked_fork_server(None));
        assert!(!SecurityGuards::is_blocked_fork_server(Some("")));

        // Additional dangerous extensions and reserved TLDs
        for ext in [
            "app.appref-ms",
            "script.fish",
            "unit.service",
            "unit.timer",
            "run.AppImage",
            "pkg.flatpak",
            "run.bin",
            "site.webloc",
        ] {
            assert!(SecurityGuards::is_dangerous_open_extension(Some(ext)), "{ext}");
        }

        for bad_uri in [
            "https://box.home",
            "https://box.test",
            "https://box.invalid",
            "https://relay.holmnotch.ch?",
            "https://relay.holmnotch.ch#",
            "https://@relay.holmnotch.ch",
            "https://relay.holmnotch.ch\t",
        ] {
            assert!(
                !SecurityGuards::is_safe_public_https_uri_with_loopback(Some(bad_uri), false),
                "should reject {bad_uri}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn private_permissions_dangling_links_and_secure_data_folder() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = std::env::temp_dir().join(format!(
            "holm-sec-storage-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&root).unwrap();

        // 1. Writing a private file preserves existing folder's permissions
        let shared = root.join("shared");
        fs::create_dir_all(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        let file = shared.join("chat.json");
        SecurityGuards::write_private_text(&file, "{}").unwrap();
        assert_eq!(fs::metadata(&shared).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);

        // 2. set_private_permissions never follows a symlink
        let outside = root.join("outside.txt");
        fs::write(&outside, [1u8]).unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o644)).unwrap();
        let link = root.join("link.txt");
        symlink(&outside, &link).unwrap();
        SecurityGuards::set_private_permissions(&link);
        assert_eq!(fs::metadata(&outside).unwrap().permissions().mode() & 0o777, 0o644);
        assert!(SecurityGuards::is_link(&link));
        assert!(!SecurityGuards::is_link(&outside));
        assert!(!SecurityGuards::is_link(&root.join("does-not-exist")));

        // 3. Dangling link counts as a link and is refused as a private folder
        let dangling = root.join("dangling");
        let nowhere = root.join("nowhere");
        symlink(&nowhere, &dangling).unwrap();
        assert!(SecurityGuards::is_link(&dangling));
        assert!(SecurityGuards::ensure_private_directory(&dangling).is_err());
        assert!(!nowhere.exists());

        // 4. secure_data_folder tightens files/subdirs without following links
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        let chats = data.join("chats.json");
        fs::write(&chats, "{}").unwrap();
        fs::set_permissions(&chats, fs::Permissions::from_mode(0o644)).unwrap();
        let sub = data.join("gifs");
        fs::create_dir_all(&sub).unwrap();
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
        symlink(&outside, data.join("link")).unwrap();

        SecurityGuards::secure_data_folder(&data);
        assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&chats).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&sub).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&outside).unwrap().permissions().mode() & 0o777, 0o644);

        let _ = fs::remove_dir_all(&root);
    }
}

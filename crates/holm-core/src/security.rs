use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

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
        // Macro-enabled Office documents, templates & add-ins
        ".docm",
        ".xlsm",
        ".pptm",
        ".dotm",
        ".xltm",
        ".potm",
        ".xlam",
        ".ppam",
        ".xll",
        ".wll",
        // Windows remote-desktop, search, diagnostic, theme, web-query, installer, package, DB, cert & scriptable web files
        ".rdp",
        ".search-ms",
        ".searchconnector-ms",
        ".diagcab",
        ".theme",
        ".themepack",
        ".iqy",
        ".slk",
        ".appinstaller",
        ".msixbundle",
        ".appxbundle",
        ".msu",
        ".cab",
        ".wim",
        ".vsto",
        ".xbap",
        ".cdxml",
        ".xaml",
        ".ade",
        ".adp",
        ".mdb",
        ".mde",
        ".accdb",
        ".hlp",
        ".cer",
        ".crt",
        ".pfx",
        ".p12",
        ".pyz",
        ".pyzw",
        ".mht",
        ".mhtml",
        ".svg",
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

    /// True for a URL whose host is a loopback address literal. Only tests point a client at one:
    /// the app's own endpoints are fixed public hosts, so its clients never accept loopback.
    pub fn is_loopback_literal_url(url: &str) -> bool {
        match Url::parse(url).ok().as_ref().and_then(Url::host) {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        }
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
        let ext = Self::extension_of(trimmed);
        !ext.is_empty() && DANGEROUS_OPEN_EXTENSIONS.contains(ext.to_ascii_lowercase().as_str())
    }

    /// The extension of the last path segment including its dot, or `""` (C# `Path.GetExtension`).
    fn extension_of(path: &str) -> &str {
        let file_part = path.rsplit(['/', '\\']).next().unwrap_or(path);
        match file_part.rfind('.') {
            Some(dot) if file_part.len() - dot > 1 => &file_part[dot..],
            _ => "",
        }
    }

    /// True when `header` begins with executable, script, or desktop-launcher magic bytes:
    /// PE/MZ (`MZ`), ELF (`\x7FELF`), shebang (`#!`), or Freedesktop launcher (`[Desktop Entry]`).
    pub fn has_dangerous_magic_bytes(header: &[u8]) -> bool {
        if header.starts_with(b"MZ") || header.starts_with(b"\x7FELF") {
            return true;
        }

        // Skip optional UTF-8 BOM before text-based launcher / shebang checks.
        let header = header.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(header);

        if header.starts_with(b"#!") {
            return true;
        }

        // Skip leading ASCII whitespace and '#' comment lines before checking for [Desktop Entry].
        let mut i = 0;
        while i < header.len() {
            while i < header.len() && matches!(header[i], b' ' | b'\t' | b'\r' | b'\n') {
                i += 1;
            }
            if i < header.len() && header[i] == b'#' {
                while i < header.len() && header[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            break;
        }
        const DESKTOP_ENTRY: &[u8] = b"[Desktop Entry]";
        header[i..]
            .get(..DESKTOP_ENTRY.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(DESKTOP_ENTRY))
    }

    /// C# `File.Exists`: the path resolves to something that is not a directory.
    fn file_exists(path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|meta| !meta.is_dir())
    }

    /// Reads the leading bytes of `path` (without following symlinks) and returns true if it
    /// looks like an executable, script, desktop launcher, or link.
    pub fn has_dangerous_file_header(path: Option<&str>) -> bool {
        let Some(raw) = path.filter(|p| !p.trim().is_empty()) else {
            return true;
        };
        let path = Path::new(raw);
        if path.is_dir() {
            return Self::is_link(path);
        }
        if Self::is_link(path) {
            return true;
        }
        if !Self::file_exists(path) {
            return false;
        }
        let mut header = [0u8; 256];
        let read = (|| -> io::Result<usize> {
            let mut file = File::open(path)?;
            let mut total = 0;
            while total < header.len() {
                match file.read(&mut header[total..]) {
                    Ok(0) => break,
                    Ok(n) => total += n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(total)
        })();
        match read {
            Ok(read) => read > 0 && Self::has_dangerous_magic_bytes(&header[..read]),
            Err(_) => true, // fail closed if an untrusted file cannot be inspected
        }
    }

    /// Stricter check for untrusted received/downloaded files: blocks all
    /// [`Self::is_dangerous_open_extension`] extensions, extensionless files, symlinks, and files
    /// whose leading magic bytes identify an executable, script, or desktop launcher.
    pub fn is_dangerous_received_file(path: Option<&str>) -> bool {
        let Some(raw) = path.filter(|p| !p.trim().is_empty()) else {
            return true;
        };
        let trimmed = raw.trim().trim_end_matches(['.', ' ']);
        if trimmed.is_empty() {
            return true;
        }
        if Self::is_dangerous_open_extension(Some(trimmed)) {
            return true;
        }
        if Self::extension_of(trimmed).is_empty() {
            return true;
        }
        if Self::is_link(Path::new(raw)) {
            return true;
        }
        Self::file_exists(Path::new(raw)) && Self::has_dangerous_file_header(Some(raw))
    }

    /// `\A[A-Za-z0-9][A-Za-z0-9<extra>]{0,max_tail}\z`
    fn matches_app_id(app_id: &str, extra: &[u8], max_tail: usize) -> bool {
        let bytes = app_id.as_bytes();
        bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.len() - 1 <= max_tail
            && bytes[1..]
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || extra.contains(b))
    }

    /// Strict Linux desktop-entry / `gtk-launch` identifier validation (no leading '-', no '=', no traversal).
    pub fn is_safe_linux_app_id(app_id: Option<&str>) -> bool {
        app_id.is_some_and(|id| {
            !id.trim().is_empty() && Self::matches_app_id(id, b"._@-", 127) && !id.contains("..")
        })
    }

    /// Strict Windows AUMID validation for `shell:AppsFolder\<appId>` (no whitespace, quotes, slashes, or traversal).
    pub fn is_safe_windows_app_id(app_id: Option<&str>) -> bool {
        app_id.is_some_and(|id| {
            !id.trim().is_empty() && Self::matches_app_id(id, b"._!-", 199) && !id.contains("..")
        })
    }

    /// True if `app_id` is safe to hand to `open_app` on the current OS.
    pub fn is_safe_app_id(app_id: Option<&str>) -> bool {
        if cfg!(windows) {
            Self::is_safe_windows_app_id(app_id)
        } else {
            Self::is_safe_linux_app_id(app_id)
        }
    }

    /// `\Ams-settings:[a-z0-9-]{1,64}\z`, ignoring ASCII case.
    fn is_ms_settings_uri(target: &str) -> bool {
        const PREFIX: &[u8] = b"ms-settings:";
        let bytes = target.as_bytes();
        bytes.len() > PREFIX.len()
            && bytes[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)
            && bytes.len() - PREFIX.len() <= 64
            && bytes[PREFIX.len()..]
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    }

    /// `\A(whatsapp|discord|tg|slack):[A-Za-z0-9/_?&=%.-]{0,200}\z`, ignoring ASCII case.
    fn is_messenger_scheme_uri(target: &str) -> bool {
        let Some((scheme, rest)) = target.split_once(':') else {
            return false;
        };
        ["whatsapp", "discord", "tg", "slack"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
            && rest.len() <= 200
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_?&=%.-".contains(&b))
    }

    /// C# `Path.IsPathRooted`.
    fn is_path_rooted(path: &str) -> bool {
        let bytes = path.as_bytes();
        if cfg!(windows) {
            bytes.first().is_some_and(|b| matches!(b, b'\\' | b'/'))
                || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        } else {
            bytes.first() == Some(&b'/')
        }
    }

    /// C# `Path.GetFullPath` of a rooted path: lexical, symlinks are not followed.
    pub fn full_path(rooted: &str) -> Option<String> {
        #[cfg(windows)]
        {
            std::path::absolute(rooted).ok()?.into_os_string().into_string().ok()
        }
        #[cfg(not(windows))]
        {
            // `std::path::absolute` keeps ".." on Unix; .NET resolves it.
            let mut parts: Vec<&str> = Vec::new();
            for segment in rooted.split('/') {
                match segment {
                    "" | "." => {}
                    ".." => {
                        parts.pop();
                    }
                    other => parts.push(other),
                }
            }
            let mut full = format!("/{}", parts.join("/"));
            if rooted.ends_with('/') && full.len() > 1 {
                full.push('/');
            }
            Some(full)
        }
    }

    fn starts_like_unc(path: &str) -> bool {
        path.starts_with("\\\\") || path.starts_with("//")
    }

    /// Validates a local filesystem path for revealing in the file manager: rejects quotes, control
    /// characters, UNC/device paths, and leading '-'; canonicalizes lexically and trims any non-root
    /// trailing separator so Windows Explorer's `/select,"path"` quoting cannot be broken.
    pub fn try_normalize_reveal_path(path: Option<&str>) -> Option<String> {
        let raw = path?;
        if raw.trim().is_empty() || raw.encode_utf16().count() > 4096 {
            return None;
        }
        if raw.chars().any(|c| c.is_control() || c == '"') {
            return None;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            return None;
        }
        if Self::starts_like_unc(trimmed) {
            return None;
        }
        if !Self::is_path_rooted(trimmed) {
            return None;
        }

        let mut full = Self::full_path(trimmed)?;

        if full.is_empty()
            || full.starts_with('-')
            || Self::starts_like_unc(&full)
            || full.chars().any(|c| c == '"' || c.is_control())
        {
            return None;
        }

        let bytes = full.as_bytes();
        let root_len = if cfg!(windows) && bytes.len() >= 2 && bytes[1] == b':' {
            if bytes.get(2).is_some_and(|b| matches!(b, b'\\' | b'/')) { 3 } else { 2 }
        } else if bytes.first().is_some_and(|b| *b == b'/' || (cfg!(windows) && *b == b'\\')) {
            1
        } else {
            0
        };
        if root_len > 0 && full.len() > root_len {
            let kept = if cfg!(windows) {
                full.trim_end_matches(['\\', '/']).len()
            } else {
                full.trim_end_matches('/').len()
            };
            full.truncate(kept);
        }

        (!full.is_empty()).then_some(full)
    }

    /// Centralized guard for `ShellPlatform::open`: allows only `https://` URLs, explicit allowlisted
    /// OS/messenger schemes (`ms-settings:`, `whatsapp:`, `discord:`, `tg:`, `slack:`), or existing
    /// canonical local non-symlink paths. Rejects UNC paths, leading `-`, `file://`, `javascript:`,
    /// `smb://`, `ms-msdt:`, `search-ms:`, `http://`, and control chars.
    pub fn is_safe_open_target(target: Option<&str>) -> bool {
        Self::try_normalize_open_target(target).is_some()
    }

    pub fn try_normalize_open_target(target: Option<&str>) -> Option<String> {
        let raw = target?;
        if raw.trim().is_empty() || raw.encode_utf16().count() > 4096 {
            return None;
        }
        if raw.chars().any(char::is_control) {
            return None;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            return None;
        }

        // Allowlisted https:// URLs
        if trimmed
            .as_bytes()
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"https://"))
        {
            if trimmed.encode_utf16().count() > 2048 || trimmed.chars().any(char::is_whitespace) {
                return None;
            }
            let uri = Url::parse(trimmed).ok()?;
            if uri.scheme() != "https" {
                return None;
            }
            if uri.host_str().is_none_or(|host| host.trim().is_empty()) {
                return None;
            }
            return Some(uri.to_string());
        }

        // Allowlisted OS settings & messenger schemes
        if Self::is_ms_settings_uri(trimmed) || Self::is_messenger_scheme_uri(trimmed) {
            return Some(trimmed.to_string());
        }

        // Reject UNC paths and protocol-relative URIs
        if Self::starts_like_unc(trimmed) {
            return None;
        }

        // Reject any other URI scheme (file://, javascript:, smb://, ms-msdt:, search-ms:, http://, ftp://, etc.)
        // Note: a Windows drive path like C:\foo has a single ASCII letter before ':' followed by '\' or '/'.
        if let Some(colon) = trimmed.find(':') {
            let bytes = trimmed.as_bytes();
            let windows_drive = colon == 1
                && bytes[0].is_ascii_alphabetic()
                && bytes.len() >= 3
                && matches!(bytes[2], b'\\' | b'/');
            if !windows_drive {
                return None;
            }
        }

        if !Self::is_path_rooted(trimmed) {
            return None;
        }

        let full = Self::full_path(trimmed)?;

        if full.is_empty()
            || full.starts_with('-')
            || Self::starts_like_unc(&full)
            || full.chars().any(char::is_control)
        {
            return None;
        }

        if !Path::new(&full).exists() {
            return None;
        }
        if Self::is_link(Path::new(&full)) {
            return None;
        }

        Some(full)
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

    pub const MAX_GITHUB_REDIRECTS: usize = 5;

    /// True only for HTTPS URIs on default port 443 without userinfo targeting `api.github.com`,
    /// `github.com`, or `*.githubusercontent.com`.
    pub fn is_allowed_github_uri(uri: &Url) -> bool {
        if uri.scheme() != "https" {
            return false;
        }
        if uri.port().is_some() || !uri.username().is_empty() || uri.password().is_some() {
            return false;
        }
        let Some(Host::Domain(domain)) = uri.host() else {
            return false;
        };
        let host = domain.trim_end_matches('.');
        host.eq_ignore_ascii_case("api.github.com")
            || host.eq_ignore_ascii_case("github.com")
            || host.eq_ignore_ascii_case("githubusercontent.com")
            || host.to_ascii_lowercase().ends_with(".githubusercontent.com")
    }

    /// Sends an HTTP GET request and manually follows up to 5 redirects, enforcing HTTPS and the
    /// GitHub host allowlist on every redirect hop. The client behind `build_request` must not
    /// follow redirects itself.
    pub async fn send_with_github_redirects<F>(
        build_request: F,
        initial_uri: &Url,
    ) -> Result<reqwest::Response, GitHubRequestError>
    where
        F: Fn(&Url) -> reqwest::RequestBuilder,
    {
        Self::send_with_checked_redirects(build_request, initial_uri, Self::is_allowed_github_uri)
            .await
    }

    /// [`Self::send_with_github_redirects`] with the allowlist as a parameter, so tests can stand a
    /// loopback server in for GitHub. Production code passes [`Self::is_allowed_github_uri`].
    pub async fn send_with_checked_redirects<F, A>(
        build_request: F,
        initial_uri: &Url,
        allowed: A,
    ) -> Result<reqwest::Response, GitHubRequestError>
    where
        F: Fn(&Url) -> reqwest::RequestBuilder,
        A: Fn(&Url) -> bool,
    {
        if !allowed(initial_uri) {
            return Err(GitHubRequestError::Refused("Refused request to non-GitHub URL."));
        }

        let mut current = initial_uri.clone();
        for hop in 0..=Self::MAX_GITHUB_REDIRECTS {
            let response = build_request(&current).send().await?;
            if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }

            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| current.join(value).ok());
            drop(response);
            if hop == Self::MAX_GITHUB_REDIRECTS {
                break;
            }
            let Some(next) = location else {
                return Err(GitHubRequestError::Refused(
                    "GitHub redirect did not include a Location header.",
                ));
            };
            if !allowed(&next) {
                return Err(GitHubRequestError::Refused(
                    "Blocked redirect to untrusted host or non-HTTPS URL.",
                ));
            }
            current = next;
        }
        Err(GitHubRequestError::Refused("Too many redirects while contacting GitHub."))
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
            if Self::is_link(path) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Refusing to use symlinked private directory.",
                ));
            }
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
            if !parent.is_dir() {
                Self::ensure_private_directory(parent)?;
            } else if Self::is_link(parent) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Refusing to write private file inside a symlinked directory.",
                ));
            }
        }
        if Self::is_link(path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Refusing to overwrite symlinked private file.",
            ));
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
        if sub_folder.trim().is_empty()
            || sub_folder.contains("..")
            || sub_folder.contains('/')
            || sub_folder.contains('\\')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid temp subfolder name.",
            ));
        }

        #[cfg(windows)]
        {
            let _ = diag_folder; // Windows keeps temp files under %TEMP%\Holm.
            let refuse_link = |dir: &Path| {
                if Self::is_link(dir) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Refusing to use symlinked private temp directory.",
                    ));
                }
                Ok(())
            };
            let win_root = std::env::temp_dir().join("Holm");
            refuse_link(&win_root)?;
            fs::create_dir_all(&win_root)?;
            let win_dir = win_root.join(sub_folder);
            refuse_link(&win_dir)?;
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

    // ───────────── GIF structure & reference-frame safety guards ─────────────

    pub const GIF_MAX_SIDE: u16 = 1024;
    pub const GIF_MAX_FRAMES: usize = 1000;
    pub const GIF_MAX_WORK: u64 = 40_000_000;
    pub const GIF_MAX_KEPT_CANVASES: usize = 2;
    pub const GIF_MAX_KEPT_BYTES: u64 = 16 * 1024 * 1024;

    /// True when `data` starts with a GIF87a or GIF89a header.
    pub fn is_gif_header(data: &[u8]) -> bool {
        data.len() >= 6 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a")
    }

    /// Walks every GIF block before decoding, updating bounds on every frame, accumulating actual
    /// sub-frame pixel work (`w * h`), and enforcing [`Self::GIF_MAX_SIDE`],
    /// [`Self::GIF_MAX_FRAMES`], and [`Self::GIF_MAX_WORK`]. A stream that ends early or runs over
    /// a limit is cut after its last complete frame and closed with a `0x3B` trailer.
    pub fn inspect_gif(data: &[u8]) -> Option<GifInspectionResult<'_>> {
        fn u16_at(data: &[u8], at: usize) -> u16 {
            u16::from_le_bytes([data[at], data[at + 1]])
        }
        fn skip_sub_blocks(data: &[u8], mut at: usize) -> Option<usize> {
            loop {
                let size = *data.get(at)? as usize;
                at += 1 + size;
                if size == 0 {
                    return Some(at);
                }
            }
        }
        let max_side = Self::GIF_MAX_SIDE;

        if !Self::is_gif_header(data) || data.len() < 13 {
            return None;
        }
        let (header_w, header_h) = (u16_at(data, 6), u16_at(data, 8));
        if header_w > max_side || header_h > max_side {
            return None;
        }
        let mut at: usize = 13;
        let packed = data[10];
        if (packed & 0x80) != 0 {
            at += 3usize << ((packed & 7) + 1);
        }
        if at > data.len() {
            return None;
        }

        let (mut frames, mut good_end) = (0usize, None::<usize>);
        let (mut max_right, mut max_bottom) = (0u16, 0u16);
        let mut total_work: u64 = 0;
        let mut clean = false;
        while at < data.len() && frames < Self::GIF_MAX_FRAMES {
            let block = data[at];
            if block == 0x3B {
                clean = true;
                break;
            }
            if block == 0x21 {
                if at + 2 > data.len() {
                    break;
                }
                let Some(next) = skip_sub_blocks(data, at + 2) else {
                    break;
                };
                at = next;
                continue;
            }
            if block != 0x2C || at + 10 > data.len() {
                break;
            }
            let (left, top) = (u16_at(data, at + 1), u16_at(data, at + 3));
            let (w, h) = (u16_at(data, at + 5), u16_at(data, at + 7));
            let local = data[at + 9];
            if w == 0 || h == 0 || w > max_side || h > max_side {
                break;
            }
            let right = u32::from(left) + u32::from(w);
            let bottom = u32::from(top) + u32::from(h);
            if right > u32::from(max_side) || bottom > u32::from(max_side) {
                break;
            }
            let (right, bottom) = (right as u16, bottom as u16);

            at += 10;
            if (local & 0x80) != 0 {
                at += 3usize << ((local & 7) + 1);
            }
            if at >= data.len() {
                break;
            }
            let code_size = data[at];
            if !(1..=11).contains(&code_size) {
                break;
            }
            let Some(end) = skip_sub_blocks(data, at + 1) else {
                break;
            };

            let next_max_right = max_right.max(right);
            let next_max_bottom = max_bottom.max(bottom);
            let effective_w = if header_w > 0 { header_w } else { next_max_right };
            let effective_h = if header_h > 0 { header_h } else { next_max_bottom };
            if effective_w == 0 || effective_h == 0 || effective_w > max_side || effective_h > max_side {
                break;
            }

            let next_work = total_work + u64::from(w) * u64::from(h);
            if next_work > Self::GIF_MAX_WORK
                || (frames as u64 + 1) * u64::from(effective_w) * u64::from(effective_h)
                    > Self::GIF_MAX_WORK
            {
                break;
            }

            at = end;
            frames += 1;
            good_end = Some(at);
            max_right = next_max_right;
            max_bottom = next_max_bottom;
            total_work = next_work;
        }

        let good_end = good_end?; // no complete frame
        let width = if header_w > 0 { header_w } else { max_right };
        let height = if header_h > 0 { header_h } else { max_bottom };
        if width == 0 || height == 0 || width > max_side || height > max_side {
            return None;
        }
        if clean && at == good_end && frames < Self::GIF_MAX_FRAMES {
            return Some(GifInspectionResult {
                width,
                height,
                frames,
                data: Cow::Borrowed(data),
            });
        }
        let mut trimmed = Vec::with_capacity(good_end + 1);
        trimmed.extend_from_slice(&data[..good_end]);
        trimmed.push(0x3B);
        Some(GifInspectionResult {
            width,
            height,
            frames,
            data: Cow::Owned(trimmed),
        })
    }

    /// Computes, for each non-adjacent reference frame `r` required by a later GIF frame, the
    /// highest frame index that still needs `r`, so decoded reference canvases can be evicted
    /// immediately once no longer needed.
    pub fn compute_last_required_frames(required_frames: &[i32]) -> HashMap<usize, usize> {
        let mut last_required_by = HashMap::new();
        for (i, &req) in required_frames.iter().enumerate().skip(1) {
            if req >= 0 && (req as usize) < i && req as usize != i - 1 {
                last_required_by.insert(req as usize, i);
            }
        }
        last_required_by
    }

    /// Progressive local lockout delay after 5 or more consecutive failed password unlocks:
    /// 0s for attempts 1–4, then 5s, 10s, 20s, 40s, 80s, 160s, capped at 300s.
    pub fn progressive_lockout_delay(consecutive_failures: i32) -> Duration {
        if consecutive_failures < 5 {
            return Duration::ZERO;
        }
        let shift = (consecutive_failures - 5).min(6);
        Duration::from_secs(300.min(5 * (1u64 << shift)))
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

/// Why a request through [`SecurityGuards::send_with_github_redirects`] did not give an answer.
#[derive(Debug, thiserror::Error)]
pub enum GitHubRequestError {
    /// The first URL or a redirect hop is not allowed (C# `InvalidDataException`).
    #[error("{0}")]
    Refused(&'static str),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
}

/// What [`SecurityGuards::inspect_gif`] found: the canvas, the complete frames, and either the
/// bytes as given or a repaired `0x3B`-terminated copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifInspectionResult<'a> {
    pub width: u16,
    pub height: u16,
    pub frames: usize,
    pub data: Cow<'a, [u8]>,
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

    // ───────────── 2.9.2 client hardening (C# ClientPlatformSecurityTests) ─────────────

    fn temp_folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-sec-{tag}-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn linux_app_id_validation_blocks_options_and_traversal() {
        let cases = [
            (Some("discord"), true),
            (Some("org.telegram.desktop"), true),
            (Some("com.slack.Slack"), true),
            (Some("signal-desktop"), true),
            (Some("app@1"), true),
            (Some("--gtk-module=/tmp/evil.so"), false),
            (Some("-flag"), false),
            (Some("foo=bar"), false),
            (Some(".hidden"), false),
            (Some("../etc/passwd"), false),
            (Some("a/b"), false),
            (Some("a\\b"), false),
            (Some("bad name"), false),
            (Some("discord\nexec"), false),
            (Some(""), false),
            (None, false),
        ];
        for (app_id, expected) in cases {
            assert_eq!(SecurityGuards::is_safe_linux_app_id(app_id), expected, "{app_id:?}");
        }
        assert!(SecurityGuards::is_safe_linux_app_id(Some(&format!("a{}", "b".repeat(127)))));
        assert!(!SecurityGuards::is_safe_linux_app_id(Some(&format!("a{}", "b".repeat(128)))));
        assert!(!SecurityGuards::is_safe_linux_app_id(Some("a..b")));
    }

    #[test]
    fn windows_app_id_validation_blocks_argument_injection() {
        let cases = [
            (Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), true),
            (Some("com.squirrel.Discord.Discord"), true),
            (Some("Microsoft.Office.OUTLOOK.EXE.15"), true),
            (Some("org.whispersystems.signal-desktop"), true),
            (Some("evil /select,C:\\Windows\\System32\\calc.exe"), false),
            (Some("app\" /c calc"), false),
            (Some("..\\cmd.exe"), false),
            (Some("a/b"), false),
            (Some("-leading-dash"), false),
            (Some("foo=bar"), false),
            (Some("app\r\nnext"), false),
            (Some(""), false),
            (None, false),
        ];
        for (app_id, expected) in cases {
            assert_eq!(SecurityGuards::is_safe_windows_app_id(app_id), expected, "{app_id:?}");
        }
        assert!(SecurityGuards::is_safe_windows_app_id(Some(&format!("a{}", "b".repeat(199)))));
        assert!(!SecurityGuards::is_safe_windows_app_id(Some(&format!("a{}", "b".repeat(200)))));
        assert_eq!(
            SecurityGuards::is_safe_app_id(Some("app!1")),
            cfg!(windows),
            "'!' is only part of a Windows AUMID"
        );
    }

    #[test]
    fn is_safe_open_target_allows_only_safe_schemes_and_rejects_dangerous_uris() {
        let cases = [
            (Some("https://example.com/path?q=1#top"), true),
            (Some("https://claude.ai/new"), true),
            (Some("ms-settings:storagesense"), true),
            (Some("ms-settings:bluetooth"), true),
            (Some("ms-settings:privacy-notifications"), true),
            (Some("whatsapp:"), true),
            (Some("discord:"), true),
            (Some("tg:"), true),
            (Some("slack:"), true),
            (Some("http://example.com"), false),
            (Some("file:///etc/passwd"), false),
            (Some("file:///C:/Windows/win.ini"), false),
            (Some("javascript:alert(1)"), false),
            (Some("smb://evil.example/share/a.exe"), false),
            (Some("ms-msdt:/id PCWDiagnostic"), false),
            (Some("search-ms:displayname=evil&crumb=location:\\\\evil\\share"), false),
            (Some("\\\\evil.example\\share\\payload.exe"), false),
            (Some("//evil.example/share/payload"), false),
            (Some("-o/tmp/evil"), false),
            (Some("ms-settings:bluetooth;calc"), false),
            (Some("https://example.com/bad\nheader"), false),
            (Some(""), false),
            (None, false),
        ];
        for (target, expected) in cases {
            assert_eq!(SecurityGuards::is_safe_open_target(target), expected, "{target:?}");
        }
        assert_eq!(
            SecurityGuards::try_normalize_open_target(Some("  HTTPS://Example.com/a ")),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            SecurityGuards::try_normalize_open_target(Some("MS-Settings:Bluetooth")),
            Some("MS-Settings:Bluetooth".to_string())
        );
        assert!(!SecurityGuards::is_safe_open_target(Some("ms-settings:")));
        assert!(!SecurityGuards::is_safe_open_target(Some("https://example.com/a b")));
        assert!(!SecurityGuards::is_safe_open_target(Some("relative/notes.txt")));
    }

    #[test]
    fn is_safe_open_target_accepts_existing_local_file_and_rejects_missing_or_symlink() {
        let folder = temp_folder("open");
        let regular = write_file(&folder, "notes.txt", b"hello");
        assert!(SecurityGuards::is_safe_open_target(Some(&regular)));
        assert!(SecurityGuards::is_safe_open_target(folder.to_str()));
        assert!(!SecurityGuards::is_safe_open_target(folder.join("missing.txt").to_str()));

        #[cfg(unix)]
        {
            let link = folder.join("link.txt");
            std::os::unix::fs::symlink(&regular, &link).unwrap();
            assert!(!SecurityGuards::is_safe_open_target(link.to_str()));
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn try_normalize_reveal_path_rejects_quotes_controls_unc_and_trims_trailing_separator() {
        let folder = temp_folder("reveal");
        let plain = folder.to_str().unwrap().to_string();
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            SecurityGuards::try_normalize_reveal_path(Some(&format!("{plain}{sep}"))),
            Some(plain.clone())
        );
        assert_eq!(
            SecurityGuards::try_normalize_reveal_path(Some(&format!("{plain}{sep}.{sep}sub{sep}.."))),
            Some(plain.clone())
        );

        assert_eq!(SecurityGuards::try_normalize_reveal_path(Some(&format!("{plain}\" /c calc"))), None);
        assert_eq!(SecurityGuards::try_normalize_reveal_path(Some(&format!("{plain}\r\n"))), None);
        assert_eq!(
            SecurityGuards::try_normalize_reveal_path(Some("\\\\evil.example\\share\\file.txt")),
            None
        );
        assert_eq!(SecurityGuards::try_normalize_reveal_path(Some("-flag")), None);
        assert_eq!(SecurityGuards::try_normalize_reveal_path(Some("relative/path.txt")), None);
        assert_eq!(SecurityGuards::try_normalize_reveal_path(None), None);

        let root = if cfg!(windows) { "C:\\" } else { "/" };
        assert_eq!(
            SecurityGuards::try_normalize_reveal_path(Some(root)),
            Some(root.to_string()),
            "the root keeps its separator"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn dangerous_open_extensions_covers_expanded_high_risk_types() {
        for file_name in [
            "invoice.docm",
            "budget.xlsm",
            "deck.pptm",
            "template.dotm",
            "sheet.xltm",
            "slide.potm",
            "addin.xlam",
            "addin.ppam",
            "server.rdp",
            "query.search-ms",
            "conn.searchconnector-ms",
            "fix.diagcab",
            "look.theme",
            "pack.themepack",
            "web.iqy",
            "calc.slk",
            "excel.xll",
            "word.wll",
            "pkg.appinstaller",
            "app.msixbundle",
            "app.appxbundle",
            "patch.msu",
            "archive.cab",
            "disk.wim",
            "office.vsto",
            "browser.xbap",
            "cmd.cdxml",
            "ui.xaml",
            "db.ade",
            "db.adp",
            "db.mdb",
            "db.mde",
            "db.accdb",
            "manual.hlp",
            "root.cer",
            "root.crt",
            "key.pfx",
            "key.p12",
            "tool.pyz",
            "tool.pyzw",
            "page.mht",
            "page.mhtml",
            "vector.svg",
        ] {
            assert!(SecurityGuards::is_dangerous_open_extension(Some(file_name)), "{file_name}");
            assert!(SecurityGuards::is_dangerous_received_file(Some(file_name)), "{file_name}");
        }
    }

    #[test]
    fn is_dangerous_received_file_blocks_extensionless_and_magic_byte_executables() {
        let folder = temp_folder("received");

        // Extensionless received files are dangerous even with benign text
        let extensionless = write_file(&folder, "README", b"hello world");
        assert!(SecurityGuards::is_dangerous_received_file(Some(&extensionless)));

        // Safe extension with benign content is allowed
        let safe_txt = write_file(&folder, "notes.txt", b"plain text note");
        assert!(!SecurityGuards::is_dangerous_received_file(Some(&safe_txt)));
        assert!(!SecurityGuards::has_dangerous_file_header(Some(&safe_txt)));

        // Disguised PE/MZ binary with .txt extension
        let fake_pe = write_file(&folder, "disguised-pe.txt", &[b'M', b'Z', 0x90, 0x00, 0x03, 0x00]);
        assert!(SecurityGuards::is_dangerous_received_file(Some(&fake_pe)));

        // Disguised ELF binary with .png extension
        let fake_elf = write_file(&folder, "disguised-elf.png", &[0x7F, b'E', b'L', b'F', 2, 1, 1, 0]);
        assert!(SecurityGuards::is_dangerous_received_file(Some(&fake_elf)));

        // Disguised shebang script with .txt extension (including UTF-8 BOM)
        let fake_shebang = write_file(&folder, "disguised-sh.txt", b"\xEF\xBB\xBF#!/bin/sh");
        assert!(SecurityGuards::is_dangerous_received_file(Some(&fake_shebang)));

        // Disguised Freedesktop [Desktop Entry] launcher with .txt extension (with leading comment)
        let fake_desktop = write_file(
            &folder,
            "disguised-desktop.txt",
            b"# comment\n[Desktop Entry]\nType=Application\nExec=id\n",
        );
        assert!(SecurityGuards::is_dangerous_received_file(Some(&fake_desktop)));

        // Names only, nothing on disk: the extension decides
        assert!(!SecurityGuards::is_dangerous_received_file(Some("photo.png")));
        assert!(SecurityGuards::is_dangerous_received_file(Some("photo.png.exe")));
        assert!(SecurityGuards::is_dangerous_received_file(Some("   ")));
        assert!(SecurityGuards::is_dangerous_received_file(None));

        // An empty file has no header; a folder is only dangerous as a link; no path fails closed
        let empty = write_file(&folder, "empty.txt", b"");
        assert!(!SecurityGuards::has_dangerous_file_header(Some(&empty)));
        assert!(!SecurityGuards::has_dangerous_file_header(folder.to_str()));
        assert!(SecurityGuards::has_dangerous_file_header(None));

        assert!(SecurityGuards::has_dangerous_magic_bytes(b"  \r\n# a\n#b\n\t[desktop ENTRY]"));
        assert!(!SecurityGuards::has_dangerous_magic_bytes(b"x[Desktop Entry]"));
        assert!(!SecurityGuards::has_dangerous_magic_bytes(b"# only a comment"));
        assert!(!SecurityGuards::has_dangerous_magic_bytes(b""));

        #[cfg(unix)]
        {
            let link = folder.join("link.txt");
            std::os::unix::fs::symlink(&safe_txt, &link).unwrap();
            assert!(SecurityGuards::is_dangerous_received_file(link.to_str()));
            assert!(SecurityGuards::has_dangerous_file_header(link.to_str()));
        }
        let _ = fs::remove_dir_all(&folder);
    }

    fn build_synthetic_gif(screen_w: u16, screen_h: u16, frames: &[(u16, u16, u16, u16)]) -> Vec<u8> {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&screen_w.to_le_bytes());
        gif.extend_from_slice(&screen_h.to_le_bytes());
        gif.extend_from_slice(&[0x00, 0x00, 0x00]); // no global color table
        for &(left, top, w, h) in frames {
            gif.push(0x2C); // image descriptor
            for value in [left, top, w, h] {
                gif.extend_from_slice(&value.to_le_bytes());
            }
            gif.push(0x00); // no local color table
            gif.push(0x02); // LZW minimum code size
            gif.extend_from_slice(&[0x02, 0x4C, 0x01]); // tiny LZW sub-block
            gif.push(0x00); // block terminator
        }
        gif.push(0x3B); // trailer
        gif
    }

    #[test]
    fn gif_inspector_blocks_oversized_canvas_and_zero_header_subframe_work_bypass() {
        // Tightened MaxSide = 1024 rejects 1025x1025
        let too_wide = build_synthetic_gif(1025, 100, &[(0, 0, 1025, 100)]);
        assert!(SecurityGuards::inspect_gif(&too_wide).is_none());

        // Header 0x0 with tiny 1x1 frame 0 followed by 60 frames of 1024x1024 (~62.9M pixels > 40M MaxWork):
        // previously bypassed MaxWork because width/height froze at 1x1 after frame 0.
        let mut bomb_frames = vec![(0, 0, 1, 1)];
        bomb_frames.extend(std::iter::repeat_n((0, 0, 1024, 1024), 60));
        let bomb = build_synthetic_gif(0, 0, &bomb_frames);

        let inspected = SecurityGuards::inspect_gif(&bomb).unwrap();
        assert_eq!((inspected.width, inspected.height), (1024, 1024));
        // 40_000_000 / (1024*1024) = 38 max frames (never all 61)
        assert!(inspected.frames <= 38, "got {} frames", inspected.frames);
        assert_eq!(inspected.data.last(), Some(&0x3B));
        assert!(matches!(inspected.data, Cow::Owned(_)));

        // A clean small GIF is handed back as it came
        let small = build_synthetic_gif(8, 8, &[(0, 0, 8, 8), (4, 4, 4, 4)]);
        let ok = SecurityGuards::inspect_gif(&small).unwrap();
        assert_eq!((ok.width, ok.height, ok.frames), (8, 8, 2));
        assert!(matches!(ok.data, Cow::Borrowed(_)));

        // A frame reaching past the 1024 limit ends the stream there
        let past = build_synthetic_gif(0, 0, &[(0, 0, 16, 16), (1020, 0, 16, 16)]);
        let cut = SecurityGuards::inspect_gif(&past).unwrap();
        assert_eq!((cut.width, cut.height, cut.frames), (16, 16, 1));
        assert!(SecurityGuards::inspect_gif(b"GIF89a").is_none());
        assert!(SecurityGuards::inspect_gif(b"not a gif at all").is_none());
    }

    #[test]
    fn gif_decoder_compute_last_required_frames_tracks_last_consumer_for_eviction() {
        // Frame 0 needed by frames 2 and 5; frame 3 needed by frame 6; adjacent refs (i-1) are ignored
        let last = SecurityGuards::compute_last_required_frames(&[-1, 0, 0, 2, 3, 0, 3, 6]);
        assert_eq!(last.len(), 2);
        assert_eq!(last[&0], 5);
        assert_eq!(last[&3], 6);
        assert!(!last.contains_key(&2));
        assert!(!last.contains_key(&6));
    }

    #[test]
    fn progressive_lockout_delay_escalates_after_5_failures_and_caps_at_300s() {
        let secs = Duration::from_secs;
        assert_eq!(SecurityGuards::progressive_lockout_delay(0), Duration::ZERO);
        assert_eq!(SecurityGuards::progressive_lockout_delay(4), Duration::ZERO);
        assert_eq!(SecurityGuards::progressive_lockout_delay(5), secs(5));
        assert_eq!(SecurityGuards::progressive_lockout_delay(6), secs(10));
        assert_eq!(SecurityGuards::progressive_lockout_delay(7), secs(20));
        assert_eq!(SecurityGuards::progressive_lockout_delay(8), secs(40));
        assert_eq!(SecurityGuards::progressive_lockout_delay(20), secs(300));
        assert_eq!(SecurityGuards::progressive_lockout_delay(i32::MAX), secs(300));
        assert_eq!(SecurityGuards::progressive_lockout_delay(-3), Duration::ZERO);
    }

    #[test]
    fn github_allowlist_is_https_443_and_github_hosts_only() {
        let allowed = |url: &str| SecurityGuards::is_allowed_github_uri(&Url::parse(url).unwrap());
        assert!(allowed("https://api.github.com/repos/ademerci/Holm/releases/latest"));
        assert!(allowed("https://github.com/ademerci/Holm/releases/download/v1/Holm.zip"));
        assert!(allowed("https://objects.githubusercontent.com/github-production-release-asset/holm"));
        assert!(allowed("https://githubusercontent.com/a"));
        assert!(allowed("https://GitHub.com:443/a"));
        assert!(allowed("https://github.com./a"));

        assert!(!allowed("https://evil.example/Holm.zip"));
        assert!(!allowed("http://github.com/ademerci/Holm/releases/latest"));
        assert!(!allowed("https://objects.githubusercontent.com:8443/a.zip"));
        assert!(!allowed("https://user@github.com/a"));
        assert!(!allowed("https://user:pw@github.com/a"));
        assert!(!allowed("https://github.com.evil.example/a"));
        assert!(!allowed("https://evilgithubusercontent.com/a"));
        assert!(!allowed("https://raw.github.com/a"));
        assert!(!allowed("https://140.82.112.3/a"));
        assert!(!allowed("https://[::1]/a"));
    }

    #[test]
    fn private_temp_directory_refuses_names_that_leave_the_folder() {
        let diag = temp_folder("tempdir");
        for bad in ["", "  ", "..", "a/b", "a\\b", "a..b"] {
            let err = SecurityGuards::get_private_temp_directory_in(bad, &diag).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
        let _ = fs::remove_dir_all(&diag);
    }

    #[test]
    fn write_private_file_creates_its_folder_and_refuses_linked_targets() {
        let folder = temp_folder("private-write");
        let target = folder.join("new").join("state.json");
        SecurityGuards::write_private_file(&target, b"{}").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"{}");
        SecurityGuards::write_private_file(&target, b"[1]").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"[1]");

        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            assert_eq!(
                fs::metadata(folder.join("new")).unwrap().permissions().mode() & 0o777,
                0o700
            );
            let outside = folder.join("outside.txt");
            fs::write(&outside, "keep").unwrap();
            let linked_file = folder.join("new").join("linked.json");
            symlink(&outside, &linked_file).unwrap();
            assert!(SecurityGuards::write_private_file(&linked_file, b"x").is_err());
            assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");

            let linked_dir = folder.join("linked-dir");
            symlink(folder.join("new"), &linked_dir).unwrap();
            assert!(SecurityGuards::write_private_file(&linked_dir.join("a.json"), b"x").is_err());
            assert!(!folder.join("new").join("a.json").exists());
        }
        let _ = fs::remove_dir_all(&folder);
    }
}

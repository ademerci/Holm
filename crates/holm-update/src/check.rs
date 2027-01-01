//! The check (`update.md` A.6, `formats-update.md` 4 *Check* steps 1 to 11, plus the signature asset).

use holm_base::json::{self, Node, Source, TextFault, Value};

use crate::version::Version;

/// The repository (`formats-update.md` 2.1, `update.md` S4).
pub const REPOSITORY: &str = "ademerci/Holm";
/// The request of `formats-update.md` 2.2.
pub const LATEST_URL: &str = "https://api.github.com/repos/ademerci/Holm/releases/latest";
/// Headers of the check request (2.2); the downloads send only the first (4).
pub const CHECK_HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "Holm-Updater/1.0"),
    ("Accept", "application/vnd.github+json"),
    ("X-GitHub-Api-Version", "2022-11-28"),
];
/// The one header of both downloads (`update.md` C.3, C.4).
pub const DOWNLOAD_HEADER: (&str, &str) = ("User-Agent", "Holm-Updater/1.0");
/// Largest answer body (2.2).
pub const MAX_ANSWER: usize = 1_048_576;
/// Largest package (2.1).
pub const MAX_PACKAGE: u64 = 268_435_456;
/// Largest signature asset (`update.md` Limits).
pub const MAX_SIGNATURE: u64 = 512;

/// Why a check failed: rows 1, 2, 4, 5 and 6 of `update.md` T2 (row 3 is `Limited`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    Network,
    Redirect,
    Status,
    Answer,
    Release,
}

impl CheckError {
    /// The row of table T2.
    pub fn row(self) -> u8 {
        match self {
            CheckError::Network => 1,
            CheckError::Redirect => 2,
            CheckError::Status => 4,
            CheckError::Answer => 5,
            CheckError::Release => 6,
        }
    }
    /// The code of table T2.
    pub fn code(self) -> &'static str {
        match self {
            CheckError::Network | CheckError::Redirect | CheckError::Status => "HM-I01",
            CheckError::Answer | CheckError::Release => "HM-P01",
        }
    }
}

/// The verdict of a check (`update.md` Inputs, `Fetched`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckVerdict {
    NoUpdate,
    Limited,
    Error(CheckError),
    Unsigned,
    Offer(Offer),
}

/// The newest release that passed every check (`update.md` S2). Only [`judge`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    version: Version,
    tag: String,
    package_name: String,
    size: u64,
    sha256: [u8; 32],
    package_url: String,
    signature_size: u64,
    signature_url: String,
    page_url: String,
}

impl Offer {
    pub fn version(&self) -> Version {
        self.version
    }
    pub fn tag(&self) -> &str {
        &self.tag
    }
    pub fn package_name(&self) -> &str {
        &self.package_name
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }
    pub fn package_url(&self) -> &str {
        &self.package_url
    }
    pub fn signature_size(&self) -> u64 {
        self.signature_size
    }
    pub fn signature_url(&self) -> &str {
        &self.signature_url
    }
    /// `https://github.com/ademerci/Holm/releases/tag/<tag>` (C.10, A.7).
    pub fn page_url(&self) -> &str {
        &self.page_url
    }
}

/// The release page of a tag (`update.md` A.7, C.10).
pub fn page_url(tag: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/{tag}")
}

fn download_url(tag: &str, name: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{name}")
}

/// Judges GitHub's answer: `status` of the last answer, `body` as received. `body` longer than
/// [`MAX_ANSWER`] means the read stopped at the limit (step 3). Redirects are judged before by
/// [`crate::redirect_target`].
pub fn judge(status: u16, body: &[u8], running: Version) -> CheckVerdict {
    match status {
        404 => return CheckVerdict::NoUpdate,
        403 | 429 => return CheckVerdict::Limited,
        200..=299 => {}
        _ => return CheckVerdict::Error(CheckError::Status),
    }
    if body.len() > MAX_ANSWER {
        return CheckVerdict::Error(CheckError::Answer);
    }
    match judge_body(body, running) {
        Ok(v) => v,
        Err(e) => CheckVerdict::Error(e),
    }
}

/// The last member named `name`; its kind is judged by the caller (2.2: last wins, wrong kind is missing).
fn last<'a>(members: &'a [(Result<String, TextFault>, Node)], name: &str) -> Option<&'a Node> {
    members
        .iter()
        .rev()
        .find(|(n, _)| n.as_deref() == Ok(name))
        .map(|(_, v)| v)
}

/// A string member that is read: `Ok(None)` when missing or of another kind, `Err` for a lone surrogate (4).
fn text<'a>(
    members: &'a [(Result<String, TextFault>, Node)],
    name: &str,
) -> Result<Option<&'a str>, CheckError> {
    match last(members, name).map(|n| &n.value) {
        Some(Value::Text(Ok(s))) => Ok(Some(s)),
        Some(Value::Text(Err(_))) => Err(CheckError::Answer),
        _ => Ok(None),
    }
}

fn is_true(members: &[(Result<String, TextFault>, Node)], name: &str) -> bool {
    matches!(
        last(members, name).map(|n| &n.value),
        Some(Value::Bool(true))
    )
}

/// A plain whole number (no point, no exponent) fitting 64 bits (4, step 8).
fn whole(node: Option<&Node>) -> Option<i64> {
    let n = node?;
    if n.value != Value::Number || n.raw.bytes().any(|b| matches!(b, b'.' | b'e' | b'E')) {
        return None;
    }
    n.raw.parse().ok()
}

fn hex32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

type Members = [(Result<String, TextFault>, Node)];

/// Assets whose `name` is exactly `name`.
fn named<'a>(assets: &'a [Node], name: &str) -> Result<Vec<&'a Members>, CheckError> {
    let mut found = Vec::new();
    for a in assets {
        if let Value::Object(m) = &a.value
            && text(m, "name")? == Some(name)
        {
            found.push(m.as_slice());
        }
    }
    Ok(found)
}

fn judge_body(body: &[u8], running: Version) -> Result<CheckVerdict, CheckError> {
    // Step 3.
    let root = json::parse(body, Source::Network).map_err(|_| CheckError::Answer)?;
    let Value::Object(m) = &root.value else {
        return Err(CheckError::Answer);
    };
    // Step 4.
    if is_true(m, "draft") || is_true(m, "prerelease") {
        return Ok(CheckVerdict::NoUpdate);
    }
    // Step 5.
    let Some(tag) = text(m, "tag_name")? else {
        return Ok(CheckVerdict::NoUpdate);
    };
    let Some(version) = Version::from_tag(tag) else {
        return Ok(CheckVerdict::NoUpdate);
    };
    if version <= running {
        return Ok(CheckVerdict::NoUpdate);
    }
    let v = tag.strip_prefix('v').unwrap_or(tag);
    let package_name = format!("Holm-{v}-win-x64.zip");
    // Step 6.
    let Some(Value::List(assets)) = last(m, "assets").map(|n| &n.value) else {
        return Err(CheckError::Release);
    };
    // Step 7.
    let [pkg] = named(assets, &package_name)?[..] else {
        return Err(CheckError::Release);
    };
    // Step 8.
    if text(pkg, "state")? != Some("uploaded") {
        return Err(CheckError::Release);
    }
    let size = whole(last(pkg, "size")).ok_or(CheckError::Release)?;
    if !(1..=MAX_PACKAGE as i64).contains(&size) {
        return Err(CheckError::Release);
    }
    // Step 9.
    let sha256 = text(pkg, "digest")?
        .and_then(|d| d.strip_prefix("sha256:"))
        .and_then(hex32)
        .ok_or(CheckError::Release)?;
    // Step 10.
    let package_url = download_url(tag, &package_name);
    if text(pkg, "browser_download_url")? != Some(package_url.as_str()) {
        return Err(CheckError::Release);
    }
    // The signature asset (`update.md` A.6).
    let sig_name = format!("{package_name}.sig");
    let signature_url = download_url(tag, &sig_name);
    let sigs = named(assets, &sig_name)?;
    let signature_size = match sigs[..] {
        [s] => {
            let size = whole(last(s, "size"));
            let ok = text(s, "state")? == Some("uploaded")
                && size.is_some_and(|n| (1..=MAX_SIGNATURE as i64).contains(&n))
                && text(s, "browser_download_url")? == Some(signature_url.as_str());
            if !ok {
                return Ok(CheckVerdict::Unsigned);
            }
            size.unwrap_or(0) as u64
        }
        _ => return Ok(CheckVerdict::Unsigned),
    };
    // Step 11.
    Ok(CheckVerdict::Offer(Offer {
        version,
        tag: tag.to_owned(),
        package_name,
        size: size as u64,
        sha256,
        package_url,
        signature_size,
        signature_url,
        page_url: page_url(tag),
    }))
}

/// An address or redirect that the rule of `formats-update.md` 2.3 refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadAddress;

/// The redirect rule of `formats-update.md` 2.3 for hop number `hop` (1 for the first redirect):
/// the absolute target, or `Err` (T2 row 2, T3 row 3). `location` is the `Location` header.
pub fn redirect_target(
    current: &str,
    location: Option<&str>,
    hop: usize,
) -> Result<String, BadAddress> {
    if hop > 5 {
        return Err(BadAddress);
    }
    let loc = location.ok_or(BadAddress)?;
    let target = if loc.starts_with('/') && !loc.starts_with("//") {
        let rest = current.strip_prefix("https://").ok_or(BadAddress)?;
        let host_end = rest.find('/').unwrap_or(rest.len());
        format!("https://{}{loc}", &rest[..host_end])
    } else {
        loc.to_owned()
    };
    check_address(&target)?;
    Ok(target)
}

/// An address passes if it is `https`, the default port, no user part, a GitHub DNS name (2.3).
pub fn check_address(url: &str) -> Result<(), BadAddress> {
    let scheme_end = url.find("://").ok_or(BadAddress)?;
    if !url[..scheme_end].eq_ignore_ascii_case("https") {
        return Err(BadAddress);
    }
    let rest = &url[scheme_end + 3..];
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..auth_end];
    if auth.contains('@') || auth.is_empty() {
        return Err(BadAddress);
    }
    let (host, port) = match auth.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (auth, None),
    };
    if port.is_some_and(|p| p != "443") {
        return Err(BadAddress);
    }
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    let dns = !host.is_empty()
        && !host.starts_with('[')
        && !host
            .split('.')
            .all(|l| l.bytes().all(|b| b.is_ascii_digit()))
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    let github = matches!(
        host.as_str(),
        "api.github.com" | "github.com" | "githubusercontent.com"
    ) || host.ends_with(".githubusercontent.com");
    if dns && github {
        Ok(())
    } else {
        Err(BadAddress)
    }
}

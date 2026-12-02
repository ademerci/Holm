//! Handy offline dictation integration parsers and download trust validators
//! (`HandyBridge.cs`).

use sha2::{Digest, Sha256};
use url::Url;

pub const OVERLAY_CLASS: &str = "Tauri Window";
pub const OVERLAY_TITLE: &str = "Recording";
pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/cjpais/Handy/releases/latest";
pub const DOWNLOAD_PREFIX: &str = "https://github.com/cjpais/Handy/releases/download/";
pub const MAX_INSTALLER_BYTES: u64 = 200 * 1024 * 1024;
pub const MAX_METADATA_BYTES: usize = 1024 * 1024;

pub fn overlay_style(settings_json: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(settings_json).ok()?;
    let settings = doc.as_object()?.get("settings")?.as_object()?;
    settings
        .get("overlay_style")?
        .as_str()
        .map(ToString::to_string)
}

pub fn parse_install_location(
    install_location: Option<&str>,
    display_icon: Option<&str>,
) -> Option<String> {
    let location = unquote(install_location.unwrap_or(""));
    if !location.is_empty() {
        let sep = if location.ends_with(['\\', '/']) {
            ""
        } else {
            "\\"
        };
        return Some(format!("{location}{sep}handy.exe"));
    }
    let mut icon = unquote(display_icon.unwrap_or(""));
    if let Some(comma) = icon.rfind(',')
        && comma > 0
        && icon[comma + 1..].trim().parse::<i32>().is_ok()
    {
        icon = unquote(&icon[..comma]);
    }
    if icon.len() >= 4 && icon.as_bytes()[icon.len() - 4..].eq_ignore_ascii_case(b".exe") {
        Some(icon)
    } else {
        None
    }
}

fn unquote(value: &str) -> String {
    value.trim().trim_matches('"').trim().to_string()
}

pub fn pick_installer(release_json: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(release_json).ok()?;
    let assets = doc.as_object()?.get("assets")?.as_array()?;
    for asset in assets {
        let Some(obj) = asset.as_object() else {
            continue;
        };
        let Some(name) = obj.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if !name.to_ascii_lowercase().ends_with("_x64-setup.exe") {
            continue;
        }
        if let Some(url) = obj.get("browser_download_url").and_then(|v| v.as_str())
            && is_trusted_download(url)
        {
            return Some(url.to_string());
        }
    }
    None
}

pub fn pick_digest(release_json: &str, url: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(release_json).ok()?;
    let assets = doc.as_object()?.get("assets")?.as_array()?;
    for asset in assets {
        let Some(obj) = asset.as_object() else {
            continue;
        };
        if obj.get("browser_download_url").and_then(|v| v.as_str()) != Some(url) {
            continue;
        }
        let digest = obj.get("digest").and_then(|v| v.as_str())?;
        let prefix = digest.get(..7)?;
        if !prefix.eq_ignore_ascii_case("sha256:") {
            return None;
        }
        let hex = digest.get(7..)?.to_ascii_lowercase();
        return if is_valid_sha256(&hex) {
            Some(hex)
        } else {
            None
        };
    }
    None
}

pub fn is_trusted_download(raw_url: &str) -> bool {
    let Ok(uri) = Url::parse(raw_url) else {
        return false;
    };
    uri.scheme() == "https"
        && uri.host_str() == Some("github.com")
        && uri.port().is_none()
        && uri.username().is_empty()
        && uri.password().is_none()
        && uri.query().is_none()
        && uri.fragment().is_none()
        && uri.as_str().starts_with(DOWNLOAD_PREFIX)
        && uri.path().to_ascii_lowercase().ends_with("_x64-setup.exe")
}

pub fn is_valid_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_style_and_install_location() {
        assert_eq!(
            overlay_style(r#"{"settings":{"overlay_style":"none"}}"#).as_deref(),
            Some("none")
        );
        assert_eq!(
            overlay_style(r#"{"settings":{"overlay_style":"live"}}"#).as_deref(),
            Some("live")
        );
        assert_eq!(overlay_style(r#"{"settings":{}}"#), None);
        assert_eq!(overlay_style("not json"), None);

        assert_eq!(
            parse_install_location(Some(r#" "C:\Program Files\Handy" "#), None).as_deref(),
            Some(r"C:\Program Files\Handy\handy.exe")
        );
        assert_eq!(
            parse_install_location(None, Some(r#""C:\Users\Me\AppData\Local\Handy\handy.exe",0"#))
                .as_deref(),
            Some(r"C:\Users\Me\AppData\Local\Handy\handy.exe")
        );
        assert_eq!(
            parse_install_location(None, Some(r#"C:\Handy\handy.EXE,12"#)).as_deref(),
            Some(r"C:\Handy\handy.EXE")
        );
        assert_eq!(
            parse_install_location(None, Some(r#"C:\Handy\icon.ico,0"#)),
            None
        );
    }

    #[test]
    fn installer_url_digest_and_trust_validation() {
        let good_url = "https://github.com/cjpais/Handy/releases/download/v1.0.0/Handy_1.0.0_x64-setup.exe";
        let release = format!(
            r#"{{
                "assets": [
                    {{"name": "Handy_1.0.0_x64-setup.exe", "browser_download_url": "{good_url}", "digest": "SHA256:{}"}}
                ]
            }}"#,
            "AB".repeat(32)
        );
        assert_eq!(pick_installer(&release).as_deref(), Some(good_url));
        assert_eq!(
            pick_digest(&release, good_url).as_deref(),
            Some("ab".repeat(32).as_str())
        );

        assert!(is_trusted_download(good_url));
        assert!(!is_trusted_download("http://github.com/cjpais/Handy/releases/download/v1/a_x64-setup.exe"));
        assert!(!is_trusted_download("https://evil.com/cjpais/Handy/releases/download/v1/a_x64-setup.exe"));
        assert!(!is_trusted_download("https://github.com:8443/cjpais/Handy/releases/download/v1/a_x64-setup.exe"));
        assert!(!is_trusted_download("https://user@github.com/cjpais/Handy/releases/download/v1/a_x64-setup.exe"));
        assert!(!is_trusted_download("https://github.com/cjpais/Handy/releases/download/v1/a_x64-setup.exe?raw=1"));
        assert!(!is_trusted_download("https://github.com/other/Handy/releases/download/v1/a_x64-setup.exe"));
        assert!(!is_trusted_download("https://github.com/cjpais/Handy/releases/download/v1/a_arm64.msi"));

        assert!(is_valid_sha256(&"0123456789abcdef".repeat(4)));
        assert!(!is_valid_sha256(&"0123".repeat(15)));
        assert!(!is_valid_sha256(&format!("{}z", "0".repeat(63))));
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn install_location_and_digest_handle_multibyte_utf8_without_panicking() {
        assert_eq!(parse_install_location(None, Some("€€")), None);
        assert_eq!(parse_install_location(None, Some("€€€")), None);
        assert_eq!(parse_install_location(None, Some("a€€€€")), None);
        assert_eq!(
            parse_install_location(None, Some("€€€€.EXE,0")).as_deref(),
            Some("€€€€.EXE")
        );

        let url = "https://github.com/cjpais/Handy/releases/download/v1.0.0/Handy_1.0.0_x64-setup.exe";
        for bad_digest in ["€€", "€€€", "a€€€€", "€€€€€", "sha256:€€€"] {
            let release = format!(
                r#"{{"assets":[{{"name":"Handy_1.0.0_x64-setup.exe","browser_download_url":"{url}","digest":"{bad_digest}"}}]}}"#
            );
            assert_eq!(pick_digest(&release, url), None);
        }
    }
}

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aws_lc_rs::constant_time;
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use zip::ZipArchive;

use crate::ensure_rustls_provider;
use crate::updates::pe_check::{self, PeError, VersionTuple};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRelease {
    pub version: VersionTuple,
    pub tag: String,
    pub release_url: String,
    pub download_url: String,
    pub size: i64,
    pub sha256: String,
}

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("{0}")]
    Http(String),
    #[error("{0}")]
    InvalidData(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl From<PeError> for UpdateError {
    fn from(err: PeError) -> Self {
        match err {
            PeError::Io(e) => UpdateError::Io(e),
            other => UpdateError::InvalidData(other.to_string()),
        }
    }
}

/// Reads public stable releases and stages a verified standalone executable without touching the installed app.
pub struct UpdateService {
    repository_url: String,
    latest_release_url: String,
    client: reqwest::Client,
}

impl Default for UpdateService {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateService {
    pub const REPOSITORY_URL: &'static str = "https://github.com/ademerci/Holm";
    pub const LATEST_RELEASE_URL: &'static str =
        "https://api.github.com/repos/ademerci/Holm/releases/latest";
    pub const MAX_DOWNLOAD_BYTES: i64 = 256 * 1024 * 1024;
    pub const MAX_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;
    pub const MAX_METADATA_BYTES: usize = 1024 * 1024;
    pub const MAX_ENTRIES: usize = 20;
    pub const MAX_EXTRA_ENTRY_BYTES: u64 = 16 * 1024 * 1024;

    pub fn new() -> Self {
        Self {
            repository_url: Self::REPOSITORY_URL.to_string(),
            latest_release_url: Self::LATEST_RELEASE_URL.to_string(),
            client: Self::build_client(),
        }
    }

    pub fn with_endpoints(
        repository_url: impl Into<String>,
        latest_release_url: impl Into<String>,
    ) -> Self {
        Self {
            repository_url: repository_url.into(),
            latest_release_url: latest_release_url.into(),
            client: Self::build_client(),
        }
    }

    fn build_client() -> reqwest::Client {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .user_agent("Holm-Updater/1.0")
            .build()
            .expect("reqwest updater client")
    }

    pub fn asset_name(tag: &str) -> String {
        let stripped = tag.strip_prefix('v').unwrap_or(tag);
        format!("Holm-{stripped}-win-x64.zip")
    }

    pub fn is_valid_sha256_digest(digest: &str) -> Option<String> {
        let hex = digest.strip_prefix("sha256:")?;
        if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(hex.to_ascii_lowercase())
        } else {
            None
        }
    }

    pub async fn check_async(
        &self,
        current_version: &VersionTuple,
    ) -> Result<Option<UpdateRelease>, UpdateError> {
        let mut resp = self
            .client
            .get(&self.latest_release_url)
            .timeout(Duration::from_secs(30))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|e| UpdateError::Http(e.to_string()))?;

        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status == 403 || status == 429 {
            return Err(UpdateError::Http(
                "GitHub is limiting update checks. Try again later.".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(UpdateError::Http(format!("HTTP {status}")));
        }

        let mut metadata = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| UpdateError::Http(e.to_string()))?
        {
            if metadata.len() + chunk.len() > Self::MAX_METADATA_BYTES {
                return Err(UpdateError::InvalidData(
                    "The update response exceeds its size limit.".to_string(),
                ));
            }
            metadata.extend_from_slice(&chunk);
        }

        self.parse_release_json(&metadata, current_version)
    }

    pub fn parse_release_json(
        &self,
        json: &[u8],
        current_version: &VersionTuple,
    ) -> Result<Option<UpdateRelease>, UpdateError> {
        let root: Value = serde_json::from_slice(json)
            .map_err(|_| UpdateError::InvalidData("GitHub returned an invalid release.".to_string()))?;
        let Some(obj) = root.as_object() else {
            return Err(UpdateError::InvalidData(
                "GitHub returned an invalid release.".to_string(),
            ));
        };
        if obj.get("draft").and_then(|v| v.as_bool()) == Some(true)
            || obj.get("prerelease").and_then(|v| v.as_bool()) == Some(true)
        {
            return Ok(None);
        }
        let Some(tag) = obj.get("tag_name").and_then(|v| v.as_str()) else {
            return Ok(None);
        };
        let Some(version) = VersionTuple::parse_stable_tag(tag) else {
            return Ok(None);
        };
        if version <= *current_version {
            return Ok(None);
        }

        let name = Self::asset_name(tag);
        let Some(assets) = obj.get("assets").and_then(|v| v.as_array()) else {
            return Err(UpdateError::InvalidData(
                "The new release does not have an automatic-update download yet.".to_string(),
            ));
        };
        let matches: Vec<&serde_json::Map<String, Value>> = assets
            .iter()
            .filter_map(|v| v.as_object())
            .filter(|a| a.get("name").and_then(|n| n.as_str()) == Some(name.as_str()))
            .collect();
        if matches.len() != 1 {
            return Err(UpdateError::InvalidData(
                "The new release does not have an automatic-update download yet.".to_string(),
            ));
        }
        let asset = matches[0];
        if asset.get("state").and_then(|v| v.as_str()) != Some("uploaded") {
            return Err(UpdateError::InvalidData(
                "The release download is incomplete or too large.".to_string(),
            ));
        }
        let Some(size) = asset.get("size").and_then(|v| v.as_i64()) else {
            return Err(UpdateError::InvalidData(
                "The release download is incomplete or too large.".to_string(),
            ));
        };
        if size <= 0 || size > Self::MAX_DOWNLOAD_BYTES {
            return Err(UpdateError::InvalidData(
                "The release download is incomplete or too large.".to_string(),
            ));
        }
        let digest_raw = asset
            .get("digest")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(sha256) = Self::is_valid_sha256_digest(digest_raw) else {
            return Err(UpdateError::InvalidData(
                "The release download does not have a SHA-256 checksum yet.".to_string(),
            ));
        };

        let release_url = format!("{}/releases/tag/{tag}", self.repository_url);
        let download_url = format!("{}/releases/download/{tag}/{name}", self.repository_url);
        if asset.get("browser_download_url").and_then(|v| v.as_str()) != Some(download_url.as_str())
        {
            return Err(UpdateError::InvalidData(
                "The release download does not belong to Holm.".to_string(),
            ));
        }

        Ok(Some(UpdateRelease {
            version,
            tag: tag.to_string(),
            release_url,
            download_url,
            size,
            sha256,
        }))
    }

    pub fn validate_release(&self, release: &UpdateRelease) -> Result<(), UpdateError> {
        let Some(ver) = VersionTuple::parse_stable_tag(&release.tag) else {
            return Err(UpdateError::InvalidData(
                "The update does not describe a verified Holm release.".to_string(),
            ));
        };
        let expected_dl = format!(
            "{}/releases/download/{}/{}",
            self.repository_url,
            release.tag,
            Self::asset_name(&release.tag)
        );
        let expected_rel = format!("{}/releases/tag/{}", self.repository_url, release.tag);
        if ver != release.version
            || release.size <= 0
            || release.size > Self::MAX_DOWNLOAD_BYTES
            || release.sha256.len() != 64
            || !release.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || release.download_url != expected_dl
            || release.release_url != expected_rel
        {
            return Err(UpdateError::InvalidData(
                "The update does not describe a verified Holm release.".to_string(),
            ));
        }
        Ok(())
    }

    pub async fn download_async(
        &self,
        release: &UpdateRelease,
        staging_directory: &Path,
        mut progress: Option<&mut (dyn FnMut(i32) + Send)>,
    ) -> Result<PathBuf, UpdateError> {
        self.validate_release(release)?;
        let op_name = format!("{:032x}", rand::random::<u128>());
        let op_dir = staging_directory.join(op_name);
        fs::create_dir_all(&op_dir)?;
        let zip_path = op_dir.join("download.zip");
        let exe_path = op_dir.join("Holm.exe");

        let res = (async {
            if let Some(cb) = progress.as_deref_mut() {
                cb(0);
            }
            let mut resp = self
                .client
                .get(&release.download_url)
                .timeout(Duration::from_secs(15 * 60))
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .send()
                .await
                .map_err(|e| UpdateError::Http(e.to_string()))?;

            if !resp.status().is_success() {
                return Err(UpdateError::Http(format!("HTTP {}", resp.status().as_u16())));
            }
            if let Some(len) = resp.content_length()
                && len as i64 != release.size
            {
                return Err(UpdateError::InvalidData(
                    "The release download size changed. Check for updates again.".to_string(),
                ));
            }

            {
                let mut out = File::create_new(&zip_path)?;
                let mut hasher = Sha256::new();
                let mut total: i64 = 0;
                let mut last_progress = 0i32;

                while let Some(chunk) = resp
                    .chunk()
                    .await
                    .map_err(|e| UpdateError::Http(e.to_string()))?
                {
                    total += chunk.len() as i64;
                    if total > release.size {
                        return Err(UpdateError::InvalidData(
                            "The download is larger than the release promised.".to_string(),
                        ));
                    }
                    hasher.update(&chunk);
                    out.write_all(&chunk)?;
                    let percent = ((total * 99) / release.size) as i32;
                    if percent != last_progress {
                        last_progress = percent;
                        if let Some(cb) = progress.as_deref_mut() {
                            cb(percent);
                        }
                    }
                }
                if total != release.size {
                    return Err(UpdateError::InvalidData(
                        "The release download ended early.".to_string(),
                    ));
                }
                let actual_hash = hasher.finalize();
                let expected_hash = decode_hex_32(&release.sha256)?;
                if constant_time::verify_slices_are_equal(&actual_hash, &expected_hash).is_err() {
                    return Err(UpdateError::InvalidData(
                        "The release checksum did not match. The installed app has not been changed."
                            .to_string(),
                    ));
                }
            }

            Self::extract_and_validate(&zip_path, &exe_path, &release.version)?;
            let _ = fs::remove_file(&zip_path);
            if let Some(cb) = progress.as_deref_mut() {
                cb(100);
            }
            Ok(exe_path.clone())
        })
        .await;

        if res.is_err() {
            let _ = fs::remove_dir_all(&op_dir);
        }
        res
    }

    pub fn validate_zip_archive<R: Read + io::Seek>(
        archive: &mut ZipArchive<R>,
    ) -> Result<usize, UpdateError> {
        if archive.has_duplicate_names() {
            return Err(UpdateError::InvalidData(
                "The update archive has an invalid executable.".to_string(),
            ));
        }
        if archive.len() > Self::MAX_ENTRIES {
            return Err(UpdateError::InvalidData(
                "The update archive contains too many files.".to_string(),
            ));
        }
        let mut exe_index: Option<usize> = None;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|_| {
                UpdateError::InvalidData("The update archive is corrupt.".to_string())
            })?;
            let name = entry
                .name()
                .map_err(|_| {
                    UpdateError::InvalidData("The update archive contains an unsafe path.".to_string())
                })?
                .to_string();
            let symlink_attr = ((entry.external_attributes() >> 16) & 0xF000) == 0xA000;
            if name.is_empty()
                || name.contains('/')
                || name.contains('\\')
                || name.contains(':')
                || name == "."
                || name == ".."
                || symlink_attr
                || entry.is_symlink()
            {
                return Err(UpdateError::InvalidData(
                    "The update archive contains an unsafe path.".to_string(),
                ));
            }

            let size = entry.size();
            if name == "Holm.exe" {
                if exe_index.is_some() || size == 0 || size > Self::MAX_EXECUTABLE_BYTES {
                    return Err(UpdateError::InvalidData(
                        "The update archive has an invalid executable.".to_string(),
                    ));
                }
                exe_index = Some(i);
            } else {
                let ext = Path::new(&name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("");
                let allowed_ext = ext.eq_ignore_ascii_case("txt")
                    || ext.eq_ignore_ascii_case("md")
                    || ext.eq_ignore_ascii_case("pdb")
                    || name == "LICENSE";
                if !allowed_ext || size > Self::MAX_EXTRA_ENTRY_BYTES {
                    return Err(UpdateError::InvalidData(
                        "This release needs more than one executable and cannot be installed automatically."
                            .to_string(),
                    ));
                }
            }
        }
        exe_index.ok_or_else(|| {
            UpdateError::InvalidData("The update archive does not contain Holm.exe.".to_string())
        })
    }

    pub fn extract_and_validate(
        zip_path: &Path,
        exe_path: &Path,
        expected_version: &VersionTuple,
    ) -> Result<(), UpdateError> {
        let zip_file = File::open(zip_path)?;
        let mut archive = ZipArchive::new(zip_file).map_err(|_| {
            UpdateError::InvalidData("The update archive is invalid.".to_string())
        })?;
        let exe_idx = Self::validate_zip_archive(&mut archive)?;
        {
            let mut entry = archive.by_index(exe_idx).map_err(|_| {
                UpdateError::InvalidData("The update archive is corrupt.".to_string())
            })?;
            let expected_len = entry.size();
            let mut out = File::create_new(exe_path)?;
            let mut buf = [0u8; 64 * 1024];
            let mut extracted = 0u64;
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                extracted += n as u64;
                if extracted > Self::MAX_EXECUTABLE_BYTES {
                    return Err(UpdateError::InvalidData(
                        "The update response exceeds its size limit.".to_string(),
                    ));
                }
                out.write_all(&buf[..n])?;
            }
            if extracted != expected_len {
                return Err(UpdateError::InvalidData(
                    "The update archive is incomplete.".to_string(),
                ));
            }
        }
        pe_check::validate_holm_executable(exe_path, expected_version)?;
        Ok(())
    }
}

fn decode_hex_32(hex: &str) -> Result<[u8; 32], UpdateError> {
    if hex.len() != 64 {
        return Err(UpdateError::InvalidData("Invalid SHA-256 hex.".to_string()));
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        let s = &hex[i * 2..i * 2 + 2];
        *byte = u8::from_str_radix(s, 16)
            .map_err(|_| UpdateError::InvalidData("Invalid SHA-256 hex.".to_string()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::pe_check::test_helpers::build_synthetic_pe;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn make_zip(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
        let cursor = io::Cursor::new(Vec::new());
        let mut writer = ZipWriter::new(cursor);
        for (name, data, perms) in entries {
            let mut opts = SimpleFileOptions::default();
            if let Some(mode) = perms {
                opts = opts.unix_permissions(*mode);
            }
            writer.start_file(*name, opts).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn parses_valid_and_rejects_invalid_github_release_json() {
        let svc = UpdateService::new();
        let cur = VersionTuple::new(2, 4, 2, 0);
        let valid_json = br#"{
          "tag_name": "v2.5.0",
          "draft": false,
          "prerelease": false,
          "assets": [
            {
              "name": "Holm-2.5.0-win-x64.zip",
              "state": "uploaded",
              "size": 12582912,
              "digest": "sha256:E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855",
              "browser_download_url": "https://github.com/ademerci/Holm/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip"
            }
          ]
        }"#;
        let rel = svc.parse_release_json(valid_json, &cur).unwrap().unwrap();
        assert_eq!(rel.version, VersionTuple::new(2, 5, 0, 0));
        assert_eq!(rel.tag, "v2.5.0");
        assert_eq!(
            rel.sha256,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        // Draft / prerelease / same version skipped
        assert!(svc.parse_release_json(br#"{"tag_name":"v2.5.0","draft":true}"#, &cur).unwrap().is_none());
        assert!(svc.parse_release_json(br#"{"tag_name":"v2.5.0","prerelease":true}"#, &cur).unwrap().is_none());
        assert!(svc.parse_release_json(br#"{"tag_name":"v2.4.2"}"#, &cur).unwrap().is_none());

        // Tampered URL / bad digest / >256 MiB / wrong state rejected
        let tampered_url = valid_json.to_vec();
        let s = String::from_utf8(tampered_url)
            .unwrap()
            .replace("https://github.com/ademerci/Holm/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip", "https://evil.example/Holm.zip");
        assert!(matches!(svc.parse_release_json(s.as_bytes(), &cur), Err(UpdateError::InvalidData(_))));

        let bad_state = String::from_utf8(valid_json.to_vec())
            .unwrap()
            .replace(r#""uploaded""#, r#""starter""#);
        assert!(matches!(svc.parse_release_json(bad_state.as_bytes(), &cur), Err(UpdateError::InvalidData(_))));

        let too_big = String::from_utf8(valid_json.to_vec())
            .unwrap()
            .replace("12582912", "300000000");
        assert!(matches!(svc.parse_release_json(too_big.as_bytes(), &cur), Err(UpdateError::InvalidData(_))));

        // Non-object release JSON rejected
        for non_obj in [b"[]" as &[u8], b"123", b"\"release\"", b"null", b"true"] {
            assert!(
                matches!(svc.parse_release_json(non_obj, &cur), Err(UpdateError::InvalidData(_))),
                "expected InvalidData for {:?}",
                String::from_utf8_lossy(non_obj)
            );
        }
    }

    #[test]
    fn zip_security_checks_block_traversal_symlinks_extra_exes_and_excess_entries() {
        let pe = build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, VersionTuple::new(2, 5, 0, 0), "Holm");

        // Good ZIP
        let good = make_zip(&[("Holm.exe", &pe, None), ("LICENSE", b"MIT", None), ("README.txt", b"hi", None)]);
        let mut arch = ZipArchive::new(io::Cursor::new(&good)).unwrap();
        assert!(UpdateService::validate_zip_archive(&mut arch).is_ok());

        // Zip-slip
        let slip = make_zip(&[("../Holm.exe", &pe, None)]);
        assert!(UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&slip)).unwrap()).is_err());

        // Symlink 0xA000
        let sym = {
            let cursor = io::Cursor::new(Vec::new());
            let mut writer = ZipWriter::new(cursor);
            writer
                .add_symlink("Holm.exe", "/etc/passwd", SimpleFileOptions::default())
                .unwrap();
            writer.finish().unwrap().into_inner()
        };
        assert!(UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&sym)).unwrap()).is_err());

        // Extra DLL
        let extra_dll = make_zip(&[("Holm.exe", &pe, None), ("evil.dll", b"dll", None)]);
        assert!(UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&extra_dll)).unwrap()).is_err());

        // Duplicate Holm.exe rejected (craft 2 entries of equal name length, then patch Hold.exe -> Holm.exe)
        let mut dup_exe = make_zip(&[("Holm.exe", &pe, None), ("Hold.exe", &pe, None)]);
        for i in 0..dup_exe.len().saturating_sub(8) {
            if &dup_exe[i..i + 8] == b"Hold.exe" {
                dup_exe[i..i + 8].copy_from_slice(b"Holm.exe");
            }
        }
        assert!(matches!(
            UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&dup_exe)).unwrap()),
            Err(UpdateError::InvalidData(_))
        ));

        // Extra entry > 16 MiB rejected (zeros deflate cleanly so test buffer is small)
        let huge_txt = vec![b'a'; UpdateService::MAX_EXTRA_ENTRY_BYTES as usize + 1];
        let extra_huge = make_zip(&[("Holm.exe", &pe, None), ("big.txt", &huge_txt, None)]);
        assert!(matches!(
            UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&extra_huge)).unwrap()),
            Err(UpdateError::InvalidData(_))
        ));

        // Missing Holm.exe
        let missing = make_zip(&[("README.txt", b"hi", None)]);
        assert!(UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&missing)).unwrap()).is_err());

        // > 20 entries
        let names: Vec<String> = (0..20).map(|i| format!("f{i}.txt")).collect();
        let mut many: Vec<(&str, &[u8], Option<u32>)> = vec![("Holm.exe", &pe, None)];
        for n in &names {
            many.push((n.as_str(), b"x", None));
        }
        let too_many = make_zip(&many);
        assert!(UpdateService::validate_zip_archive(&mut ZipArchive::new(io::Cursor::new(&too_many)).unwrap()).is_err());
    }

    #[tokio::test]
    async fn loopback_check_and_download_verify_sha256_pe_and_cleanup() {
        let pe = build_synthetic_pe(0x8664, 0x0022, 0x020B, 2, VersionTuple::new(99, 0, 0, 0), "Holm");
        let zip_bytes = make_zip(&[("Holm.exe", &pe, None), ("LICENSE", b"MIT", None)]);
        let sha_hex: String = Sha256::digest(&zip_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let repo_url = format!("http://127.0.0.1:{port}");
        let latest_url = format!("{repo_url}/latest");

        let zip_c = zip_bytes.clone();
        let sha_c = sha_hex.clone();
        let repo_c = repo_url.clone();
        let server = tokio::spawn(async move {
            // 1. Check -> 200 OK release JSON
            let (mut s1, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s1.read(&mut buf).await;
            let body = format!(
                r#"{{"tag_name":"v99.0.0","draft":false,"prerelease":false,"assets":[{{"name":"Holm-99.0.0-win-x64.zip","state":"uploaded","size":{},"digest":"sha256:{sha_c}","browser_download_url":"{repo_c}/releases/download/v99.0.0/Holm-99.0.0-win-x64.zip"}}]}}"#,
                zip_c.len()
            );
            s1.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            let _ = s1.shutdown().await;
            drop(s1);

            // 2. Download -> valid zip
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await;
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                zip_c.len()
            );
            s2.write_all(hdr.as_bytes()).await.unwrap();
            s2.write_all(&zip_c).await.unwrap();
            let _ = s2.shutdown().await;
            drop(s2);

            // 3. Check -> 429 rate limit
            let (mut s3, _) = listener.accept().await.unwrap();
            let _ = s3.read(&mut buf).await;
            s3.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s3.shutdown().await;
            drop(s3);

            // 4. Download -> corrupt bytes -> must clean up op dir
            let (mut s4, _) = listener.accept().await.unwrap();
            let _ = s4.read(&mut buf).await;
            let bad = vec![0u8; zip_c.len()];
            let hdr2 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bad.len()
            );
            s4.write_all(hdr2.as_bytes()).await.unwrap();
            s4.write_all(&bad).await.unwrap();
            let _ = s4.shutdown().await;
        });

        let svc = UpdateService::with_endpoints(&repo_url, &latest_url);
        let rel = svc
            .check_async(&VersionTuple::new(2, 4, 2, 0))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rel.version, VersionTuple::new(99, 0, 0, 0));

        let staging = std::env::temp_dir().join(format!(
            "holm-upd-stage-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let mut last_pct = -1;
        let exe_path = svc
            .download_async(&rel, &staging, Some(&mut |p| last_pct = p))
            .await
            .unwrap();
        assert_eq!(last_pct, 100);
        assert!(exe_path.exists());
        assert!(!exe_path.parent().unwrap().join("download.zip").exists());

        // 429 error
        assert!(matches!(
            svc.check_async(&VersionTuple::new(2, 4, 2, 0)).await,
            Err(UpdateError::Http(_))
        ));

        // Corrupt checksum error cleans up operation dir
        let staging_bad = staging.join("bad");
        fs::create_dir_all(&staging_bad).unwrap();
        assert!(matches!(
            svc.download_async(&rel, &staging_bad, None).await,
            Err(UpdateError::InvalidData(_))
        ));
        assert_eq!(fs::read_dir(&staging_bad).unwrap().count(), 0);

        server.await.unwrap();
        let _ = fs::remove_dir_all(&staging);
    }

    #[tokio::test]
    async fn loopback_404_403_oversized_metadata_content_length_mismatch_and_pe_fail_cleanup() {
        let bad_pe = build_synthetic_pe(
            0x8664,
            0x0022,
            0x020B,
            2,
            VersionTuple::new(99, 0, 0, 0),
            "NotHolm",
        );
        let bad_pe_zip = make_zip(&[("Holm.exe", &bad_pe, None)]);
        let bad_pe_sha: String = Sha256::digest(&bad_pe_zip)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let repo_url = format!("http://127.0.0.1:{port}");
        let latest_url = format!("{repo_url}/latest");

        let zip_c = bad_pe_zip.clone();
        let server = tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            // 1. 404 Not Found -> Ok(None)
            let (mut s1, _) = listener.accept().await.unwrap();
            let _ = s1.read(&mut buf).await;
            s1.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s1.shutdown().await;
            drop(s1);

            // 2. 403 Forbidden -> rate limit Http error
            let (mut s2, _) = listener.accept().await.unwrap();
            let _ = s2.read(&mut buf).await;
            s2.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let _ = s2.shutdown().await;
            drop(s2);

            // 3. Metadata > 1 MiB -> InvalidData
            let (mut s3, _) = listener.accept().await.unwrap();
            let _ = s3.read(&mut buf).await;
            let oversized_len = UpdateService::MAX_METADATA_BYTES + 64;
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {oversized_len}\r\nConnection: close\r\n\r\n"
            );
            s3.write_all(hdr.as_bytes()).await.unwrap();
            let chunk = vec![b' '; 64 * 1024];
            let mut rem = oversized_len;
            while rem > 0 {
                let n = rem.min(chunk.len());
                if s3.write_all(&chunk[..n]).await.is_err() {
                    break;
                }
                rem -= n;
            }
            let _ = s3.shutdown().await;
            drop(s3);

            // 4. Content-Length != release.size -> InvalidData + op_dir cleanup
            let (mut s4, _) = listener.accept().await.unwrap();
            let _ = s4.read(&mut buf).await;
            let wrong_len = zip_c.len() + 10;
            let hdr4 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {wrong_len}\r\nConnection: close\r\n\r\n"
            );
            s4.write_all(hdr4.as_bytes()).await.unwrap();
            let _ = s4.shutdown().await;
            drop(s4);

            // 5. Valid ZIP + matching SHA-256 + matching Content-Length, but PE ProductName != "Holm"
            let (mut s5, _) = listener.accept().await.unwrap();
            let _ = s5.read(&mut buf).await;
            let hdr5 = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                zip_c.len()
            );
            s5.write_all(hdr5.as_bytes()).await.unwrap();
            s5.write_all(&zip_c).await.unwrap();
            let _ = s5.shutdown().await;
        });

        let svc = UpdateService::with_endpoints(&repo_url, &latest_url);
        let cur = VersionTuple::new(2, 4, 2, 0);

        // 1. 404 -> Ok(None)
        assert_eq!(svc.check_async(&cur).await.unwrap(), None);

        // 2. 403 -> rate limit error
        let err_403 = svc.check_async(&cur).await.unwrap_err();
        assert!(matches!(err_403, UpdateError::Http(ref m) if m.contains("limiting")));

        // 3. Metadata > 1 MiB
        let err_meta = svc.check_async(&cur).await.unwrap_err();
        assert!(matches!(err_meta, UpdateError::InvalidData(ref m) if m.contains("size limit")));

        // 4. Content-Length mismatch cleans up op_dir
        let rel = UpdateRelease {
            version: VersionTuple::new(99, 0, 0, 0),
            tag: "v99.0.0".to_string(),
            release_url: format!("{repo_url}/releases/tag/v99.0.0"),
            download_url: format!("{repo_url}/releases/download/v99.0.0/Holm-99.0.0-win-x64.zip"),
            size: bad_pe_zip.len() as i64,
            sha256: bad_pe_sha,
        };
        let staging = std::env::temp_dir().join(format!(
            "holm-upd-err-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&staging).unwrap();

        let err_len = svc.download_async(&rel, &staging, None).await.unwrap_err();
        assert!(matches!(err_len, UpdateError::InvalidData(ref m) if m.contains("size changed")));
        assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);

        // 5. PE validation failure inside download_async cleans up op_dir
        let err_pe = svc.download_async(&rel, &staging, None).await.unwrap_err();
        assert!(matches!(err_pe, UpdateError::InvalidData(_)));
        assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);

        server.await.unwrap();
        let _ = fs::remove_dir_all(&staging);
    }
}

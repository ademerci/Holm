use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;

use crate::ensure_rustls_provider;
use crate::system::ai_usage::AiUsageLimit;
use crate::system::antigravity_limits::AntigravityLimits;

/// Uses the connection descriptor created by the signed-in Antigravity desktop app.
pub struct AntigravityDesktopQuota;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesktopDescriptor {
    pub port: u16,
    pub pid: u32,
    pub csrf_token: String,
}

impl AntigravityDesktopQuota {
    pub const MAX_DESCRIPTOR: usize = 4 * 1024;
    pub const MAX_RESPONSE: usize = 128 * 1024;
    pub const QUOTA_PATH: &'static str =
        "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";

    pub async fn read_async(home: &Path) -> Vec<AiUsageLimit> {
        if home.as_os_str().is_empty() {
            return Vec::new();
        }
        let directory = home.join(".gemini").join("antigravity").join("daemon");
        if !directory.is_dir() {
            return Vec::new();
        }

        let Ok(entries) = fs::read_dir(&directory) else {
            return Vec::new();
        };
        let mut files: Vec<(PathBuf, Timestamp, u64)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("hub_") || !name.ends_with(".json") {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if is_reparse_or_symlink(&meta) || !meta.is_file() {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let Ok(ts) = Timestamp::try_from(modified) else {
                continue;
            };
            files.push((path, ts, meta.len()));
        }
        files.sort_by_key(|a| std::cmp::Reverse(a.1));

        let Ok(client) = build_local_client() else {
            return Vec::new();
        };

        let fut = async {
            for (path, mtime, len) in files {
                let limits = Self::read_endpoint_async(&client, &path, mtime, len).await;
                if !limits.is_empty() {
                    return limits;
                }
            }
            Vec::new()
        };

        tokio::time::timeout(Duration::from_secs(4), fut)
            .await
            .unwrap_or_default()
    }

    async fn read_endpoint_async(
        client: &reqwest::Client,
        descriptor_path: &Path,
        descriptor_written: Timestamp,
        hint_len: u64,
    ) -> Vec<AiUsageLimit> {
        if hint_len > Self::MAX_DESCRIPTOR as u64 {
            return Vec::new();
        }
        let Ok(mut file) = File::open(descriptor_path) else {
            return Vec::new();
        };
        let mut buf = Vec::new();
        if (&mut file)
            .take((Self::MAX_DESCRIPTOR + 1) as u64)
            .read_to_end(&mut buf)
            .is_err()
        {
            return Vec::new();
        }
        if buf.len() > Self::MAX_DESCRIPTOR {
            return Vec::new();
        }
        let Some(file_name) = descriptor_path.file_name().and_then(|s| s.to_str()) else {
            return Vec::new();
        };
        let Some(desc) = parse_descriptor_bytes(file_name, &buf) else {
            return Vec::new();
        };
        if !is_desktop_server(desc.pid, descriptor_written) {
            return Vec::new();
        }

        Self::query_endpoint_async(client, desc.port, &desc.csrf_token).await
    }

    pub(crate) async fn query_endpoint_async(
        client: &reqwest::Client,
        port: u16,
        csrf_token: &str,
    ) -> Vec<AiUsageLimit> {
        let url = format!("http://127.0.0.1:{port}{}", Self::QUOTA_PATH);
        let Ok(mut resp) = client
            .post(&url)
            .header("content-type", "application/json")
            .header("x-codeium-csrf-token", csrf_token)
            .body("{}")
            .send()
            .await
        else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        if let Some(len) = resp.content_length()
            && len > Self::MAX_RESPONSE as u64
        {
            return Vec::new();
        }
        let mut body = Vec::new();
        while let Ok(Some(chunk)) = resp.chunk().await {
            if body.len() + chunk.len() > Self::MAX_RESPONSE {
                return Vec::new();
            }
            body.extend_from_slice(&chunk);
        }
        AntigravityLimits::parse_desktop(&body)
    }
}

pub(crate) fn build_local_client() -> Result<reqwest::Client, reqwest::Error> {
    ensure_rustls_provider();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
}

pub(crate) fn parse_descriptor_bytes(file_name: &str, bytes: &[u8]) -> Option<DesktopDescriptor> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let port_i64 = root.get("httpPort")?.as_i64()?;
    let pid_i64 = root.get("pid")?.as_i64()?;
    let port = u16::try_from(port_i64).ok().filter(|&p| p >= 1)?;
    let pid = u32::try_from(pid_i64).ok().filter(|&p| p >= 1)?;
    if file_name != format!("hub_{port}.json") {
        return None;
    }
    let csrf_token = root.get("csrfToken")?.as_str()?;
    if csrf_token.is_empty()
        || csrf_token.len() > 256
        || csrf_token.chars().any(|c| !('!'..='~').contains(&c))
    {
        return None;
    }
    Some(DesktopDescriptor {
        port,
        pid,
        csrf_token: csrf_token.to_string(),
    })
}

pub(crate) fn verify_server_executable(
    executable: &Path,
    start_time: Option<Timestamp>,
    descriptor_written: Timestamp,
) -> bool {
    if start_time.is_some_and(|st| st > descriptor_written) {
        return false;
    }
    let Some(stem) = executable.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    if stem != "language_server" && !stem.starts_with("language_server_") {
        return false;
    }
    let Some(bin_dir) = executable.parent() else {
        return false;
    };
    if bin_dir.file_name().and_then(|s| s.to_str()) != Some("bin") {
        return false;
    }
    let Some(resources_dir) = bin_dir.parent() else {
        return false;
    };
    if resources_dir.file_name().and_then(|s| s.to_str()) != Some("resources") {
        return false;
    }
    resources_dir.join("app.asar").exists()
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn is_desktop_server(pid: u32, descriptor_written: Timestamp) -> bool {
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    let Ok(exe) = fs::read_link(proc_dir.join("exe")) else {
        return false;
    };
    let start_time = linux_proc_start_time(&proc_dir);
    let Some(st) = start_time else {
        return false;
    };
    verify_server_executable(&exe, Some(st), descriptor_written)
}

#[cfg(target_os = "linux")]
fn linux_proc_start_time(proc_dir: &Path) -> Option<Timestamp> {
    let stat = fs::read_to_string(proc_dir.join("stat")).ok()?;
    let rparen = stat.rfind(')')?;
    let after = stat.get(rparen + 2..)?;
    let fields: Vec<&str> = after.split_whitespace().collect();
    // field 22 in /proc/<pid>/stat is starttime (0-indexed after comm+space: index 19)
    let start_ticks: u64 = fields.get(19)?.parse().ok()?;

    let proc_stat = fs::read_to_string("/proc/stat").ok()?;
    let btime_secs: i64 = proc_stat
        .lines()
        .find_map(|line| line.strip_prefix("btime ")?.trim().parse().ok())?;
    // Linux USER_HZ is 100 on x86_64/aarch64; fallback to /proc/pid dir mtime if ambiguous.
    let start_secs = btime_secs + (start_ticks / 100) as i64;
    Timestamp::from_second(start_secs).ok()
}

#[cfg(windows)]
fn is_desktop_server(pid: u32, descriptor_written: Timestamp) -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit_handle: i32, pid: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn QueryFullProcessImageNameW(
            process: isize,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn GetProcessTimes(
            process: isize,
            creation_time: *mut FileTime,
            exit_time: *mut FileTime,
            kernel_time: *mut FileTime,
            user_time: *mut FileTime,
        ) -> i32;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return false;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok_name = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        let ok_times = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);

        if ok_name == 0 || ok_times == 0 || size == 0 {
            return false;
        }
        let exe = PathBuf::from(OsString::from_wide(&buf[..size as usize]));
        let ticks = ((creation.high as u64) << 32) | (creation.low as u64);
        let unix_100ns = ticks.saturating_sub(116_444_736_000_000_000);
        let secs = (unix_100ns / 10_000_000) as i64;
        let nanos = ((unix_100ns % 10_000_000) * 100) as i32;
        let Ok(st) = Timestamp::new(secs, nanos) else {
            return false;
        };
        verify_server_executable(&exe, Some(st), descriptor_written)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn is_desktop_server(_pid: u32, _descriptor_written: Timestamp) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn descriptor_and_server_executable_validation() {
        let valid = br#"{"httpPort":41234,"pid":999,"csrfToken":"tok_123!"}"#;
        let desc = parse_descriptor_bytes("hub_41234.json", valid).unwrap();
        assert_eq!(desc.port, 41234);
        assert_eq!(desc.pid, 999);
        assert_eq!(desc.csrf_token, "tok_123!");

        assert!(parse_descriptor_bytes("hub_9999.json", valid).is_none());
        assert!(
            parse_descriptor_bytes(
                "hub_41234.json",
                br#"{"httpPort":41234,"pid":999,"csrfToken":"bad token"}"#
            )
            .is_none()
        );
        assert!(
            parse_descriptor_bytes(
                "hub_41234.json",
                br#"{"httpPort":0,"pid":999,"csrfToken":"tok"}"#
            )
            .is_none()
        );

        let dir = std::env::temp_dir().join(format!(
            "holm-ag-desk-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let resources = dir.join("resources");
        let bin = resources.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(resources.join("app.asar"), b"asar").unwrap();
        let exe = bin.join("language_server_linux_x64");
        fs::write(&exe, b"bin").unwrap();

        let written: Timestamp = "2026-12-03T12:00:00Z".parse().unwrap();
        let before: Timestamp = "2026-12-03T11:59:00Z".parse().unwrap();
        let after: Timestamp = "2026-12-03T12:01:00Z".parse().unwrap();
        assert!(verify_server_executable(&exe, Some(before), written));
        assert!(!verify_server_executable(&exe, Some(after), written));
        assert!(!verify_server_executable(&bin.join("other"), Some(before), written));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn query_endpoint_sends_csrf_header_and_parses_response() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.contains(AntigravityDesktopQuota::QUOTA_PATH));
            assert!(req.to_ascii_lowercase().contains("x-codeium-csrf-token: secret-csrf"));
            let body = r#"{"response":{"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"gemini-5h","window":"5h","remainingFraction":0.75,"resetTime":"2026-12-03T22:30:00Z"}]}]}}"#;
            sock.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
            let _ = sock.shutdown().await;
        });

        let client = build_local_client().unwrap();
        let limits =
            AntigravityDesktopQuota::query_endpoint_async(&client, port, "secret-csrf").await;
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used_percent.round() as i64, 25);
        assert_eq!(limits[0].group.as_deref(), Some("Gemini Models"));
        server.await.unwrap();
    }
}

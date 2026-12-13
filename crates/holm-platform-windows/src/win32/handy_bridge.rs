//! Handy offline dictation install discovery, settings check, process launch, and verified
//! GitHub release installer download (`HandyBridge.cs`).

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, Write};
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use holm_core::security::{GitHubRequestError, SafeDnsResolver, SecurityGuards};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::logic::clipboard::exe_stem;
use crate::logic::handy::{
    HandySignature, LATEST_RELEASE_URL, MAX_INSTALLER_BYTES, MAX_METADATA_BYTES,
    classify_wintrust_result, normalize_sha256, overlay_style, parse_install_location,
    pick_installer_release, validate_download_request,
};
use crate::win32::dll_security::load_system32_dll;
use crate::win32::native::{from_wide_nul, to_wide};

const WINTRUST_ACTION_GENERIC_VERIFY_V2: windows_sys::core::GUID =
    windows_sys::core::GUID::from_u128(0x00aac56b_cd44_11d0_8cc2_00c04fc295ee);

#[repr(C)]
#[allow(non_snake_case)]
struct WINTRUST_FILE_INFO {
    cbStruct: u32,
    pcwszFilePath: *const u16,
    hFile: HANDLE,
    pgKnownSubject: *const windows_sys::core::GUID,
}

#[repr(C)]
#[allow(non_snake_case)]
struct WINTRUST_DATA {
    cbStruct: u32,
    pPolicyCallbackData: *mut c_void,
    pSIPClientData: *mut c_void,
    dwUIChoice: u32,
    fdwRevocationChecks: u32,
    dwUnionChoice: u32,
    pFile: *mut WINTRUST_FILE_INFO,
    dwStateAction: u32,
    hWVTStateData: HANDLE,
    pwszURLReference: *const u16,
    dwProvFlags: u32,
    dwUIContext: u32,
    pSignatureSettings: *mut c_void,
}

const HANDY_UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Handy";
const WAIT_OBJECT_0: u32 = 0;

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn query_reg_string(key: &RegKey, name: &str) -> Option<String> {
    let wname = to_wide(name);
    let mut val_type: REG_VALUE_TYPE = 0;
    let mut cb_data: u32 = 0;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            wname.as_ptr(),
            ptr::null(),
            &mut val_type,
            ptr::null_mut(),
            &mut cb_data,
        )
    };
    if status != ERROR_SUCCESS || cb_data == 0 || (val_type != REG_SZ && val_type != REG_EXPAND_SZ)
    {
        return None;
    }
    let mut bytes = vec![0u8; cb_data as usize];
    let status2 = unsafe {
        RegQueryValueExW(
            key.0,
            wname.as_ptr(),
            ptr::null(),
            &mut val_type,
            bytes.as_mut_ptr(),
            &mut cb_data,
        )
    };
    if status2 != ERROR_SUCCESS {
        return None;
    }
    let used = (cb_data as usize).min(bytes.len());
    let wide: Vec<u16> = bytes[..used]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(from_wide_nul(&wide))
}

/// `%APPDATA%\com.pais.handy\settings_store.json`
pub fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|appdata| {
            PathBuf::from(appdata)
                .join("com.pais.handy")
                .join("settings_store.json")
        })
}

/// `true` when Handy's `settings.overlay_style` is `"none"`.
pub fn overlay_off() -> bool {
    let Some(path) = settings_path() else {
        return false;
    };
    let Ok(json) = fs::read_to_string(path) else {
        return false;
    };
    overlay_style(&json).as_deref() == Some("none")
}

/// Looks up `handy.exe` via HKCU Uninstall registry entry, falling back to `%LOCALAPPDATA%\Handy\handy.exe`.
pub fn find_install() -> Option<String> {
    let subkey = to_wide(HANDY_UNINSTALL_KEY);
    let mut hkey: HKEY = ptr::null_mut();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status == ERROR_SUCCESS && !hkey.is_null() {
        let key = RegKey(hkey);
        let install_loc = query_reg_string(&key, "InstallLocation");
        let display_icon = query_reg_string(&key, "DisplayIcon");
        if let Some(path) = parse_install_location(install_loc.as_deref(), display_icon.as_deref())
            && Path::new(&path).is_file()
            && !SecurityGuards::is_link(Path::new(&path))
        {
            return Some(path);
        }
    }

    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let fallback = PathBuf::from(local).join("Handy").join("handy.exe");
        if fallback.is_file() && !SecurityGuards::is_link(&fallback) {
            return Some(fallback.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_handy_running() -> bool {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return false;
    }
    let _guard = HandleGuard(snap);

    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap, &mut entry) } == 0 {
        return false;
    }
    loop {
        let name = from_wide_nul(&entry.szExeFile);
        if exe_stem(&name).eq_ignore_ascii_case("handy") {
            return true;
        }
        if unsafe { Process32NextW(snap, &mut entry) } == 0 {
            break;
        }
    }
    false
}

/// Launches Handy with `--start-hidden` if not already running.
pub fn launch(program: &str) {
    if program.trim().is_empty() || is_handy_running() {
        return;
    }
    if !is_verified_install_path(Some(program), find_install().as_deref()) {
        holm_core::diag::Diag::log("Handy launch refused: path did not match verified installation.");
        return;
    }
    let Ok(program) = std::path::absolute(program) else {
        return;
    };
    let _ = Command::new(program)
        .arg("--start-hidden")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// True only when `candidate` is the detected Handy installation itself: an existing file that
/// is not a link.
pub fn is_verified_install_path(candidate: Option<&str>, detected_install: Option<&str>) -> bool {
    let (Some(candidate), Some(detected)) = (
        candidate.filter(|s| !s.trim().is_empty()),
        detected_install.filter(|s| !s.trim().is_empty()),
    ) else {
        return false;
    };
    let (Ok(full_candidate), Ok(full_install)) =
        (std::path::absolute(candidate), std::path::absolute(detected))
    else {
        return false;
    };
    full_candidate
        .to_string_lossy()
        .eq_ignore_ascii_case(&full_install.to_string_lossy())
        && full_candidate.is_file()
        && !SecurityGuards::is_link(&full_candidate)
}

/// Follows no redirect by itself ([`github_get`] checks each one) and connects only to public
/// addresses.
pub fn build_http_client() -> Result<reqwest::Client, String> {
    holm_core::ensure_rustls_provider();
    reqwest::Client::builder()
        .user_agent("Holm/1.0")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(120))
        .dns_resolver(std::sync::Arc::new(SafeDnsResolver::with_loopback_allowed(false)))
        .build()
        .map_err(|e| e.to_string())
}

/// A GET that follows redirects only to addresses `allowed` accepts (GitHub's, outside tests),
/// within `timeout` in all. GitHub's API headers go only with `api`.
async fn github_get(
    http: &reqwest::Client,
    url: &str,
    api: bool,
    timeout: Duration,
    allowed: impl Fn(&url::Url) -> bool,
) -> Result<reqwest::Response, String> {
    let initial = url::Url::parse(url).map_err(|e| e.to_string())?;
    let deadline = std::time::Instant::now() + timeout;
    let response = SecurityGuards::send_with_checked_redirects(
        |uri| {
            let request = http
                .get(uri.clone())
                .timeout(deadline.saturating_duration_since(std::time::Instant::now()));
            if api {
                request
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2022-11-28")
            } else {
                request
            }
        },
        &initial,
        allowed,
    )
    .await
    .map_err(|e| match e {
        GitHubRequestError::Refused(message) => message.to_string(),
        GitHubRequestError::Http(e) => e.to_string(),
    })?;
    response.error_for_status().map_err(|e| e.to_string())
}

pub async fn find_installer_url_async(
    http: &reqwest::Client,
) -> Result<Option<(String, String)>, String> {
    let mut response = github_get(
        http,
        LATEST_RELEASE_URL,
        true,
        Duration::from_secs(30),
        SecurityGuards::is_allowed_github_uri,
    )
    .await?;

    if let Some(len) = response.content_length()
        && len > MAX_METADATA_BYTES as u64
    {
        return Err("Handy release metadata exceeds size limit".to_string());
    }

    let mut buf = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if buf.len() + chunk.len() > MAX_METADATA_BYTES {
            return Err("Handy release metadata exceeds size limit".to_string());
        }
        buf.extend_from_slice(&chunk);
    }

    let json = String::from_utf8(buf).map_err(|e| e.to_string())?;
    Ok(pick_installer_release(&json))
}

pub async fn download_installer_async(
    http: &reqwest::Client,
    url: &str,
    sha256: Option<&str>,
    cancel: &AtomicBool,
) -> Result<(PathBuf, PathBuf), String> {
    static SEQ: AtomicU64 = AtomicU64::new(1);

    let expected = validate_download_request(url, sha256).map_err(str::to_string)?;

    let base_dir = SecurityGuards::get_private_temp_directory("handy").map_err(|e| e.to_string())?;
    let folder = base_dir.join(format!(
        "{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    SecurityGuards::ensure_private_directory(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("Handy-x64-setup.exe");

    let download_res: Result<(), String> = async {
        let mut response = github_get(
            http,
            url,
            false,
            Duration::from_secs(15 * 60),
            SecurityGuards::is_allowed_github_uri,
        )
        .await?;

        if let Some(len) = response.content_length()
            && len > MAX_INSTALLER_BYTES
        {
            return Err("The Handy installer is too large.".to_string());
        }

        {
            let mut file = SecurityGuards::open_new_private_file(&path).map_err(|e| e.to_string())?;
            let mut total: u64 = 0;

            while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".to_string());
                }
                total = total
                    .checked_add(chunk.len() as u64)
                    .ok_or_else(|| "The download exceeds its size limit.".to_string())?;
                if total > MAX_INSTALLER_BYTES {
                    return Err("The download exceeds its size limit.".to_string());
                }
                file.write_all(&chunk).map_err(|e| e.to_string())?;
            }

            if total == 0 {
                return Err("The Handy installer download was empty.".to_string());
            }
            file.flush().map_err(|e| e.to_string())?;
        }

        verify_installer_file(&path, &expected)
    }
    .await;

    if let Err(err) = download_res {
        let _ = fs::remove_dir_all(&folder);
        return Err(err);
    }

    Ok((folder, path))
}

/// Verifies SHA-256 and Authenticode over the same open inode while writes are denied
/// (`HandyBridge.VerifyInstallerAsync`).
pub fn verify_installer_file(path: &Path, sha256: &str) -> Result<(), String> {
    let expected = normalize_sha256(sha256)
        .ok_or_else(|| "Handy's release has no valid SHA-256 digest.".to_string())?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut actual = String::with_capacity(digest.len() * 2);
    for b in digest {
        actual.push(HEX[(b >> 4) as usize] as char);
        actual.push(HEX[(b & 0x0f) as usize] as char);
    }
    if actual != expected {
        return Err("The Handy installer doesn't match its release.".to_string());
    }
    let _ = file.rewind();
    if verify_authenticode_handle(file.as_raw_handle()) == HandySignature::Invalid {
        return Err("The Handy installer's signature is not valid.".to_string());
    }
    Ok(())
}

pub fn verify_authenticode(path: &Path) -> HandySignature {
    let Ok(file) = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(path)
    else {
        return HandySignature::Invalid;
    };
    verify_authenticode_handle(file.as_raw_handle())
}

fn verify_authenticode_handle(handle: HANDLE) -> HandySignature {
    type WinVerifyTrustFn = unsafe extern "system" fn(
        *mut c_void,
        *mut windows_sys::core::GUID,
        *mut WINTRUST_DATA,
    ) -> i32;

    let Ok(wintrust) = (unsafe { load_system32_dll("wintrust.dll") }) else {
        return HandySignature::Invalid;
    };
    let Ok(win_verify_trust) = (unsafe { wintrust.get::<WinVerifyTrustFn>(b"WinVerifyTrust\0") })
    else {
        return HandySignature::Invalid;
    };

    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: ptr::null(),
        hFile: handle,
        pgKnownSubject: ptr::null(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        pPolicyCallbackData: ptr::null_mut(),
        pSIPClientData: ptr::null_mut(),
        dwUIChoice: 2, // WTD_UI_NONE
        fdwRevocationChecks: 0, // WTD_REVOKE_NONE: offline install support
        dwUnionChoice: 1, // WTD_CHOICE_FILE
        pFile: &mut file_info,
        dwStateAction: 1, // WTD_STATEACTION_VERIFY
        hWVTStateData: ptr::null_mut(),
        pwszURLReference: ptr::null(),
        dwProvFlags: 0,
        dwUIContext: 1, // WTD_UICONTEXT_EXECUTE
        pSignatureSettings: ptr::null_mut(),
    };
    let hr = unsafe { win_verify_trust(ptr::null_mut(), &mut action, &mut data) };
    if !data.hWVTStateData.is_null() {
        data.dwStateAction = 2; // WTD_STATEACTION_CLOSE
        let _ = unsafe { win_verify_trust(ptr::null_mut(), &mut action, &mut data) };
    }
    classify_wintrust_result(hr)
}

/// Runs the downloaded installer via `ShellExecuteExW` and waits for exit unless `cancel` is set.
pub fn run_installer_blocking(installer_path: &Path, cancel: &AtomicBool) -> bool {
    if cancel.load(Ordering::Relaxed) {
        return false;
    }
    let verb = to_wide("open");
    let file = to_wide(&installer_path.to_string_lossy());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        return false;
    }
    if !info.hProcess.is_null() {
        let _proc = HandleGuard(info.hProcess);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            let wait = unsafe { WaitForSingleObject(info.hProcess, 200) };
            if wait == WAIT_OBJECT_0 {
                break;
            }
        }
    }
    !cancel.load(Ordering::Relaxed)
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn verify_installer_accepts_unsigned_matching_file_and_rejects_mismatch() {
        let exe = std::env::current_exe().expect("test binary path");
        let tmp = std::env::temp_dir().join(format!(
            "holm-handy-verify-{}-{}.dll",
            std::process::id(),
            line!()
        ));
        fs::copy(&exe, &tmp).expect("copy test binary");
        let payload = fs::read(&tmp).expect("read temp copy");
        let digest = Sha256::digest(&payload);
        let good: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let wrong = "0".repeat(64);

        assert_eq!(verify_authenticode(&tmp), HandySignature::Unsigned);
        assert!(verify_installer_file(&tmp, &good).is_ok());
        assert!(verify_installer_file(&tmp, &wrong).is_err());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn download_refuses_missing_digest_before_http_request() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("tokio runtime");
        holm_core::ensure_rustls_provider();
        let client = reqwest::Client::new();
        let cancel = AtomicBool::new(false);
        let err = rt
            .block_on(download_installer_async(
                &client,
                "https://github.com/cjpais/Handy/releases/download/v1.2.3/Handy_1.2.3_x64-setup.exe",
                None,
                &cancel,
            ))
            .expect_err("missing digest must fail immediately");
        assert!(err.contains("SHA-256"));
    }

    #[test]
    fn install_path_is_verified_against_the_detected_installation() {
        let dir = std::env::temp_dir().join(format!("holm-handy-path-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let handy = dir.join("handy.exe");
        let other = dir.join("other.exe");
        fs::write(&handy, b"MZ").unwrap();
        fs::write(&other, b"MZ").unwrap();
        let (handy, other) = (handy.to_string_lossy(), other.to_string_lossy());

        assert!(is_verified_install_path(Some(&handy), Some(&handy)));
        assert!(is_verified_install_path(Some(&handy.to_uppercase()), Some(&handy)));
        assert!(!is_verified_install_path(Some(&other), Some(&handy)));
        assert!(!is_verified_install_path(Some(&handy), None));
        assert!(!is_verified_install_path(None, Some(&handy)));
        assert!(!is_verified_install_path(Some(" "), Some(" ")));
        let missing = dir.join("missing.exe");
        let missing = missing.to_string_lossy();
        assert!(!is_verified_install_path(Some(&missing), Some(&missing)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_get_blocks_untrusted_redirects() {
        use std::net::TcpListener;

        // A loopback server stands in for GitHub and sends everyone to another host.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let server = std::thread::spawn(move || {
            let mut answered = 0;
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept() else { break };
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/Handy_x64-setup.exe\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                answered += 1;
            }
            answered
        });

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        holm_core::ensure_rustls_provider();
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let origin = url::Url::parse(&base).unwrap().origin();
        for api in [true, false] {
            let err = rt
                .block_on(github_get(
                    &client,
                    &format!("{base}/latest"),
                    api,
                    Duration::from_secs(10),
                    |uri| SecurityGuards::is_allowed_github_uri(uri) || uri.origin() == origin,
                ))
                .expect_err("the redirect must be refused");
            assert!(err.contains("Blocked redirect"), "{err}");
        }
        assert_eq!(server.join().unwrap(), 2);

        // Outside tests only GitHub's addresses are asked at all.
        let err = rt
            .block_on(github_get(
                &client,
                "http://127.0.0.1:9/latest",
                true,
                Duration::from_secs(10),
                SecurityGuards::is_allowed_github_uri,
            ))
            .expect_err("a non-GitHub address must be refused");
        assert!(err.contains("non-GitHub"), "{err}");
    }
}

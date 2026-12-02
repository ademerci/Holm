//! Handy offline dictation install discovery, settings check, process launch, and verified
//! GitHub release installer download (`HandyBridge.cs`).

use std::fs::{self, File};
use std::io::Write;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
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
    LATEST_RELEASE_URL, MAX_INSTALLER_BYTES, MAX_METADATA_BYTES, is_trusted_download,
    is_valid_sha256, overlay_style, parse_install_location, pick_digest, pick_installer,
};
use crate::win32::native::{from_wide_nul, to_wide};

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
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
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
        {
            return Some(path);
        }
    }

    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let fallback = PathBuf::from(local).join("Handy").join("handy.exe");
        if fallback.is_file() {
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
    let _ = Command::new(program)
        .arg("--start-hidden")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn build_http_client() -> Result<reqwest::Client, String> {
    holm_core::ensure_rustls_provider();
    reqwest::Client::builder()
        .user_agent("Holm/1.0")
        .build()
        .map_err(|e| e.to_string())
}

pub async fn find_installer_url_async(
    http: &reqwest::Client,
) -> Result<Option<(String, Option<String>)>, String> {
    let mut response = http
        .get(LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;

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
    Ok(pick_installer(&json).map(|url| {
        let digest = pick_digest(&json, &url);
        (url, digest)
    }))
}

pub async fn download_installer_async(
    http: &reqwest::Client,
    url: &str,
    sha256: Option<&str>,
    cancel: &AtomicBool,
) -> Result<(PathBuf, PathBuf), String> {
    static SEQ: AtomicU64 = AtomicU64::new(1);

    if !is_trusted_download(url) {
        return Err("That is not a Handy release download.".to_string());
    }
    let Some(expected_raw) = sha256 else {
        return Err("The Handy release is missing a SHA-256 digest.".to_string());
    };
    if !is_valid_sha256(expected_raw) {
        return Err("The Handy release has an invalid SHA-256 digest.".to_string());
    }
    let expected = expected_raw.to_ascii_lowercase();

    let folder = std::env::temp_dir()
        .join("Holm")
        .join("handy")
        .join(format!(
            "{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("Handy-x64-setup.exe");

    let download_res: Result<(), String> = async {
        let mut response = http
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(Duration::from_secs(15 * 60))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?;

        if let Some(len) = response.content_length()
            && len > MAX_INSTALLER_BYTES
        {
            return Err("The Handy installer is too large.".to_string());
        }

        let mut file = File::create(&path).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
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
            hasher.update(&chunk);
        }

        if total == 0 {
            return Err("The Handy installer download was empty.".to_string());
        }
        file.flush().map_err(|e| e.to_string())?;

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
        Ok(())
    }
    .await;

    if let Err(err) = download_res {
        let _ = fs::remove_dir_all(&folder);
        return Err(err);
    }

    Ok((folder, path))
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

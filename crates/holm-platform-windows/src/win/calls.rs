//! Thin wrappers over the Windows calls; each returns raw values or `None`, never panics.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use holm_platform::{KnownFolder, PathState};
use windows::Win32::Foundation::{GetLastError, HLOCAL, LocalFree, POINT};
use windows::Win32::Media::Audio::{
    PlaySoundW, SND_ASYNC, SND_FILENAME, SND_FLAGS, SND_MEMORY, SND_NODEFAULT,
};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::System::SystemInformation::{
    ComputerNameNetBIOS, GetComputerNameExW, GetWindowsDirectoryW,
};
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_Screenshots, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHGetKnownFolderPath, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, MB_ICONASTERISK, MB_ICONEXCLAMATION, SW_SHOWNORMAL,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::pure::power::RawPower;
use crate::pure::shell::PathFacts;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub fn last_error() -> i64 {
    unsafe { GetLastError().0 as i64 }
}

pub fn power_status() -> Option<RawPower> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    Some(RawPower {
        ac_line_status: s.ACLineStatus,
        battery_flag: s.BatteryFlag,
        battery_life_percent: s.BatteryLifePercent,
    })
}

/// Free and total bytes of the drive that holds `folder`.
pub fn disk_space(folder: &Path) -> Option<(u64, u64)> {
    let p = wide_path(folder);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(p.as_ptr()), Some(&mut free), Some(&mut total), None) }
        .ok()?;
    Some((free, total))
}

fn root_of(p: &Path) -> Option<PathBuf> {
    p.ancestors()
        .last()
        .map(Path::to_path_buf)
        .filter(|r| !r.as_os_str().is_empty())
}

/// `Present`, `Missing` only if the root answers, `Unreachable` if the root cannot be opened within 3 s (*proposal*).
pub fn path_state(p: &Path) -> PathState {
    let Some(root) = root_of(p) else {
        return PathState::Missing;
    };
    let p = p.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    // A plain helper thread: it owns nothing and may never end (C.23); a panic counts as unreachable.
    std::thread::spawn(move || {
        let state = if std::fs::metadata(&root).is_err() {
            PathState::Unreachable
        } else {
            match std::fs::symlink_metadata(&p) {
                Ok(m) => PathState::Present { folder: m.is_dir() },
                Err(_) => PathState::Missing,
            }
        };
        let _ = tx.send(state);
    });
    rx.recv_timeout(Duration::from_secs(3))
        .unwrap_or(PathState::Unreachable)
}

/// The facts the S11 check needs, without following links.
pub fn path_facts(path: &str) -> PathFacts {
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return PathFacts::default();
    };
    let link = m.file_type().is_symlink() || {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    };
    let head = (!link && m.is_file()).then(|| {
        use std::io::Read;
        let mut buf = Vec::with_capacity(256);
        std::fs::File::open(path)
            .ok()?
            .take(256)
            .read_to_end(&mut buf)
            .ok()?;
        Some(buf)
    });
    PathFacts {
        exists: true,
        link,
        folder: m.is_dir(),
        head: head.flatten(),
    }
}

pub fn shell_open(target: &str) -> bool {
    let file = wide(target);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.is_ok()
}

/// `%WINDIR%\explorer.exe` from `GetWindowsDirectoryW`, never searched.
pub fn explorer(args: &str) -> bool {
    let mut buf = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return false;
    }
    let exe = PathBuf::from(String::from_utf16_lossy(&buf[..n])).join("explorer.exe");
    use std::os::windows::process::CommandExt;
    std::process::Command::new(exe)
        .raw_arg(args)
        .spawn()
        .is_ok()
}

fn play(sound: PCWSTR, flags: SND_FLAGS) -> bool {
    unsafe { PlaySoundW(sound, None, flags | SND_ASYNC | SND_NODEFAULT) }.as_bool()
}

pub fn play_alarm() {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let file = wide(&format!("{windir}\\Media\\Alarm01.wav"));
    if !play(PCWSTR(file.as_ptr()), SND_FILENAME) {
        let _ = unsafe { MessageBeep(MB_ICONEXCLAMATION) };
    }
}

pub fn play_memory(wav: Option<&'static [u8]>) {
    let ok = wav.is_some_and(|w| play(PCWSTR(w.as_ptr().cast()), SND_MEMORY));
    if !ok {
        let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
    }
}

pub fn stop_sound() {
    let _ = play(PCWSTR::null(), SND_FLAGS(0));
}

fn hkcu_value(
    key: &str,
    name: &str,
    flags: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
) -> Option<Vec<u8>> {
    let (k, n) = (wide(key), wide(name));
    let mut size = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            PCWSTR(n.as_ptr()),
            flags,
            None,
            None,
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let mut buf = vec![0u8; size as usize];
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            PCWSTR(n.as_ptr()),
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    buf.truncate(size as usize);
    Some(buf)
}

pub fn reg_get_string(key: &str, name: &str) -> Option<String> {
    let b = hkcu_value(key, name, RRF_RT_REG_SZ)?;
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

pub fn reg_get_binary(key: &str, name: &str) -> Option<Vec<u8>> {
    hkcu_value(key, name, RRF_RT_REG_BINARY)
}

pub fn reg_set_string(key: &str, name: &str, value: &str) -> bool {
    let (k, n, v) = (wide(key), wide(name), wide(value));
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            PCWSTR(n.as_ptr()),
            REG_SZ.0,
            Some(v.as_ptr().cast()),
            (v.len() * 2) as u32,
        )
    }
    .is_ok()
}

/// Removing a value that is not there counts as done.
pub fn reg_delete(key: &str, name: &str) -> bool {
    let (k, n) = (wide(key), wide(name));
    let r =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())) };
    r.is_ok() || r.0 == 2 // ERROR_FILE_NOT_FOUND
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr() as *mut u8,
    }
}

/// Takes the bytes out of a blob Windows allocated, wiping it before `LocalFree` when it held a plain secret.
fn take(out: CRYPT_INTEGER_BLOB, wipe: bool) -> Vec<u8> {
    let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    if wipe {
        for i in 0..out.cbData as usize {
            unsafe { std::ptr::write_volatile(out.pbData.add(i), 0) };
        }
    }
    unsafe {
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut c_void)));
    }
    v
}

pub fn protect(plain: &[u8], purpose: &[u8]) -> Option<Vec<u8>> {
    let (input, entropy) = (blob(plain), blob(purpose));
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .ok()?;
    Some(take(out, false))
}

pub fn unprotect(sealed: &[u8], purpose: Option<&[u8]>) -> Option<Vec<u8>> {
    let input = blob(sealed);
    let entropy = purpose.map(blob);
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            entropy.as_ref().map(|e| e as *const _),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .ok()?;
    Some(take(out, true))
}

pub fn display_name() -> Option<String> {
    let mut buf = [0u16; 512];
    let mut n = buf.len() as u32;
    (unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(buf.as_mut_ptr())), &mut n) } != 0)
        .then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

pub fn logon_name() -> Option<String> {
    let mut buf = [0u16; 257];
    let mut n = buf.len() as u32;
    unsafe { GetUserNameW(Some(PWSTR(buf.as_mut_ptr())), &mut n) }.ok()?;
    Some(String::from_utf16_lossy(
        &buf[..(n as usize).saturating_sub(1)],
    ))
}

pub fn computer_name() -> Option<String> {
    let mut buf = [0u16; 64];
    let mut n = buf.len() as u32;
    unsafe { GetComputerNameExW(ComputerNameNetBIOS, Some(PWSTR(buf.as_mut_ptr())), &mut n) }
        .ok()?;
    Some(String::from_utf16_lossy(&buf[..n as usize]))
}

pub fn known_folder(which: KnownFolder) -> Option<PathBuf> {
    let id = match which {
        KnownFolder::Downloads => &FOLDERID_Downloads,
        KnownFolder::Screenshots => &FOLDERID_Screenshots,
    };
    let found = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }
        .ok()
        .map(|p| {
            let s = unsafe { p.to_string() }.ok();
            unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
            s
        });
    match (found.flatten(), which) {
        (Some(s), _) => Some(PathBuf::from(s)),
        (None, KnownFolder::Downloads) => {
            std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Downloads"))
        }
        (None, KnownFolder::Screenshots) => None,
    }
}

pub fn pointer_x() -> Option<i32> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| p.x)
}

pub fn logical_drives() -> u32 {
    unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() }
}

/// A removable drive with a readable volume (C.16), or `None`.
pub fn drive(root: &str, at_start: bool) -> Option<holm_platform::Drive> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW};
    const DRIVE_REMOVABLE: u32 = 2;
    let r = wide(root);
    if unsafe { GetDriveTypeW(PCWSTR(r.as_ptr())) } != DRIVE_REMOVABLE {
        return None;
    }
    let mut name = [0u16; 261];
    unsafe { GetVolumeInformationW(PCWSTR(r.as_ptr()), Some(&mut name), None, None, None, None) }
        .ok()?;
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let (free, total) = disk_space(Path::new(root)).unwrap_or((0, 0));
    Some(holm_platform::Drive {
        id: root.to_string(),
        label: crate::pure::clip::label(&String::from_utf16_lossy(&name[..end])),
        free,
        total,
        at_start,
    })
}

/// Program name of a process id; `None` if it cannot be read.
pub fn process_name(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.then(|| crate::pure::front::program_name(&String::from_utf16_lossy(&buf[..n as usize])))
}

/// The program that owns the clipboard (C.12).
pub fn clipboard_owner() -> Option<String> {
    use windows::Win32::System::DataExchange::GetClipboardOwner;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let w = unsafe { GetClipboardOwner() }.ok()?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
    (pid != 0).then(|| process_name(pid)).flatten()
}

/// A `REG_QWORD` under `HKCU`.
pub fn reg_get_qword(key: &str, name: &str) -> Option<u64> {
    use windows::Win32::System::Registry::RRF_RT_REG_QWORD;
    let b = hkcu_value(key, name, RRF_RT_REG_QWORD)?;
    Some(u64::from_le_bytes(b.get(..8)?.try_into().ok()?))
}

/// The names of the subkeys of a key under `HKCU`; empty if it cannot be opened.
pub fn reg_subkeys(key: &str) -> Vec<String> {
    use windows::Win32::System::Registry::{
        HKEY, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    };
    let k = wide(key);
    let mut h = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(k.as_ptr()),
            None,
            KEY_READ,
            &mut h,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 512];
        let mut n = name.len() as u32;
        if unsafe {
            RegEnumKeyExW(
                h,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut n,
                None,
                None,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }
        out.push(String::from_utf16_lossy(&name[..n as usize]));
    }
    unsafe {
        let _ = RegCloseKey(h);
    }
    out
}

/// Every running process: id and file name (`chrome.exe`).
pub fn processes() -> Vec<(u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let mut e = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut out = Vec::new();
    let mut ok = unsafe { Process32FirstW(snap, &mut e) }.is_ok();
    while ok {
        let end = e
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(e.szExeFile.len());
        out.push((
            e.th32ProcessID,
            String::from_utf16_lossy(&e.szExeFile[..end]),
        ));
        ok = unsafe { Process32NextW(snap, &mut e) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    out
}

/// Whether a process with this program name (without `.exe`, any case) runs.
pub fn runs(program: &str) -> bool {
    processes()
        .iter()
        .any(|(_, f)| crate::pure::front::program_name(f).eq_ignore_ascii_case(program))
}

/// Full path and creation time (Windows file time) of a process.
pub fn process_path_and_start(pid: u32) -> Option<(String, u64)> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let path = unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n)
    }
    .ok()
    .map(|_| String::from_utf16_lossy(&buf[..n as usize]));
    let (mut c, mut x, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let times = unsafe { GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u) }.is_ok();
    unsafe {
        let _ = CloseHandle(h);
    }
    Some((
        path?,
        times
            .then_some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
            .filter(|&t| t > 0)?,
    ))
}

/// The current wall time as a Windows file time.
pub fn now_filetime() -> u64 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    (ms + 11_644_473_600_000) * 10_000
}

/// The `FileDescription` of a program file, first language of its version block.
pub fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let p = wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(p.as_ptr()), None) };
    if size == 0 {
        return None;
    }
    let mut block = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(PCWSTR(p.as_ptr()), None, size, block.as_mut_ptr().cast()) }
        .ok()?;
    let query = |sub: &str| -> Option<(*mut c_void, u32)> {
        let s = wide(sub);
        let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
        unsafe {
            VerQueryValueW(
                block.as_ptr().cast(),
                PCWSTR(s.as_ptr()),
                &mut ptr,
                &mut len,
            )
        }
        .as_bool()
        .then_some((ptr, len))
    };
    let (t, tl) = query(r"\VarFileInfo\Translation")?;
    if tl < 4 {
        return None;
    }
    let lang = unsafe { std::slice::from_raw_parts(t as *const u16, 2) };
    let (d, dl) = query(&format!(
        r"\StringFileInfo\{:04x}{:04x}\FileDescription",
        lang[0], lang[1]
    ))?;
    let text = unsafe { std::slice::from_raw_parts(d as *const u16, dl as usize) };
    let s = String::from_utf16_lossy(text)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!s.is_empty()).then_some(s)
}

//! Proxy, locale and clock (C.28): plain functions.

use holm_base::msg::{Mono, Wall};
use windows::Win32::Foundation::{FILETIME, GlobalFree, HGLOBAL, SYSTEMTIME};
use windows::Win32::Globalization::{
    GetLocaleInfoEx, GetUserDefaultLocaleName, GetUserPreferredUILanguages, LOCALE_SDECIMAL,
    MUI_LANGUAGE_NAME,
};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows::Win32::System::WindowsProgramming::QueryInterruptTime;
use windows::core::{PCWSTR, PWSTR};

use crate::pure::proxy::{ProxyAnswer, fixed, fixed_entries};

/// Takes a string WinHTTP allocated, freeing it with `GlobalFree`.
fn take(p: PWSTR) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { p.to_string() }.ok();
    let _ = unsafe { GlobalFree(Some(HGLOBAL(p.0 as _))) };
    s.filter(|s| !s.is_empty())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The automatic answer: auto detect by DHCP and DNS, or the script. `None` if it fails.
fn automatic(url: &str, detect: bool, script: Option<&str>) -> Option<ProxyAnswer> {
    unsafe {
        let session = WinHttpOpen(
            PCWSTR::null(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        let script_w = script.map(wide);
        let mut opts = WINHTTP_AUTOPROXY_OPTIONS::default();
        if detect {
            opts.dwFlags |= WINHTTP_AUTOPROXY_AUTO_DETECT;
            opts.dwAutoDetectFlags = WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
        }
        if let Some(s) = &script_w {
            opts.dwFlags |= WINHTTP_AUTOPROXY_CONFIG_URL;
            opts.lpszAutoConfigUrl = PCWSTR(s.as_ptr());
        }
        let u = wide(url);
        let mut info = WINHTTP_PROXY_INFO::default();
        let ok = WinHttpGetProxyForUrl(session, PCWSTR(u.as_ptr()), &mut opts, &mut info).is_ok();
        let _ = WinHttpCloseHandle(session);
        let proxy = take(info.lpszProxy);
        let _ = take(info.lpszProxyBypass);
        if !ok {
            return None;
        }
        Some(match proxy.map(|p| fixed_entries(&p)) {
            Some(e) if !e.is_empty() && info.dwAccessType == WINHTTP_ACCESS_TYPE_NAMED_PROXY => {
                ProxyAnswer::Via(e)
            }
            _ => ProxyAnswer::Direct,
        })
    }
}

/// `lookup(url)` of C.28; blocking. Windows gives no user or password.
pub fn lookup(url: &str) -> ProxyAnswer {
    let mut cfg = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut cfg) }.is_err() {
        return ProxyAnswer::Direct;
    }
    let script = take(cfg.lpszAutoConfigUrl);
    let proxy = take(cfg.lpszProxy);
    let bypass = take(cfg.lpszProxyBypass);
    let detect = cfg.fAutoDetect.as_bool();
    if (detect || script.is_some())
        && let Some(a) = automatic(url, detect, script.as_deref())
    {
        return a;
    }
    fixed(proxy.as_deref(), bypass.as_deref(), url)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locale {
    /// The interface language, e.g. `de-CH`.
    pub language: String,
    /// The format locale.
    pub format: String,
    pub decimal: String,
}

pub fn locale() -> Locale {
    unsafe {
        let (mut n, mut len) = (0u32, 0u32);
        let mut language = String::new();
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, None, &mut len).is_ok() {
            let mut buf = vec![0u16; len as usize];
            if GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut n,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
            .is_ok()
            {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                language = String::from_utf16_lossy(&buf[..end]);
            }
        }
        let mut name = [0u16; 85];
        let l = GetUserDefaultLocaleName(&mut name).max(1) as usize - 1;
        let format = String::from_utf16_lossy(&name[..l]);
        let mut dec = [0u16; 8];
        let d = GetLocaleInfoEx(PCWSTR(name.as_ptr()), LOCALE_SDECIMAL, Some(&mut dec)).max(1)
            as usize
            - 1;
        Locale {
            language,
            format,
            decimal: String::from_utf16_lossy(&dec[..d]),
        }
    }
}

fn to_ft(ms: i64) -> FILETIME {
    let t = (ms * 10_000 + 116_444_736_000_000_000) as u64;
    FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    }
}

fn from_ft(f: FILETIME) -> i64 {
    ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as i64
}

/// The UTC offset at that moment in minutes, from the system's current zone rules.
pub fn offset_at(wall: Wall) -> i32 {
    unsafe {
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let mut back = FILETIME::default();
        if FileTimeToSystemTime(&to_ft(wall.0), &mut utc).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err()
            || SystemTimeToFileTime(&local, &mut back).is_err()
        {
            return 0;
        }
        ((from_ft(back) - from_ft(to_ft(wall.0))) / 600_000_000) as i32
    }
}

/// Interrupt time including suspend, in milliseconds since the system started.
pub fn mono_now() -> Mono {
    Mono(unsafe { QueryInterruptTime() } / 10_000)
}

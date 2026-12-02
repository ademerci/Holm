#![cfg(target_os = "windows")]

//! Non-blocking alarm and WAV playback via `PlaySoundW` with `MessageBeep` fallback
//! (`WindowsSoundPlatform.cs`).

use std::path::PathBuf;
use std::ptr;
use std::sync::Mutex;

use holm_platform::SoundPlatform;
use windows_sys::Win32::Media::Audio::{
    PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONEXCLAMATION};

use crate::win32::native::to_wide;

/// `PlaySoundW` with `SND_MEMORY | SND_ASYNC` reads the WAV buffer asynchronously while playing;
/// keep the active buffer pinned at a stable heap address until the next playback stops it.
static PLAYING: Mutex<Option<Vec<u8>>> = Mutex::new(None);

fn windows_dir() -> PathBuf {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
    if len > 0 && (len as usize) < buf.len() {
        return PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
    }
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

#[derive(Debug, Default)]
pub struct WindowsSoundPlatform;

impl WindowsSoundPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl SoundPlatform for WindowsSoundPlatform {
    fn play_alarm(&self) {
        let wav = windows_dir().join("Media").join("Alarm01.wav");
        if wav.is_file() {
            let wide = to_wide(&wav.to_string_lossy());
            let ok = unsafe {
                PlaySoundW(
                    wide.as_ptr(),
                    ptr::null_mut(),
                    SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
                )
            };
            if ok != 0 {
                return;
            }
        }
        unsafe {
            MessageBeep(MB_ICONEXCLAMATION);
        }
    }

    fn play_wav(&self, wav: &[u8]) {
        let played = {
            let mut guard = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                PlaySoundW(ptr::null(), ptr::null_mut(), 0);
            }
            *guard = None;
            if wav.is_empty() {
                false
            } else {
                let owned = wav.to_vec();
                let ptr = owned.as_ptr().cast::<u16>();
                *guard = Some(owned);
                unsafe {
                    PlaySoundW(
                        ptr,
                        ptr::null_mut(),
                        SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
                    ) != 0
                }
            }
        };
        if !played {
            unsafe {
                MessageBeep(MB_ICONASTERISK);
            }
        }
    }
}

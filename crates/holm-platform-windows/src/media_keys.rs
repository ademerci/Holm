#![cfg(target_os = "windows")]

//! Hardware volume and media key interception backed by `WH_KEYBOARD_LL` on `"holm-win32-msg"`
//! (`WindowsMediaKeysPlatform.cs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use holm_platform::{MediaKey, MediaKeysPlatform};

use crate::win32::msg_loop::{start_media_keys, stop_media_keys};

#[derive(Default)]
pub struct WindowsMediaKeysPlatform {
    running: AtomicBool,
}

impl WindowsMediaKeysPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl MediaKeysPlatform for WindowsMediaKeysPlatform {
    fn is_supported(&self) -> bool {
        true
    }

    fn start(
        &self,
        takes: Arc<dyn Fn(MediaKey) -> bool + Send + Sync>,
        press: Arc<dyn Fn(MediaKey) + Send + Sync>,
    ) -> bool {
        let ok = start_media_keys(takes, press);
        self.running.store(ok, Ordering::SeqCst);
        ok
    }

    fn stop(&self) {
        if self.running.swap(false, Ordering::SeqCst) {
            stop_media_keys();
        }
    }
}

impl Drop for WindowsMediaKeysPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

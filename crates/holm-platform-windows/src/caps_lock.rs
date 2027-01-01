#![cfg(target_os = "windows")]

//! Caps Lock state change listener backed by `WH_KEYBOARD_LL` on `"holm-win32-msg"`
//! (`WindowsCapsLockPlatform.cs`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use holm_platform::{CapsLockPlatform, EventHub, Subscription};

use crate::win32::msg_loop::{start_caps_lock, stop_caps_lock};

#[derive(Default)]
pub struct WindowsCapsLockPlatform {
    hub: EventHub<bool>,
    running: AtomicBool,
}

impl WindowsCapsLockPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CapsLockPlatform for WindowsCapsLockPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |on: &bool| cb(*on)))
    }

    fn start(&self) {
        if !self.running.swap(true, Ordering::SeqCst) {
            let hub = self.hub.clone();
            start_caps_lock(Arc::new(move |on| hub.emit(&on)));
        }
    }

    fn stop(&self) {
        if self.running.swap(false, Ordering::SeqCst) {
            stop_caps_lock();
        }
    }
}

impl Drop for WindowsCapsLockPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

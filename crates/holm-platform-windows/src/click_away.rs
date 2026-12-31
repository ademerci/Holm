#![cfg(target_os = "windows")]

//! Click-away detection using a 35 ms poll while the notch is open (`WindowsClickAwayPlatform.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use holm_platform::{ClickAwayPlatform, EventHub, Subscription};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetWindowThreadProcessId, WindowFromPoint,
};

use crate::win32::native::mouse_button_down;

struct WatchHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct WindowsClickAwayPlatform {
    hub: EventHub<()>,
    watch: Mutex<Option<WatchHandle>>,
}

impl WindowsClickAwayPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

fn is_holm_under_pointer() -> bool {
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return true; // can't tell: leave things as they are
    }
    let window = unsafe { WindowFromPoint(pt) };
    if window.is_null() {
        return false;
    }
    let mut top = unsafe { GetAncestor(window, GA_ROOT) };
    if top.is_null() {
        top = window;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(top, &mut pid) };
    tid != 0 && pid == unsafe { GetCurrentProcessId() }
}

impl ClickAwayPlatform for WindowsClickAwayPlatform {
    fn subscribe_clicked_elsewhere(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |()| cb()))
    }

    fn watch(&self, on: bool) {
        if on {
            let mut guard = self.watch.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_some() {
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let stop_flag = Arc::clone(&stop);
            let hub = self.hub.clone();
            let mut button_was_down = mouse_button_down();
            let handle = std::thread::Builder::new()
                .name("holm-click-away".to_string())
                .spawn(move || {
                    while !stop_flag.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(35));
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        let down = mouse_button_down();
                        let pressed = down && !button_was_down;
                        button_was_down = down;
                        if pressed && !is_holm_under_pointer() {
                            hub.emit(&());
                        }
                    }
                })
                .ok();
            *guard = handle.map(|thread| WatchHandle {
                stop,
                thread: Some(thread),
            });
        } else {
            let taken = self.watch.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(mut handle) = taken {
                handle.stop.store(true, Ordering::Relaxed);
                // Not joined: the watcher sleeps up to 35 ms, and this runs on the UI thread
                // just as the notch starts to close. It ends by itself at its next wake.
                drop(handle.thread.take());
            }
        }
    }
}

impl Drop for WindowsClickAwayPlatform {
    fn drop(&mut self) {
        self.watch(false);
    }
}

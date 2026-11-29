//! Global `Ctrl+H` hotkey listener via pure-Rust `x11rb` `grab_key` across all 4 Lock/NumLock masks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{EventHub, HotKeyPlatform, Subscription};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask, Window as XWindow};
use x11rb::rust_connection::RustConnection;

use crate::x11;

const XK_H: u32 = 0x0068;

struct HotKeyState {
    conn: Arc<RustConnection>,
    root: XWindow,
    keycode: u8,
    thread_started: bool,
}

pub struct LinuxHotKeyPlatform {
    pressed: EventHub<()>,
    grabbed: Arc<AtomicBool>,
    state: Mutex<Option<HotKeyState>>,
}

impl Default for LinuxHotKeyPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxHotKeyPlatform {
    pub fn new() -> Self {
        Self {
            pressed: EventHub::new(),
            grabbed: Arc::new(AtomicBool::new(false)),
            state: Mutex::new(None),
        }
    }

    fn lock_masks() -> [ModMask; 4] {
        [
            ModMask::from(0u16),
            ModMask::LOCK,
            ModMask::M2,
            ModMask::LOCK | ModMask::M2,
        ]
    }
}

impl HotKeyPlatform for LinuxHotKeyPlatform {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.pressed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) -> bool {
        if self.grabbed.load(Ordering::SeqCst) {
            return true;
        }

        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let Some((conn, screen_idx)) = x11::try_connect() else {
                return false;
            };
            let Some(root) = conn.setup().roots.get(screen_idx).map(|s| s.root) else {
                return false;
            };
            let Some(keycode) = x11::find_keycode(&conn, XK_H) else {
                return false;
            };

            *guard = Some(HotKeyState {
                conn: Arc::new(conn),
                root,
                keycode,
                thread_started: false,
            });
        }

        let Some(ref mut st) = *guard else {
            return false;
        };

        if !st.thread_started {
            st.thread_started = true;
            let conn_bg = Arc::clone(&st.conn);
            let grabbed_bg = Arc::clone(&self.grabbed);
            let pressed_bg = self.pressed.clone();
            let _ = std::thread::Builder::new()
                .name("Holm hot key".to_string())
                .spawn(move || {
                    while let Ok(ev) = conn_bg.wait_for_event() {
                        if matches!(ev, Event::KeyPress(_)) && grabbed_bg.load(Ordering::SeqCst) {
                            pressed_bg.emit(&());
                        }
                    }
                });
        }

        let mut any_ok = false;
        for locks in Self::lock_masks() {
            if let Ok(cookie) = st.conn.grab_key(
                false,
                st.root,
                ModMask::CONTROL | locks,
                st.keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            ) && cookie.check().is_ok()
            {
                any_ok = true;
            }
        }
        if !any_ok {
            return false;
        }
        let _ = st.conn.flush();
        self.grabbed.store(true, Ordering::SeqCst);
        true
    }

    fn stop(&self) {
        if !self.grabbed.swap(false, Ordering::SeqCst) {
            return;
        }
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref st) = *guard {
            for locks in Self::lock_masks() {
                let _ = st
                    .conn
                    .ungrab_key(st.keycode, st.root, ModMask::CONTROL | locks);
            }
            let _ = st.conn.flush();
        }
    }
}

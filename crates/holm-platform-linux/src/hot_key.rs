//! Global hotkey listener via pure-Rust `x11rb` `grab_key` across all 4 Lock/NumLock masks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{EventHub, HotKeyCombo, HotKeyPlatform, Subscription};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask, Window as XWindow};
use x11rb::rust_connection::RustConnection;

use crate::x11;

struct HotKeyState {
    conn: Arc<RustConnection>,
    root: XWindow,
    keycode: u8,
    modifiers: u16,
    combo: Option<HotKeyCombo>,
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

    fn ungrab_locked(&self, st: &mut HotKeyState) {
        if !self.grabbed.load(Ordering::SeqCst) {
            return;
        }
        let base = ModMask::from(st.modifiers);
        for locks in Self::lock_masks() {
            let _ = st.conn.ungrab_key(st.keycode, st.root, base | locks);
        }
        let _ = st.conn.flush();
        self.grabbed.store(false, Ordering::SeqCst);
        st.combo = None;
    }
}

impl HotKeyPlatform for LinuxHotKeyPlatform {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.pressed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) -> bool {
        self.start_with(None)
    }

    fn start_with(&self, combo: Option<&HotKeyCombo>) -> bool {
        let chosen = match combo {
            Some(c) if c.is_valid() => c.clone(),
            _ => HotKeyCombo::default_combo(),
        };

        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let Some((conn, screen_idx)) = x11::try_connect() else {
                return false;
            };
            let Some(root) = conn.setup().roots.get(screen_idx).map(|s| s.root) else {
                return false;
            };

            *guard = Some(HotKeyState {
                conn: Arc::new(conn),
                root,
                keycode: 0,
                modifiers: 0,
                combo: None,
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

        if self.grabbed.load(Ordering::SeqCst) {
            if st.combo.as_ref() == Some(&chosen) {
                return true;
            }
            self.ungrab_locked(st);
        }

        let Some(keycode) = x11::find_keycode(&st.conn, chosen.x11_keysym()) else {
            return false;
        };
        if keycode == 0 {
            return false;
        }
        let modifiers = chosen.x11_modifiers() as u16;
        let base = ModMask::from(modifiers);

        let mut all_ok = true;
        for locks in Self::lock_masks() {
            if let Ok(cookie) = st.conn.grab_key(
                false,
                st.root,
                base | locks,
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            ) {
                if cookie.check().is_err() {
                    all_ok = false;
                }
            } else {
                all_ok = false;
            }
        }
        if !all_ok {
            for locks in Self::lock_masks() {
                let _ = st.conn.ungrab_key(keycode, st.root, base | locks);
            }
            let _ = st.conn.flush();
            return false;
        }

        let _ = st.conn.flush();
        st.keycode = keycode;
        st.modifiers = modifiers;
        st.combo = Some(chosen);
        self.grabbed.store(true, Ordering::SeqCst);
        true
    }

    fn stop(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut st) = *guard {
            self.ungrab_locked(st);
        }
    }
}

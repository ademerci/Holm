//! Caps Lock indicator listener via pure-Rust `x11rb::protocol::xkb`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{CapsLockPlatform, EventHub, Subscription};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{self, EventType, ID, MapPart, SelectEventsAux};
use x11rb::rust_connection::RustConnection;

use crate::x11;

struct CapsInner {
    started: bool,
    last: bool,
}

pub struct LinuxCapsLockPlatform {
    changed: EventHub<bool>,
    running: Arc<AtomicBool>,
    inner: Mutex<CapsInner>,
}

impl Default for LinuxCapsLockPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxCapsLockPlatform {
    pub fn new() -> Self {
        Self {
            changed: EventHub::new(),
            running: Arc::new(AtomicBool::new(false)),
            inner: Mutex::new(CapsInner {
                started: false,
                last: false,
            }),
        }
    }

    fn query_caps(conn: &RustConnection) -> Option<bool> {
        let reply = xkb::get_indicator_state(conn, ID::USE_CORE_KBD.into())
            .ok()?
            .reply()
            .ok()?;
        Some((reply.state & 1) != 0)
    }
}

impl CapsLockPlatform for LinuxCapsLockPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&v| cb(v)))
    }

    fn start(&self) {
        self.running.store(true, Ordering::SeqCst);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.started {
            return;
        }
        let Some((conn, _)) = x11::try_connect() else {
            self.running.store(false, Ordering::SeqCst);
            return;
        };
        let Ok(ext) = xkb::use_extension(&conn, 1, 0) else {
            return;
        };
        let Ok(ext_reply) = ext.reply() else {
            return;
        };
        if !ext_reply.supported {
            return;
        }
        let aux = SelectEventsAux::new();
        if xkb::select_events(
            &conn,
            ID::USE_CORE_KBD.into(),
            EventType::from(0u16),
            EventType::INDICATOR_STATE_NOTIFY,
            MapPart::from(0u16),
            MapPart::from(0u16),
            &aux,
        )
        .is_err()
        {
            return;
        }
        let _ = conn.flush();
        inner.last = Self::query_caps(&conn).unwrap_or(false);
        inner.started = true;

        let mut last = inner.last;
        let running = Arc::clone(&self.running);
        let changed = self.changed.clone();
        let _ = std::thread::Builder::new()
            .name("Holm Caps Lock".to_string())
            .spawn(move || {
                while let Ok(ev) = conn.wait_for_event() {
                    if !running.load(Ordering::SeqCst) {
                        continue;
                    }
                    if matches!(ev, Event::XkbIndicatorStateNotify(_))
                        && let Some(on) = Self::query_caps(&conn)
                        && on != last
                    {
                        last = on;
                        changed.emit(&on);
                    }
                }
            });
    }

    fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

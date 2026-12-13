//! Global click-away detection via pure-Rust `x11rb::protocol::xinput` (`XI_RawButtonPress`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{ClickAwayPlatform, EventHub, Subscription};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, Device, EventMask, XIEventMask};

use crate::x11;

pub struct LinuxClickAwayPlatform {
    clicked: EventHub<()>,
    watching: Arc<AtomicBool>,
    started: Mutex<bool>,
}

impl Default for LinuxClickAwayPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxClickAwayPlatform {
    pub fn new() -> Self {
        Self {
            clicked: EventHub::new(),
            watching: Arc::new(AtomicBool::new(false)),
            started: Mutex::new(false),
        }
    }
}

impl ClickAwayPlatform for LinuxClickAwayPlatform {
    fn subscribe_clicked_elsewhere(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.clicked.subscribe(Arc::new(move |&()| cb()))
    }

    fn watch(&self, on: bool) {
        self.watching.store(on, Ordering::SeqCst);
        if !on {
            return;
        }
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if *started {
            return;
        }
        let Some((conn, screen_idx)) = x11::try_connect() else {
            return;
        };
        let Some(root) = conn.setup().roots.get(screen_idx).map(|s| s.root) else {
            return;
        };
        let Ok(ver) = xinput::xi_query_version(&conn, 2, 0) else {
            return;
        };
        if ver.reply().is_err() {
            return;
        }
        let masks = [EventMask {
            deviceid: Device::ALL_MASTER.into(),
            mask: vec![XIEventMask::RAW_BUTTON_PRESS],
        }];
        if xinput::xi_select_events(&conn, root, &masks).is_err() {
            return;
        }
        if conn.flush().is_err() {
            return;
        }
        *started = true;
        let watching = Arc::clone(&self.watching);
        let clicked = self.clicked.clone();
        let _ = std::thread::Builder::new()
            .name("Holm click away".to_string())
            .spawn(move || {
                while let Ok(ev) = conn.wait_for_event() {
                    if matches!(ev, Event::XinputRawButtonPress(_))
                        && watching.load(Ordering::SeqCst)
                    {
                        clicked.emit(&());
                    }
                }
            });
    }
}

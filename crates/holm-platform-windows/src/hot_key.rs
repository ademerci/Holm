#![cfg(target_os = "windows")]

//! Global `Ctrl+H` hotkey listener backed by `RegisterHotKey` on `"holm-win32-msg"`
//! (`WindowsHotKeyPlatform.cs`).

use std::sync::Arc;

use holm_platform::{EventHub, HotKeyPlatform, Subscription};

use crate::win32::msg_loop::{MsgRegSlot, register_hotkey, unregister_hotkey};

#[derive(Default)]
pub struct WindowsHotKeyPlatform {
    hub: EventHub<()>,
    slot: MsgRegSlot,
}

impl WindowsHotKeyPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl HotKeyPlatform for WindowsHotKeyPlatform {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |()| cb()))
    }

    fn start(&self) -> bool {
        let hub = self.hub.clone();
        self.slot.start(
            move || register_hotkey(Arc::new(move || hub.emit(&()))),
            unregister_hotkey,
        )
    }

    fn stop(&self) {
        self.slot.stop(unregister_hotkey);
    }
}

impl Drop for WindowsHotKeyPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

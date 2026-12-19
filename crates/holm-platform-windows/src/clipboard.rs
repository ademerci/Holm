#![cfg(target_os = "windows")]

//! Clipboard change listener (`WM_CLIPBOARDUPDATE` on `HWND_MESSAGE` in `"holm-win32-msg"`)
//! and owner process name tracking (`WindowsClipboardPlatform.cs`).

use std::sync::{Arc, Mutex};

use holm_platform::{ClipboardPlatform, EventHub, Subscription};

use crate::win32::msg_loop::{MsgRegSlot, register_clipboard, unregister_clipboard};

#[derive(Default)]
pub struct WindowsClipboardPlatform {
    hub: EventHub<()>,
    owner: Arc<Mutex<Option<String>>>,
    slot: MsgRegSlot,
}

impl WindowsClipboardPlatform {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ClipboardPlatform for WindowsClipboardPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |()| cb()))
    }

    fn start(&self) {
        let hub = self.hub.clone();
        let owner = Arc::clone(&self.owner);
        self.slot.start(
            move || register_clipboard(owner, Arc::new(move || hub.emit(&()))),
            unregister_clipboard,
        );
    }

    fn stop(&self) {
        self.slot.stop(unregister_clipboard);
    }

    fn owner_process(&self) -> Option<String> {
        self.owner.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for WindowsClipboardPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

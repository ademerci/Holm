#![cfg(target_os = "windows")]

//! Global hotkey listener backed by `RegisterHotKey` on `"holm-win32-msg"`
//! (`WindowsHotKeyPlatform.cs`).

use std::sync::{Arc, Mutex};

use holm_platform::{EventHub, HotKeyCombo, HotKeyPlatform, Subscription};

use crate::win32::msg_loop::{MsgRegSlot, register_hotkey_combo, unregister_hotkey};

#[derive(Default)]
pub struct WindowsHotKeyPlatform {
    hub: EventHub<()>,
    slot: MsgRegSlot,
    active_combo: Mutex<Option<HotKeyCombo>>,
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
        self.start_with(None)
    }

    fn start_with(&self, combo: Option<&HotKeyCombo>) -> bool {
        let target = combo
            .filter(|c| c.is_valid())
            .cloned()
            .unwrap_or_default();
        let mut active = self
            .active_combo
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if active.as_ref() == Some(&target) {
            return true;
        }
        if active.is_some() {
            self.slot.stop(unregister_hotkey);
            *active = None;
        }
        let mods = target.windows_modifiers();
        let vk = target.windows_virtual_key();
        let hub = self.hub.clone();
        let ok = self.slot.start(
            move || register_hotkey_combo(mods, vk, Arc::new(move || hub.emit(&()))),
            unregister_hotkey,
        );
        if ok {
            *active = Some(target);
        }
        ok
    }

    fn stop(&self) {
        let mut active = self
            .active_combo
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.slot.stop(unregister_hotkey);
        *active = None;
    }
}

impl Drop for WindowsHotKeyPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

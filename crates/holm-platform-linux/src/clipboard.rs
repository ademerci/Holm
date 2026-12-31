//! Clipboard change monitoring: Wayland `zwlr_data_control_manager_v1` /
//! `ext_data_control_manager_v1` when available, falling back to X11/XWayland
//! `x11rb::protocol::xfixes::select_selection_input(CLIPBOARD)`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{ClipboardPlatform, EventHub, Subscription};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection as WlConnection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{self, SelectionEventMask};

use crate::x11;

struct WlClipboardState {
    seat: Option<WlSeat>,
    ext_mgr: Option<ExtDataControlManagerV1>,
    wlr_mgr: Option<ZwlrDataControlManagerV1>,
    changed: EventHub<()>,
    running: Arc<AtomicBool>,
}

delegate_noop!(WlClipboardState: ignore WlSeat);
delegate_noop!(WlClipboardState: ignore ExtDataControlManagerV1);
delegate_noop!(WlClipboardState: ignore ExtDataControlOfferV1);
delegate_noop!(WlClipboardState: ignore ZwlrDataControlManagerV1);
delegate_noop!(WlClipboardState: ignore ZwlrDataControlOfferV1);

impl Dispatch<WlRegistry, ()> for WlClipboardState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wayland_client::protocol::wl_registry::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind::<WlSeat, _, _>(name, version.min(1), qh, ()));
                }
                "ext_data_control_manager_v1" if state.ext_mgr.is_none() => {
                    state.ext_mgr = Some(registry.bind::<ExtDataControlManagerV1, _, _>(
                        name,
                        version.min(1),
                        qh,
                        (),
                    ));
                }
                "zwlr_data_control_manager_v1" if state.wlr_mgr.is_none() => {
                    state.wlr_mgr = Some(registry.bind::<ZwlrDataControlManagerV1, _, _>(
                        name,
                        version.min(2),
                        qh,
                        (),
                    ));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for WlClipboardState {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, ext_data_control_device_v1::Event::Selection { .. })
            && state.running.load(Ordering::SeqCst)
        {
            state.changed.emit(&());
        }
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for WlClipboardState {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, zwlr_data_control_device_v1::Event::Selection { .. })
            && state.running.load(Ordering::SeqCst)
        {
            state.changed.emit(&());
        }
    }
}

pub struct LinuxClipboardPlatform {
    changed: EventHub<()>,
    running: Arc<AtomicBool>,
    started: Mutex<bool>,
}

impl Default for LinuxClipboardPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxClipboardPlatform {
    pub fn new() -> Self {
        Self {
            changed: EventHub::new(),
            running: Arc::new(AtomicBool::new(false)),
            started: Mutex::new(false),
        }
    }

    fn try_start_wayland(&self) -> bool {
        if !x11::is_wayland_session() {
            return false;
        }
        let Ok(conn) = WlConnection::connect_to_env() else {
            return false;
        };
        let display = conn.display();
        let mut queue = conn.new_event_queue::<WlClipboardState>();
        let qh = queue.handle();
        let mut state = WlClipboardState {
            seat: None,
            ext_mgr: None,
            wlr_mgr: None,
            changed: self.changed.clone(),
            running: Arc::clone(&self.running),
        };
        let _registry = display.get_registry(&qh, ());
        if queue.roundtrip(&mut state).is_err() {
            return false;
        }
        let Some(seat) = state.seat.clone() else {
            return false;
        };
        if let Some(ref mgr) = state.ext_mgr {
            let _dev = mgr.get_data_device(&seat, &qh, ());
        } else if let Some(ref mgr) = state.wlr_mgr {
            let _dev = mgr.get_data_device(&seat, &qh, ());
        } else {
            return false;
        }
        if queue.roundtrip(&mut state).is_err() {
            return false;
        }
        let _ = std::thread::Builder::new()
            .name("Holm clipboard wl".to_string())
            .spawn(move || {
                while state.running.load(Ordering::SeqCst) {
                    if queue.blocking_dispatch(&mut state).is_err() {
                        break;
                    }
                }
            });
        true
    }

    fn try_start_x11(&self) -> bool {
        let Some((conn, screen_idx)) = x11::try_connect() else {
            return false;
        };
        let Some(root) = conn.setup().roots.get(screen_idx).map(|s| s.root) else {
            return false;
        };
        let Ok(ver) = xfixes::query_version(&conn, 5, 0) else {
            return false;
        };
        if ver.reply().is_err() {
            return false;
        }
        let Some(clipboard) = x11::intern_atom(&conn, "CLIPBOARD") else {
            return false;
        };
        if xfixes::select_selection_input(
            &conn,
            root,
            clipboard,
            SelectionEventMask::SET_SELECTION_OWNER,
        )
        .is_err()
        {
            return false;
        }
        if conn.flush().is_err() {
            return false;
        }
        let running = Arc::clone(&self.running);
        let changed = self.changed.clone();
        let _ = std::thread::Builder::new()
            .name("Holm clipboard x11".to_string())
            .spawn(move || {
                while running.load(Ordering::SeqCst) {
                    let Ok(ev) = conn.wait_for_event() else {
                        break;
                    };
                    if matches!(ev, Event::XfixesSelectionNotify(_))
                        && running.load(Ordering::SeqCst)
                    {
                        changed.emit(&());
                    }
                }
            });
        true
    }
}

impl ClipboardPlatform for LinuxClipboardPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        self.running.store(true, Ordering::SeqCst);
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if *started {
            return;
        }
        if self.try_start_wayland() || self.try_start_x11() {
            *started = true;
        } else {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

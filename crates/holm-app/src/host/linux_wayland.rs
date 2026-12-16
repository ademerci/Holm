//! Pure-Rust native Wayland host backend (`wayland-client` + `zwlr_layer_shell_v1` +
//! `xdg_toplevel` + `wl_seat` + `wl_data_device` + `zxdg_output_v1` + `wp_fractional_scale_v1`
//! + `wp_cursor_shape_v1` + `xdg_activation_v1` + compositor keymap via run-time `libxkbcommon`
//! + zero-idle-CPU `rustix::event::poll` + `eventfd`).

use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void};
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use holm_platform::{ClipPrivacy, ClipboardFormats, HitRect, NativeWindow, ScreenImage};
use holm_platform_linux::{LinuxNotchWindowPlatform, WaylandSurfaceEntry};
use holm_ui::{CursorKind, KeyCode, Modifiers, PointerButton, SurfaceRole};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use wayland_client::protocol::{
    wl_compositor::WlCompositor,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_keyboard::{self, KeyState, KeymapFormat, WlKeyboard},
    wl_output::{self, WlOutput},
    wl_pointer::{self, Axis, ButtonState, WlPointer},
    wl_registry::{self, WlRegistry},
    wl_seat::{self, Capability, WlSeat},
    wl_shm::WlShm,
    wl_surface::{self, WlSurface},
};
use wayland_client::{Connection as WlConnection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{Shape as CursorShape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport,
    wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::{Mode as DecorationMode, ZxdgToplevelDecorationV1},
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use super::linux_x11::{
    ClickCounter, Compose, Composed, decode_uri_list, encode_uri_list, open_files_linux,
    x11_keysym_to_key,
};
use super::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec, MenuItemSpec,
    ResizeEdge, ScreenMonitorInfo, WakerImpl, bgra_to_png, png_to_bgra,
};

struct EventFdWaker(Arc<OwnedFd>);

impl WakerImpl for EventFdWaker {
    fn wake(&self) {
        let val = 1u64.to_ne_bytes();
        let _ = rustix::io::write(&self.0, &val);
    }

    fn clear_wake(&self) {
        drain_eventfd(&self.0);
    }
}

fn drain_eventfd(fd: &OwnedFd) {
    let mut buf = [0u8; 8];
    let _ = rustix::io::read(fd, &mut buf);
}

#[derive(Clone, Default)]
struct OutputInfo {
    name: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: i32,
    wl_output: Option<WlOutput>,
    xdg_output: Option<ZxdgOutputV1>,
}

struct OfferInfo {
    mimes: Vec<String>,
}

struct ClipboardShared {
    conn: WlConnection,
    /// Holm's own clipboard text, kept while our data source owns the selection.
    owned_text: Mutex<Option<String>>,
    /// Holm's own clipboard picture (PNG), served like `owned_text`.
    owned_png: Mutex<Option<Arc<Vec<u8>>>>,
    active_source: Mutex<Option<WlDataSource>>,
    current_offer: Mutex<Option<WlDataOffer>>,
    offer_mimes: Mutex<Vec<String>>,
}

impl ClipboardShared {
    fn owned_png(&self) -> Option<Arc<Vec<u8>>> {
        self.owned_png.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reads a foreign offer. Bounded, because the UI thread waits for another client here.
    fn read_offer_mime(&self, mime: &str) -> Option<Vec<u8>> {
        let offer = self
            .current_offer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()?;
        let (reader, writer) = std::io::pipe().ok()?;
        offer.receive(mime.to_string(), writer.as_fd());
        drop(writer);
        let _ = self.conn.flush();
        read_pipe(reader, Duration::from_millis(500))
    }
}

/// Reads a pipe to its end, giving up (None) once `timeout` has passed.
fn read_pipe(mut reader: std::io::PipeReader, timeout: Duration) -> Option<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let ts = Timespec {
            tv_sec: left.as_secs() as i64,
            tv_nsec: i64::from(left.subsec_nanos()),
        };
        let mut fds = [PollFd::new(&reader, PollFlags::IN)];
        match poll(&mut fds, Some(&ts)) {
            Ok(0) => return None,
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(_) => return None,
        }
        match reader.read(&mut chunk) {
            Ok(0) => return Some(buf),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

struct WaylandClipboard {
    shared: Arc<ClipboardShared>,
    data_device_mgr: Option<WlDataDeviceManager>,
    data_device: Option<WlDataDevice>,
    qh: QueueHandle<WaylandDispatchState>,
    last_serial: Arc<Mutex<u32>>,
}

impl HostClipboard for WaylandClipboard {
    fn read_privacy(&self) -> ClipPrivacy {
        let mimes = self
            .shared
            .offer_mimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        ClipboardFormats::judge(mimes.iter().map(String::as_str), None)
    }

    fn read_text(&self) -> Option<String> {
        if let Some(owned) = self
            .shared
            .owned_text
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Some(owned);
        }
        // Holm's own picture: its offer is answered by this thread, which would wait on itself.
        if self.shared.owned_png().is_some() {
            return None;
        }
        let mimes = self
            .shared
            .offer_mimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mime = if mimes.iter().any(|m| m == "text/plain;charset=utf-8") {
            "text/plain;charset=utf-8"
        } else if mimes.iter().any(|m| m == "UTF8_STRING") {
            "UTF8_STRING"
        } else if mimes.iter().any(|m| m == "text/plain") {
            "text/plain"
        } else {
            return None;
        };
        let bytes = self.shared.read_offer_mime(mime)?;
        String::from_utf8(bytes).ok()
    }

    fn set_text(&self, text: &str) -> bool {
        *self
            .shared
            .owned_text
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());
        *self.shared.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.offer_selection(&["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"])
    }

    fn clear(&self) -> bool {
        *self
            .shared
            .owned_text
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        *self.shared.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(dev) = &self.data_device {
            let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
            dev.set_selection(None, serial);
            *self.shared.active_source.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let _ = self.shared.conn.flush();
        }
        true
    }

    fn read_image_bgra(&self) -> Option<ScreenImage> {
        if self.shared.owned_text.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return None;
        }
        if let Some(png) = self.shared.owned_png() {
            return png_to_bgra(&png);
        }
        let mimes = self
            .shared
            .offer_mimes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if !mimes.iter().any(|m| m == "image/png") {
            return None;
        }
        png_to_bgra(&self.shared.read_offer_mime("image/png")?)
    }

    fn set_image_bgra(&self, img: &ScreenImage) -> bool {
        let Some(png) = bgra_to_png(img) else {
            return false;
        };
        *self.shared.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(png));
        *self.shared.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.offer_selection(&["image/png"])
    }
}

impl WaylandClipboard {
    /// Makes a new data source with `mimes` the selection; `Send` answers from the owned data.
    fn offer_selection(&self, mimes: &[&str]) -> bool {
        let (Some(mgr), Some(dev)) = (&self.data_device_mgr, &self.data_device) else {
            return false;
        };
        let src = mgr.create_data_source(&self.qh, ());
        for mime in mimes {
            src.offer((*mime).to_string());
        }
        let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
        dev.set_selection(Some(&src), serial);
        *self.shared.active_source.lock().unwrap_or_else(|e| e.into_inner()) = Some(src);
        let _ = self.shared.conn.flush();
        true
    }
}

/// The compositor's keymap through libxkbcommon (loaded at run time, like the compositor does).
struct XkbKeyboard {
    lib: &'static xkbcommon_dl::XkbCommon,
    ctx: *mut xkbcommon_dl::xkb_context,
    keymap: *mut xkbcommon_dl::xkb_keymap,
    state: *mut xkbcommon_dl::xkb_state,
}

impl XkbKeyboard {
    fn from_fd(fd: OwnedFd, size: u32) -> Option<Self> {
        use xkbcommon_dl::{xkb_context_flags, xkb_keymap_compile_flags, xkb_keymap_format};
        let lib = xkbcommon_dl::xkbcommon_option()?;
        let mut text = vec![0u8; usize::try_from(size).ok()?];
        std::fs::File::from(fd).read_exact_at(&mut text, 0).ok()?;
        while text.last() == Some(&0) {
            text.pop();
        }
        // SAFETY: libxkbcommon calls; each pointer is checked and then owned by Self.
        unsafe {
            let ctx = (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                return None;
            }
            let keymap = (lib.xkb_keymap_new_from_buffer)(
                ctx,
                text.as_ptr().cast::<c_char>(),
                text.len(),
                xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            if keymap.is_null() {
                (lib.xkb_context_unref)(ctx);
                return None;
            }
            let state = (lib.xkb_state_new)(keymap);
            if state.is_null() {
                (lib.xkb_keymap_unref)(keymap);
                (lib.xkb_context_unref)(ctx);
                return None;
            }
            Some(Self {
                lib,
                ctx,
                keymap,
                state,
            })
        }
    }

    fn update_mask(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: `state` is valid for the life of Self.
        unsafe {
            (self.lib.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group);
        }
    }

    /// Keysym and typed text of an evdev key code.
    fn key(&self, evdev: u32) -> (u32, Option<String>) {
        let code = evdev + 8;
        // SAFETY: `state` is valid; the buffer is sized from the first call.
        unsafe {
            let sym = (self.lib.xkb_state_key_get_one_sym)(self.state, code);
            let len = (self.lib.xkb_state_key_get_utf8)(self.state, code, std::ptr::null_mut(), 0);
            let len = usize::try_from(len).unwrap_or(0);
            if len == 0 {
                return (sym, None);
            }
            let mut buf = vec![0u8; len + 1];
            (self.lib.xkb_state_key_get_utf8)(self.state, code, buf.as_mut_ptr().cast(), buf.len());
            buf.truncate(len);
            let text = String::from_utf8(buf)
                .ok()
                .filter(|t| !t.chars().any(char::is_control));
            (sym, text)
        }
    }

    fn repeats(&self, evdev: u32) -> bool {
        // SAFETY: `keymap` is valid for the life of Self.
        unsafe { (self.lib.xkb_keymap_key_repeats)(self.keymap, evdev + 8) != 0 }
    }
}

impl Drop for XkbKeyboard {
    fn drop(&mut self) {
        // SAFETY: released once, in reverse order of creation.
        unsafe {
            (self.lib.xkb_state_unref)(self.state);
            (self.lib.xkb_keymap_unref)(self.keymap);
            (self.lib.xkb_context_unref)(self.ctx);
        }
    }
}

/// A held key the host repeats itself; Wayland leaves key repeat to clients.
struct KeyRepeat {
    key: u32,
    events: Vec<HostEvent>,
    next: Instant,
    interval: Duration,
}

struct WaylandDispatchState {
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    layer_shell: Option<ZwlrLayerShellV1>,
    xdg_wm_base: Option<XdgWmBase>,
    seat: Option<WlSeat>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    xdg_output_mgr: Option<ZxdgOutputManagerV1>,
    data_device_mgr: Option<WlDataDeviceManager>,
    data_device: Option<WlDataDevice>,
    viewporter: Option<WpViewporter>,
    fractional_scale_mgr: Option<WpFractionalScaleManagerV1>,
    cursor_shape_mgr: Option<WpCursorShapeManagerV1>,
    cursor_shape_dev: Option<WpCursorShapeDeviceV1>,
    decoration_mgr: Option<ZxdgDecorationManagerV1>,
    activation: Option<XdgActivationV1>,

    outputs: HashMap<u32, OutputInfo>,
    surface_roles: HashMap<u32, SurfaceRole>,
    surface_scales: HashMap<u32, f64>,
    surface_sizes: HashMap<u32, (u32, u32)>,

    pointer_role: Option<SurfaceRole>,
    pointer_pos: (f64, f64),
    keyboard_role: Option<SurfaceRole>,
    modifiers: Modifiers,
    caps_lock: bool,
    last_serial: Arc<Mutex<u32>>,
    pointer_enter_serial: Arc<AtomicU32>,
    clicks: ClickCounter,
    xkb: Option<XkbKeyboard>,
    compose: Option<Compose>,
    /// (rate per second, delay ms) from wl_keyboard.repeat_info.
    repeat_info: (i32, i32),
    repeat: Option<KeyRepeat>,

    offers: HashMap<u32, OfferInfo>,
    dnd_offer: Option<WlDataOffer>,
    dnd_role: Option<SurfaceRole>,
    dnd_pos: (f64, f64),
    dnd_enter_serial: u32,
    dnd_accepted: bool,

    clipboard_shared: Option<Arc<ClipboardShared>>,
    events: VecDeque<HostEvent>,
    /// Events produced off the UI thread (drops), plus the waker that announces them.
    pending_extra: Arc<Mutex<VecDeque<HostEvent>>>,
    waker: Option<HostWaker>,
}

impl WaylandDispatchState {
    fn new(last_serial: Arc<Mutex<u32>>, pending_extra: Arc<Mutex<VecDeque<HostEvent>>>) -> Self {
        Self {
            compositor: None,
            shm: None,
            layer_shell: None,
            xdg_wm_base: None,
            seat: None,
            pointer: None,
            keyboard: None,
            xdg_output_mgr: None,
            data_device_mgr: None,
            data_device: None,
            viewporter: None,
            fractional_scale_mgr: None,
            cursor_shape_mgr: None,
            cursor_shape_dev: None,
            decoration_mgr: None,
            activation: None,
            outputs: HashMap::new(),
            surface_roles: HashMap::new(),
            surface_scales: HashMap::new(),
            surface_sizes: HashMap::new(),
            pointer_role: None,
            pointer_pos: (0.0, 0.0),
            keyboard_role: None,
            modifiers: Modifiers::empty(),
            caps_lock: false,
            last_serial,
            pointer_enter_serial: Arc::new(AtomicU32::new(0)),
            clicks: ClickCounter::default(),
            xkb: None,
            compose: Compose::new(),
            repeat_info: (25, 600),
            repeat: None,
            offers: HashMap::new(),
            dnd_offer: None,
            dnd_role: None,
            dnd_pos: (0.0, 0.0),
            dnd_enter_serial: 0,
            dnd_accepted: false,
            clipboard_shared: None,
            events: VecDeque::new(),
            pending_extra,
            waker: None,
        }
    }

    fn surface_id_of(&self, role: SurfaceRole) -> Option<u32> {
        self.surface_roles
            .iter()
            .find_map(|(&sid, &r)| (r == role).then_some(sid))
    }

    /// Logical size and scale of a configured surface; remembered for later scale changes.
    fn resized(&mut self, role: SurfaceRole, width: u32, height: u32) {
        let sid = self.surface_id_of(role);
        let scale = sid
            .and_then(|sid| self.surface_scales.get(&sid).copied())
            .unwrap_or(1.0);
        if let Some(sid) = sid {
            self.surface_sizes.insert(sid, (width, height));
        }
        self.events.push_back(HostEvent::Resized {
            role,
            width,
            height,
            scale,
        });
    }

    /// The text a key types (keymap from the compositor, else the built-in US table).
    fn key_down(&mut self, key: u32) -> (KeyCode, Option<String>) {
        let Some(ref xkb) = self.xkb else {
            let shift = self.modifiers.contains(Modifiers::SHIFT);
            return evdev_to_key(key, shift ^ self.caps_lock, shift);
        };
        let (sym, text) = xkb.key(key);
        let code = x11_keysym_to_key(sym).0;
        match self.compose.as_mut().map(|c| c.feed(sym)) {
            Some(Composed::Swallow) => (code, None),
            Some(Composed::Text(t)) => (code, Some(t)),
            _ => (code, text),
        }
    }

    fn key_repeats(&self, key: u32) -> bool {
        match self.xkb {
            Some(ref xkb) => xkb.repeats(key),
            // Ctrl, Shift, Alt, Super and Caps Lock in evdev codes.
            None => !matches!(key, 29 | 42 | 54 | 56 | 58 | 97 | 100 | 125 | 126),
        }
    }

    fn build_monitors(&self) -> Vec<ScreenMonitorInfo> {
        let mut out: Vec<ScreenMonitorInfo> = self
            .outputs
            .iter()
            .enumerate()
            .filter(|(_, (_, o))| o.width > 0 && o.height > 0)
            .map(|(idx, (id, o))| {
                let name = if o.name.is_empty() {
                    format!("wl-output-{id}")
                } else {
                    o.name.clone()
                };
                let bounds = HitRect::new(o.x, o.y, o.width, o.height);
                ScreenMonitorInfo {
                    id: name.clone(),
                    name,
                    bounds_px: bounds,
                    work_area_px: bounds,
                    scale: f64::from(o.scale.max(1)),
                    is_primary: idx == 0,
                }
            })
            .collect();
        out.sort_by(|a, b| a.bounds_px.x.cmp(&b.bounds_px.x).then(a.bounds_px.y.cmp(&b.bounds_px.y)));
        if let Some(first) = out.first_mut() {
            first.is_primary = true;
        }
        out
    }
}

delegate_noop!(WaylandDispatchState: ignore WlCompositor);
delegate_noop!(WaylandDispatchState: ignore WlShm);
delegate_noop!(WaylandDispatchState: ignore ZwlrLayerShellV1);
delegate_noop!(WaylandDispatchState: ignore WlDataDeviceManager);
delegate_noop!(WaylandDispatchState: ignore ZxdgOutputManagerV1);
delegate_noop!(WaylandDispatchState: ignore WpViewporter);
delegate_noop!(WaylandDispatchState: ignore WpViewport);
delegate_noop!(WaylandDispatchState: ignore WpFractionalScaleManagerV1);
delegate_noop!(WaylandDispatchState: ignore WpCursorShapeManagerV1);
delegate_noop!(WaylandDispatchState: ignore WpCursorShapeDeviceV1);
delegate_noop!(WaylandDispatchState: ignore ZxdgDecorationManagerV1);
delegate_noop!(WaylandDispatchState: ignore ZxdgToplevelDecorationV1);
delegate_noop!(WaylandDispatchState: ignore XdgActivationV1);

impl Dispatch<XdgActivationTokenV1, WlSurface> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        token: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        surface: &WlSurface,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token: t } = event {
            if let Some(ref act) = state.activation {
                act.activate(t, surface);
            }
            token.destroy();
        }
    }
}

impl Dispatch<WlRegistry, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" if state.compositor.is_none() => {
                    state.compositor =
                        Some(registry.bind::<WlCompositor, _, _>(name, version.min(6), qh, ()));
                }
                "wl_shm" if state.shm.is_none() => {
                    state.shm = Some(registry.bind::<WlShm, _, _>(name, version.min(1), qh, ()));
                }
                "zwlr_layer_shell_v1" if state.layer_shell.is_none() => {
                    state.layer_shell =
                        Some(registry.bind::<ZwlrLayerShellV1, _, _>(name, version.min(4), qh, ()));
                }
                "xdg_wm_base" if state.xdg_wm_base.is_none() => {
                    state.xdg_wm_base =
                        Some(registry.bind::<XdgWmBase, _, _>(name, version.min(5), qh, ()));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind::<WlSeat, _, _>(name, version.min(7), qh, ()));
                }
                "wl_output" => {
                    let out = registry.bind::<WlOutput, _, _>(name, version.min(4), qh, name);
                    let mut info = OutputInfo {
                        scale: 1,
                        wl_output: Some(out.clone()),
                        ..Default::default()
                    };
                    if let Some(ref mgr) = state.xdg_output_mgr {
                        info.xdg_output = Some(mgr.get_xdg_output(&out, qh, name));
                    }
                    state.outputs.insert(name, info);
                }
                "zxdg_output_manager_v1" if state.xdg_output_mgr.is_none() => {
                    let mgr =
                        registry.bind::<ZxdgOutputManagerV1, _, _>(name, version.min(3), qh, ());
                    for (&out_name, info) in &mut state.outputs {
                        if info.xdg_output.is_none()
                            && let Some(ref wl_out) = info.wl_output
                        {
                            info.xdg_output = Some(mgr.get_xdg_output(wl_out, qh, out_name));
                        }
                    }
                    state.xdg_output_mgr = Some(mgr);
                }
                "wl_data_device_manager" if state.data_device_mgr.is_none() => {
                    state.data_device_mgr = Some(registry.bind::<WlDataDeviceManager, _, _>(
                        name,
                        version.min(3),
                        qh,
                        (),
                    ));
                }
                "wp_viewporter" if state.viewporter.is_none() => {
                    state.viewporter =
                        Some(registry.bind::<WpViewporter, _, _>(name, version.min(1), qh, ()));
                }
                "wp_fractional_scale_manager_v1" if state.fractional_scale_mgr.is_none() => {
                    state.fractional_scale_mgr = Some(
                        registry.bind::<WpFractionalScaleManagerV1, _, _>(
                            name,
                            version.min(1),
                            qh,
                            (),
                        ),
                    );
                }
                "wp_cursor_shape_manager_v1" if state.cursor_shape_mgr.is_none() => {
                    state.cursor_shape_mgr =
                        Some(registry.bind::<WpCursorShapeManagerV1, _, _>(name, version.min(1), qh, ()));
                }
                "xdg_activation_v1" if state.activation.is_none() => {
                    state.activation =
                        Some(registry.bind::<XdgActivationV1, _, _>(name, version.min(1), qh, ()));
                }
                "zxdg_decoration_manager_v1" if state.decoration_mgr.is_none() => {
                    state.decoration_mgr = Some(
                        registry.bind::<ZxdgDecorationManagerV1, _, _>(name, version.min(1), qh, ()),
                    );
                }
                _ => {}
            }
        } else if let wl_registry::Event::GlobalRemove { name } = event
            && state.outputs.remove(&name).is_some()
        {
            let mons = state.build_monitors();
            state.events.push_back(HostEvent::MonitorsChanged(mons));
        }
    }
}

impl Dispatch<WlSurface, SurfaceRole> for WaylandDispatchState {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: wl_surface::Event,
        _: &SurfaceRole,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for WaylandDispatchState {
    fn event(
        _: &mut Self,
        wm: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, SurfaceRole> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        surf: &XdgSurface,
        event: xdg_surface::Event,
        role: &SurfaceRole,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surf.ack_configure(serial);
            state.events.push_back(HostEvent::WindowReady(*role));
            state.events.push_back(HostEvent::RedrawRequested(*role));
        }
    }
}

impl Dispatch<XdgToplevel, SurfaceRole> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        role: &SurfaceRole,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                state.resized(*role, width as u32, height as u32);
            }
            xdg_toplevel::Event::Close => {
                state.events.push_back(HostEvent::CloseRequested(*role));
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, SurfaceRole> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        role: &SurfaceRole,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer.ack_configure(serial);
                if width > 0 && height > 0 {
                    state.resized(*role, width, height);
                }
                state.events.push_back(HostEvent::WindowReady(*role));
                state.events.push_back(HostEvent::RedrawRequested(*role));
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.events.push_back(HostEvent::Closed(*role));
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, u32> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface_id: &u32,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let fscale = (f64::from(scale) / 120.0).clamp(0.5, 4.0);
            state.surface_scales.insert(*surface_id, fscale);
            if let (Some(&role), Some(&(w, h))) = (
                state.surface_roles.get(surface_id),
                state.surface_sizes.get(surface_id),
            ) {
                state.events.push_back(HostEvent::Resized {
                    role,
                    width: w,
                    height: h,
                    scale: fscale,
                });
            }
        }
    }
}

impl Dispatch<WlOutput, u32> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        name: &u32,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(info) = state.outputs.get_mut(name) {
            match event {
                wl_output::Event::Geometry { x, y, .. } => {
                    info.x = x;
                    info.y = y;
                }
                wl_output::Event::Mode {
                    flags,
                    width,
                    height,
                    ..
                } => {
                    if let WEnum::Value(f) = flags
                        && f.contains(wl_output::Mode::Current)
                    {
                        if info.width == 0 {
                            info.width = width;
                        }
                        if info.height == 0 {
                            info.height = height;
                        }
                    }
                }
                wl_output::Event::Scale { factor } => {
                    info.scale = factor.max(1);
                }
                wl_output::Event::Name { name: n } => {
                    info.name = n;
                }
                wl_output::Event::Done => {
                    let mons = state.build_monitors();
                    state.events.push_back(HostEvent::MonitorsChanged(mons));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<ZxdgOutputV1, u32> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        name: &u32,
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(info) = state.outputs.get_mut(name) {
            match event {
                zxdg_output_v1::Event::LogicalPosition { x, y } => {
                    info.x = x;
                    info.y = y;
                }
                zxdg_output_v1::Event::LogicalSize { width, height } => {
                    info.width = width;
                    info.height = height;
                }
                zxdg_output_v1::Event::Name { name: n } => {
                    info.name = n;
                }
                zxdg_output_v1::Event::Done => {
                    let mons = state.build_monitors();
                    state.events.push_back(HostEvent::MonitorsChanged(mons));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &WlConnection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(Capability::Pointer) && state.pointer.is_none() {
                let ptr = seat.get_pointer(qh, ());
                if let Some(ref mgr) = state.cursor_shape_mgr {
                    state.cursor_shape_dev = Some(mgr.get_pointer(&ptr, qh, ()));
                }
                state.pointer = Some(ptr);
            }
            if caps.contains(Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if state.data_device.is_none()
                && let Some(ref mgr) = state.data_device_mgr
            {
                state.data_device = Some(mgr.get_data_device(seat, qh, ()));
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                *state.last_serial.lock().unwrap_or_else(|e| e.into_inner()) = serial;
                state.pointer_enter_serial.store(serial, Ordering::Relaxed);
                state.pointer_pos = (surface_x, surface_y);
                let sid = surface.id().protocol_id();
                state.pointer_role = state.surface_roles.get(&sid).copied();
                if let Some(role) = state.pointer_role {
                    state.events.push_back(HostEvent::PointerEnter {
                        role,
                        x: surface_x,
                        y: surface_y,
                    });
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if let Some(role) = state.pointer_role.take() {
                    state.events.push_back(HostEvent::PointerLeave(role));
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_pos = (surface_x, surface_y);
                if let Some(role) = state.pointer_role {
                    state.events.push_back(HostEvent::PointerMove {
                        role,
                        x: surface_x,
                        y: surface_y,
                    });
                }
            }
            wl_pointer::Event::Button {
                serial,
                button,
                state: btn_state,
                ..
            } => {
                *state.last_serial.lock().unwrap_or_else(|e| e.into_inner()) = serial;
                if let Some(role) = state.pointer_role {
                    let btn = match button {
                        0x110 => Some(PointerButton::Left),
                        0x111 => Some(PointerButton::Right),
                        0x112 => Some(PointerButton::Middle),
                        // BTN_SIDE, or BTN_BACK on mice that name it so.
                        0x113 | 0x116 => Some(PointerButton::Back),
                        _ => None,
                    };
                    if let (Some(button), WEnum::Value(st)) = (btn, btn_state) {
                        let (x, y) = state.pointer_pos;
                        match st {
                            ButtonState::Pressed => {
                                let click_count = state.clicks.press(Instant::now(), role, button, x, y);
                                state.events.push_back(HostEvent::PointerDown {
                                    role,
                                    x,
                                    y,
                                    button,
                                    click_count,
                                });
                            }
                            ButtonState::Released => state.events.push_back(HostEvent::PointerUp {
                                role,
                                x,
                                y,
                                button,
                            }),
                            _ => {}
                        }
                    }
                }
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                if let Some(role) = state.pointer_role {
                    let (x, y) = state.pointer_pos;
                    let (dx, dy) = match axis {
                        Axis::VerticalScroll => (0.0, value * 2.0),
                        Axis::HorizontalScroll => (value * 2.0, 0.0),
                        _ => (0.0, 0.0),
                    };
                    if dx != 0.0 || dy != 0.0 {
                        state
                            .events
                            .push_back(HostEvent::Wheel { role, x, y, dx, dy });
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter {
                serial, surface, ..
            } => {
                *state.last_serial.lock().unwrap_or_else(|e| e.into_inner()) = serial;
                let sid = surface.id().protocol_id();
                state.keyboard_role = state.surface_roles.get(&sid).copied();
                if let Some(role) = state.keyboard_role {
                    state.events.push_back(HostEvent::Focused {
                        role,
                        focused: true,
                    });
                }
            }
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                state.xkb = XkbKeyboard::from_fd(fd, size);
                if state.xkb.is_none() {
                    tracing::warn!("libxkbcommon unavailable, using the built-in US keyboard layout");
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                state.repeat_info = (rate, delay);
            }
            wl_keyboard::Event::Leave { .. } => {
                state.repeat = None;
                if let Some(role) = state.keyboard_role.take() {
                    state.events.push_back(HostEvent::Focused {
                        role,
                        focused: false,
                    });
                }
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(ref mut xkb) = state.xkb {
                    xkb.update_mask(mods_depressed, mods_latched, mods_locked, group);
                }
                let mut m = Modifiers::empty();
                if (mods_depressed & 1) != 0 {
                    m |= Modifiers::SHIFT;
                }
                if (mods_depressed & 4) != 0 {
                    m |= Modifiers::CTRL;
                }
                if (mods_depressed & 8) != 0 {
                    m |= Modifiers::ALT;
                }
                if (mods_depressed & 64) != 0 {
                    m |= Modifiers::SUPER;
                }
                state.modifiers = m;
                state.caps_lock = (mods_locked & 2) != 0;
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                *state.last_serial.lock().unwrap_or_else(|e| e.into_inner()) = serial;
                if let Some(role) = state.keyboard_role {
                    let (code, text) = state.key_down(key);
                    let mut events = vec![HostEvent::KeyDown {
                        role,
                        key: code,
                        modifiers: state.modifiers,
                    }];
                    if let Some(t) = text
                        && !state.modifiers.contains(Modifiers::CTRL)
                        && !state.modifiers.contains(Modifiers::ALT)
                        && !state.modifiers.contains(Modifiers::SUPER)
                    {
                        events.push(HostEvent::TextInput { role, text: t });
                    }
                    let (rate, delay) = state.repeat_info;
                    state.repeat = (rate > 0 && state.key_repeats(key)).then(|| KeyRepeat {
                        key,
                        events: events.clone(),
                        next: Instant::now() + Duration::from_millis(u64::try_from(delay).unwrap_or(0)),
                        interval: Duration::from_secs(1) / rate.unsigned_abs(),
                    });
                    state.events.extend(events);
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(KeyState::Released),
                ..
            } if state.repeat.as_ref().is_some_and(|r| r.key == key) => {
                state.repeat = None;
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataOffer, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            let oid = offer.id().protocol_id();
            state
                .offers
                .entry(oid)
                .or_insert_with(|| OfferInfo { mimes: Vec::new() })
                .mimes
                .push(mime_type);
        }
    }
}

impl Dispatch<WlDataSource, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        let Some(shared) = state.clipboard_shared.as_ref() else {
            return;
        };
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let png = shared.owned_png().filter(|_| mime_type == "image/png");
                let text = shared
                    .owned_text
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                    .unwrap_or_default();
                // Off the UI thread: a reader that never drains the pipe must not freeze Holm.
                std::thread::spawn(move || {
                    let bytes = png.as_deref().map_or(text.as_bytes(), Vec::as_slice);
                    let _ = std::fs::File::from(fd).write_all(bytes);
                });
            }
            wl_data_source::Event::Cancelled => {
                let mut active = shared.active_source.lock().unwrap_or_else(|e| e.into_inner());
                if active.as_ref() == Some(source) {
                    *active = None;
                    *shared.owned_text.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    *shared.owned_png.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for WaylandDispatchState {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                state.offers.insert(id.id().protocol_id(), OfferInfo { mimes: Vec::new() });
            }
            wl_data_device::Event::Selection { id } => {
                // owned_text stays: this may be our own source; Cancelled tells us when it is not.
                if let Some(ref shared) = state.clipboard_shared {
                    let mimes = id
                        .as_ref()
                        .and_then(|o| state.offers.get(&o.id().protocol_id()))
                        .map(|i| i.mimes.clone())
                        .unwrap_or_default();
                    *shared.offer_mimes.lock().unwrap_or_else(|e| e.into_inner()) = mimes;
                    *shared.current_offer.lock().unwrap_or_else(|e| e.into_inner()) = id;
                }
                state.events.push_back(HostEvent::ClipboardReady);
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id,
            } => {
                state.dnd_role = state.surface_roles.get(&surface.id().protocol_id()).copied();
                state.dnd_pos = (x, y);
                state.dnd_enter_serial = serial;
                state.dnd_accepted = id.as_ref().is_some_and(|o| {
                    state
                        .offers
                        .get(&o.id().protocol_id())
                        .is_some_and(|i| i.mimes.iter().any(|m| m == "text/uri-list"))
                });
                if let Some(ref offer) = id {
                    // Without accept, wlroots and others never send the drop.
                    offer.accept(serial, state.dnd_accepted.then(|| "text/uri-list".to_string()));
                    offer.set_actions(
                        wayland_client::protocol::wl_data_device_manager::DndAction::Copy,
                        wayland_client::protocol::wl_data_device_manager::DndAction::Copy,
                    );
                }
                state.dnd_offer = id;
                if let Some(role) = state.dnd_role {
                    state.events.push_back(HostEvent::DragEnter {
                        role,
                        x,
                        y,
                        paths: Vec::new(),
                    });
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                state.dnd_pos = (x, y);
                if let Some(ref offer) = state.dnd_offer {
                    offer.accept(
                        state.dnd_enter_serial,
                        state.dnd_accepted.then(|| "text/uri-list".to_string()),
                    );
                }
                if let Some(role) = state.dnd_role {
                    state.events.push_back(HostEvent::DragOver {
                        role,
                        x,
                        y,
                        paths: Vec::new(),
                    });
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(role) = state.dnd_role.take() {
                    state.events.push_back(HostEvent::DragLeave(role));
                }
                if let Some(offer) = state.dnd_offer.take() {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                let (Some(role), Some(offer)) = (state.dnd_role.take(), state.dnd_offer.take()) else {
                    return;
                };
                let pipe = std::io::pipe().ok().filter(|_| state.dnd_accepted);
                let (Some((reader, writer)), Some(shared)) = (pipe, &state.clipboard_shared) else {
                    offer.destroy();
                    state.events.push_back(HostEvent::DragLeave(role));
                    return;
                };
                offer.receive("text/uri-list".to_string(), writer.as_fd());
                drop(writer);
                let _ = shared.conn.flush();
                let conn = shared.conn.clone();
                let queue = Arc::clone(&state.pending_extra);
                let waker = state.waker.clone();
                let (x, y) = state.dnd_pos;
                // The source app may take its time; read off the UI thread, then wake the loop.
                std::thread::spawn(move || {
                    let raw = read_pipe(reader, Duration::from_secs(10)).unwrap_or_default();
                    offer.finish();
                    offer.destroy();
                    let _ = conn.flush();
                    let paths = decode_uri_list(&raw);
                    let ev = if paths.is_empty() {
                        HostEvent::DragLeave(role)
                    } else {
                        HostEvent::Drop { role, x, y, paths }
                    };
                    queue.lock().unwrap_or_else(|e| e.into_inner()).push_back(ev);
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
            }
            _ => {}
        }
    }
}

/// A file drag out of Holm: what the compositor tells its data source.
#[derive(Default)]
struct DragSource {
    uris: Arc<Vec<u8>>,
    action: Option<DndAction>,
    dropped: bool,
    done: Option<DragOutcome>,
}

impl DragSource {
    fn outcome(&self) -> DragOutcome {
        match self.action {
            Some(a) if a.contains(DndAction::Move) => DragOutcome::Move,
            _ => DragOutcome::Copy,
        }
    }
}

impl Dispatch<WlDataSource, ()> for DragSource {
    fn event(
        state: &mut Self,
        _: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &WlConnection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { fd, .. } => {
                let uris = Arc::clone(&state.uris);
                // Off this thread: a reader that never drains the pipe must not freeze Holm.
                std::thread::spawn(move || {
                    let _ = std::fs::File::from(fd).write_all(&uris);
                });
            }
            wl_data_source::Event::Action { dnd_action: WEnum::Value(a) } => state.action = Some(a),
            wl_data_source::Event::DndDropPerformed => state.dropped = true,
            wl_data_source::Event::DndFinished => state.done = Some(state.outcome()),
            wl_data_source::Event::Cancelled => state.done = Some(DragOutcome::None),
            _ => {}
        }
    }
}

pub struct WaylandWindow {
    conn: WlConnection,
    surface: WlSurface,
    layer_surface: Option<ZwlrLayerSurfaceV1>,
    xdg_surface: Option<XdgSurface>,
    xdg_toplevel: Option<XdgToplevel>,
    xdg_decoration: Option<ZxdgToplevelDecorationV1>,
    viewport: Option<WpViewport>,
    fractional_scale: Option<WpFractionalScaleV1>,
    seat: Option<WlSeat>,
    cursor_shape_dev: Option<WpCursorShapeDeviceV1>,
    data_device_mgr: Option<WlDataDeviceManager>,
    data_device: Option<WlDataDevice>,
    last_serial: Arc<Mutex<u32>>,
    pointer_enter_serial: Arc<AtomicU32>,
    activation: Option<XdgActivationV1>,
    qh: QueueHandle<WaylandDispatchState>,
    /// Logical origin of the output a layer surface sits on; its margins are relative to it.
    output_origin: (i32, i32),
    native: NativeWindow,
    spec: HostWindowSpec,
    size: (u32, u32),
    scale: f64,
    pending_events: Arc<Mutex<VecDeque<HostEvent>>>,
}

impl HostWindow for WaylandWindow {
    fn role(&self) -> SurfaceRole {
        self.spec.role
    }

    fn native_window(&self) -> NativeWindow {
        self.native
    }

    fn logical_size(&self) -> (u32, u32) {
        self.size
    }

    fn scale(&self) -> f64 {
        self.scale
    }

    fn set_title(&mut self, title: &str) {
        self.spec.title = title.to_string();
        if let Some(ref top) = self.xdg_toplevel {
            top.set_title(title.to_string());
            let _ = self.conn.flush();
        }
    }

    fn set_position(&mut self, x: i32, y: i32) {
        self.spec.position = Some((x, y));
        if let Some(ref layer) = self.layer_surface {
            layer.set_anchor(Anchor::Top | Anchor::Left);
            layer.set_margin(y - self.output_origin.1, 0, 0, x - self.output_origin.0);
            self.surface.commit();
            let _ = self.conn.flush();
        }
    }

    fn set_size(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        self.size = (w, h);
        if let Some(ref layer) = self.layer_surface {
            layer.set_size(w, h);
        }
        self.apply_scale();
        self.surface.commit();
        let _ = self.conn.flush();
    }

    fn set_visible(&mut self, visible: bool) {
        if !visible {
            self.surface.attach(None, 0, 0);
        }
        self.surface.commit();
        let _ = self.conn.flush();
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.spec.fullscreen = fullscreen;
        if let Some(ref top) = self.xdg_toplevel {
            if fullscreen {
                top.set_fullscreen(None);
            } else {
                top.unset_fullscreen();
            }
            let _ = self.conn.flush();
        }
    }

    fn activate(&mut self) {
        // xdg-activation: the compositor answers with a token, then Holm activates (see Done).
        if let Some(ref act) = self.activation {
            let token = act.get_activation_token(&self.qh, self.surface.clone());
            if let Some(ref seat) = self.seat {
                let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
                token.set_serial(serial, seat);
            }
            token.set_surface(&self.surface);
            token.commit();
            let _ = self.conn.flush();
        }
    }

    fn begin_move_drag(&mut self) {
        if let (Some(top), Some(seat)) = (&self.xdg_toplevel, &self.seat) {
            let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
            top._move(seat, serial);
            let _ = self.conn.flush();
        }
    }

    fn begin_resize_drag(&mut self, edge: ResizeEdge) {
        if let (Some(top), Some(seat)) = (&self.xdg_toplevel, &self.seat) {
            use xdg_toplevel::ResizeEdge as E;
            let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
            let edge = match edge {
                ResizeEdge::Top => E::Top,
                ResizeEdge::Bottom => E::Bottom,
                ResizeEdge::Left => E::Left,
                ResizeEdge::Right => E::Right,
                ResizeEdge::TopLeft => E::TopLeft,
                ResizeEdge::TopRight => E::TopRight,
                ResizeEdge::BottomLeft => E::BottomLeft,
                ResizeEdge::BottomRight => E::BottomRight,
            };
            top.resize(seat, serial, edge);
            let _ = self.conn.flush();
        }
    }

    fn set_cursor(&mut self, cursor: CursorKind) {
        if let Some(ref dev) = self.cursor_shape_dev {
            // set_shape must carry the serial of the pointer's enter event.
            let serial = self.pointer_enter_serial.load(Ordering::Relaxed);
            let shape = match cursor {
                CursorKind::Default => CursorShape::Default,
                CursorKind::Pointer => CursorShape::Pointer,
                CursorKind::Text => CursorShape::Text,
                CursorKind::Move => CursorShape::Move,
                CursorKind::EwResize => CursorShape::EwResize,
                CursorKind::NsResize => CursorShape::NsResize,
                CursorKind::NwseResize => CursorShape::NwseResize,
                CursorKind::NeswResize => CursorShape::NeswResize,
                CursorKind::Grab => CursorShape::Grab,
                CursorKind::Grabbing => CursorShape::Grabbing,
                CursorKind::Crosshair => CursorShape::Crosshair,
            };
            dev.set_shape(serial, shape);
            let _ = self.conn.flush();
        }
    }

    fn set_allow_drop(&mut self, allow: bool) {
        self.spec.allow_drop = allow;
    }

    fn request_redraw(&mut self) {
        self.pending_events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(HostEvent::RedrawRequested(self.spec.role));
    }

    fn start_file_drag(&mut self, paths: &[PathBuf]) -> DragOutcome {
        let uris = encode_uri_list(paths);
        // Drop actions and the finish event need version 3.
        let (Some(mgr), Some(dev)) = (&self.data_device_mgr, &self.data_device) else {
            return DragOutcome::None;
        };
        if uris.is_empty() || mgr.version() < 3 {
            return DragOutcome::None;
        }
        // The drag's own queue, waited on here like the modal Win32 drag; the main queue keeps
        // its events until the loop runs again.
        let mut queue = self.conn.new_event_queue::<DragSource>();
        let source = mgr.create_data_source(&queue.handle(), ());
        source.offer("text/uri-list".to_string());
        source.set_actions(DndAction::Copy | DndAction::Move);
        let serial = *self.last_serial.lock().unwrap_or_else(|e| e.into_inner());
        dev.start_drag(Some(&source), &self.surface, None, serial);
        let mut drag = DragSource {
            uris: Arc::new(uris.into_bytes()),
            ..DragSource::default()
        };
        let mut dropped_at: Option<Instant> = None;
        let outcome = loop {
            if queue.dispatch_pending(&mut drag).is_err() {
                break DragOutcome::None;
            }
            if let Some(done) = drag.done {
                break done;
            }
            if drag.dropped {
                let at = *dropped_at.get_or_insert_with(Instant::now);
                // A target that never says it is done doesn't hold Holm for long.
                if at.elapsed() > Duration::from_secs(5) {
                    break drag.outcome();
                }
            }
            let _ = self.conn.flush();
            let Some(guard) = queue.prepare_read() else {
                continue;
            };
            let ready = {
                let fd = guard.connection_fd();
                let mut fds = [PollFd::new(&fd, PollFlags::IN)];
                let ts = Timespec { tv_sec: 0, tv_nsec: 100_000_000 };
                matches!(poll(&mut fds, Some(&ts)), Ok(n) if n > 0)
            };
            if ready {
                if let Err(err) = guard.read() {
                    let would_block = matches!(
                        err,
                        wayland_client::backend::WaylandError::Io(ref e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                    );
                    if !would_block {
                        break DragOutcome::None;
                    }
                }
            } else {
                drop(guard);
            }
        };
        source.destroy();
        let _ = self.conn.flush();
        outcome
    }

    fn close(&mut self) {
        if let Some(ref dec) = self.xdg_decoration {
            dec.destroy();
        }
        if let Some(ref top) = self.xdg_toplevel {
            top.destroy();
        }
        if let Some(ref xdg) = self.xdg_surface {
            xdg.destroy();
        }
        if let Some(ref layer) = self.layer_surface {
            layer.destroy();
        }
        if let Some(ref vp) = self.viewport {
            vp.destroy();
        }
        if let Some(ref fs) = self.fractional_scale {
            fs.destroy();
        }
        self.surface.destroy();
        let _ = self.conn.flush();
    }
}

impl WaylandWindow {
    /// Shows the scale-sized buffer at the logical size: a viewport, or an integer buffer scale.
    fn apply_scale(&self) {
        let (w, h) = self.size;
        match self.viewport {
            Some(ref vp) => vp.set_destination(w as i32, h as i32),
            None => self.surface.set_buffer_scale(self.scale.round().max(1.0) as i32),
        }
    }
}

pub struct WaylandSession {
    conn: WlConnection,
    qh: QueueHandle<WaylandDispatchState>,
    state: WaylandDispatchState,
    waker: HostWaker,
    clipboard: WaylandClipboard,
    linux_notch_platform: Option<Arc<LinuxNotchWindowPlatform>>,
    windows: HashMap<SurfaceRole, WaylandWindow>,
    pending_extra: Arc<Mutex<VecDeque<HostEvent>>>,
    quit: bool,
}

impl HostSession for WaylandSession {
    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.state.build_monitors()
    }

    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let compositor = self
            .state
            .compositor
            .as_ref()
            .ok_or_else(|| HostError::Window("wl_compositor unavailable".to_string()))?
            .clone();

        let role = spec.role;
        let surface = compositor.create_surface(&self.qh, role);
        let sid = surface.id().protocol_id();
        self.state.surface_roles.insert(sid, role);
        self.state
            .surface_sizes
            .insert(sid, (spec.width.max(1), spec.height.max(1)));
        let init_scale = self
            .primary_monitor()
            .map(|m| m.scale)
            .unwrap_or(1.0)
            .max(0.5);
        self.state.surface_scales.insert(sid, init_scale);

        let viewport = self
            .state
            .viewporter
            .as_ref()
            .map(|vp| vp.get_viewport(&surface, &self.qh, ()));
        let fractional_scale = self
            .state
            .fractional_scale_mgr
            .as_ref()
            .map(|fm| fm.get_fractional_scale(&surface, &self.qh, sid));

        let mut layer_surface = None;
        let mut output_origin = (0, 0);
        let mut xdg_surface = None;
        let mut xdg_toplevel = None;
        let mut xdg_decoration = None;

        match role {
            SurfaceRole::OverlayNotch | SurfaceRole::StreamBadge | SurfaceRole::ColorPickerOverlay => {
                let shell = self
                    .state
                    .layer_shell
                    .as_ref()
                    .ok_or(HostError::Unsupported("zwlr_layer_shell_v1 unavailable"))?;
                // Pin the surface to the output holding its position; margins are output-relative.
                let output = spec.position.and_then(|(x, y)| {
                    self.state.outputs.values().find(|o| {
                        (o.x..o.x + o.width).contains(&x) && (o.y..o.y + o.height).contains(&y)
                    })
                });
                if let Some(o) = output {
                    output_origin = (o.x, o.y);
                }
                let ls = shell.get_layer_surface(
                    &surface,
                    output.and_then(|o| o.wl_output.as_ref()),
                    Layer::Overlay,
                    "holm".to_string(),
                    &self.qh,
                    role,
                );
                if role == SurfaceRole::ColorPickerOverlay {
                    ls.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
                    ls.set_exclusive_zone(-1);
                    ls.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                } else {
                    if let Some((x, y)) = spec.position {
                        ls.set_anchor(Anchor::Top | Anchor::Left);
                        ls.set_margin(y - output_origin.1, 0, 0, x - output_origin.0);
                    } else {
                        ls.set_anchor(Anchor::Top);
                    }
                    ls.set_size(spec.width.max(1), spec.height.max(1));
                    ls.set_exclusive_zone(0);
                    ls.set_keyboard_interactivity(KeyboardInteractivity::None);
                }
                layer_surface = Some(ls);
            }
            SurfaceRole::HubWindow | SurfaceRole::StreamViewer | SurfaceRole::CallWindow => {
                let wm = self
                    .state
                    .xdg_wm_base
                    .as_ref()
                    .ok_or_else(|| HostError::Window("xdg_wm_base unavailable".to_string()))?;
                let xs = wm.get_xdg_surface(&surface, &self.qh, role);
                let top = xs.get_toplevel(&self.qh, role);
                top.set_app_id("holm".to_string());
                top.set_title(spec.title.clone());
                if let Some((mw, mh)) = spec.min_size {
                    top.set_min_size(mw as i32, mh as i32);
                }
                if spec.decorations
                    && let Some(ref mgr) = self.state.decoration_mgr
                {
                    let dec = mgr.get_toplevel_decoration(&top, &self.qh, ());
                    dec.set_mode(DecorationMode::ServerSide);
                    xdg_decoration = Some(dec);
                }
                xdg_surface = Some(xs);
                xdg_toplevel = Some(top);
            }
        }

        let size = (spec.width.max(1), spec.height.max(1));
        match viewport {
            Some(ref vp) => vp.set_destination(size.0 as i32, size.1 as i32),
            None => surface.set_buffer_scale(init_scale.round().max(1.0) as i32),
        }
        surface.commit();
        let _ = self.conn.flush();

        let display_ptr = NonNull::new(self.conn.backend().display_ptr().cast::<c_void>())
            .ok_or_else(|| HostError::Window("null wl_display pointer".to_string()))?;
        let surface_ptr = NonNull::new(surface.id().as_ptr().cast::<c_void>())
            .ok_or_else(|| HostError::Window("null wl_surface pointer".to_string()))?;
        let layer_ptr = layer_surface
            .as_ref()
            .and_then(|l| NonNull::new(l.id().as_ptr().cast::<c_void>()));
        let native = NativeWindow::wayland_from_ptrs(display_ptr, surface_ptr, layer_ptr);

        if let Some(ref platform) = self.linux_notch_platform {
            platform.register_wayland_surface(
                native,
                WaylandSurfaceEntry {
                    connection: self.conn.clone(),
                    compositor,
                    surface: surface.clone(),
                    layer_surface: layer_surface.clone(),
                },
            );
        }

        self.windows.insert(
            role,
            WaylandWindow {
                conn: self.conn.clone(),
                surface,
                layer_surface,
                xdg_surface,
                xdg_toplevel,
                xdg_decoration,
                viewport,
                fractional_scale,
                seat: self.state.seat.clone(),
                cursor_shape_dev: self.state.cursor_shape_dev.clone(),
                data_device_mgr: self.state.data_device_mgr.clone(),
                data_device: self.state.data_device.clone(),
                last_serial: Arc::clone(&self.state.last_serial),
                pointer_enter_serial: Arc::clone(&self.state.pointer_enter_serial),
                activation: self.state.activation.clone(),
                qh: self.qh.clone(),
                output_origin,
                native,
                spec,
                size,
                scale: init_scale,
                pending_events: Arc::clone(&self.pending_extra),
            },
        );

        Ok(native)
    }

    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }

    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }

    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(mut win) = self.windows.remove(&role) {
            let sid = win.surface.id().protocol_id();
            self.state.surface_roles.remove(&sid);
            self.state.surface_scales.remove(&sid);
            self.state.surface_sizes.remove(&sid);
            if let Some(ref platform) = self.linux_notch_platform {
                platform.unregister_wayland_surface(win.native);
            }
            win.close();
            self.state.events.push_back(HostEvent::Closed(role));
        }
    }

    fn clipboard(&self) -> &dyn HostClipboard {
        &self.clipboard
    }

    fn show_context_menu(
        &mut self,
        _role: SurfaceRole,
        _x: f64,
        _y: f64,
        _items: &[MenuItemSpec],
    ) -> bool {
        false
    }

    fn open_files(
        &mut self,
        _parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
        request: u64,
    ) {
        open_files_linux(
            options,
            request,
            Arc::clone(&self.pending_extra),
            self.waker.clone(),
        );
    }

    fn quit(&mut self) {
        self.quit = true;
        self.waker.wake();
    }
}

pub struct WaylandHostDriver {
    wake_fd: Arc<OwnedFd>,
    waker: HostWaker,
    queue: EventQueue<WaylandDispatchState>,
    session: WaylandSession,
}

impl WaylandHostDriver {
    pub fn connect(
        linux_notch_platform: Option<Arc<LinuxNotchWindowPlatform>>,
    ) -> Result<Self, HostError> {
        let conn = WlConnection::connect_to_env()
            .map_err(|e| HostError::Connection(format!("Wayland connect failed: {e}")))?;
        let mut queue: EventQueue<WaylandDispatchState> = conn.new_event_queue();
        let qh = queue.handle();
        let display = conn.display();
        let _registry = display.get_registry(&qh, ());

        let last_serial = Arc::new(Mutex::new(0u32));
        let pending_extra = Arc::new(Mutex::new(VecDeque::new()));
        let mut state = WaylandDispatchState::new(Arc::clone(&last_serial), Arc::clone(&pending_extra));
        let clip_shared = Arc::new(ClipboardShared {
            conn: conn.clone(),
            owned_text: Mutex::new(None),
            owned_png: Mutex::new(None),
            active_source: Mutex::new(None),
            current_offer: Mutex::new(None),
            offer_mimes: Mutex::new(Vec::new()),
        });
        state.clipboard_shared = Some(Arc::clone(&clip_shared));

        queue
            .roundtrip(&mut state)
            .map_err(|e| HostError::Connection(format!("Wayland roundtrip failed: {e}")))?;
        queue
            .roundtrip(&mut state)
            .map_err(|e| HostError::Connection(format!("Wayland roundtrip2 failed: {e}")))?;

        if state.layer_shell.is_none() {
            return Err(HostError::Unsupported("zwlr_layer_shell_v1 unavailable"));
        }

        let wake_fd = Arc::new(
            eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)
                .map_err(|e| HostError::Io(std::io::Error::from_raw_os_error(e.raw_os_error())))?,
        );
        let waker = HostWaker::new(Arc::new(EventFdWaker(Arc::clone(&wake_fd))));
        state.waker = Some(waker.clone());
        let clipboard = WaylandClipboard {
            shared: clip_shared,
            data_device_mgr: state.data_device_mgr.clone(),
            data_device: state.data_device.clone(),
            qh: qh.clone(),
            last_serial,
        };

        Ok(Self {
            wake_fd,
            waker: waker.clone(),
            queue,
            session: WaylandSession {
                conn,
                qh,
                state,
                waker,
                clipboard,
                linux_notch_platform,
                windows: HashMap::new(),
                pending_extra,
                quit: false,
            },
        })
    }
}

impl HostEventLoopDriver for WaylandHostDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Wayland
    }

    fn session(&self) -> &dyn HostSession {
        &self.session
    }

    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }

    fn waker(&self) -> HostWaker {
        self.waker.clone()
    }

    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        let mut dead = self.queue.dispatch_pending(&mut self.session.state).is_err();
        let _ = self.session.conn.flush();

        let has_pending = !self.session.state.events.is_empty()
            || !self
                .session
                .pending_extra
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();

        if !has_pending && !self.session.quit && !dead {
            // A held key wakes the loop for its next repeat.
            let repeat_wait = self
                .session
                .state
                .repeat
                .as_ref()
                .map(|r| r.next.saturating_duration_since(Instant::now()));
            let timeout = match (timeout, repeat_wait) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if let Some(guard) = self.session.conn.prepare_read() {
                let backend = self.session.conn.backend();
                let wl_fd = backend.poll_fd();
                let mut fds = [
                    PollFd::new(&wl_fd, PollFlags::IN),
                    PollFd::new(&self.wake_fd, PollFlags::IN),
                ];
                let ts = timeout.map(|d| Timespec {
                    tv_sec: d.as_secs() as i64,
                    tv_nsec: d.subsec_nanos() as i64,
                });
                let _ = poll(&mut fds, ts.as_ref());

                let wl_events = fds[0].revents();
                if wl_events.intersects(PollFlags::IN) {
                    if let Err(err) = guard.read() {
                        let would_block = matches!(
                            err,
                            wayland_client::backend::WaylandError::Io(ref e)
                                if e.kind() == std::io::ErrorKind::WouldBlock
                        );
                        dead |= !would_block;
                    }
                } else {
                    drop(guard);
                    dead |= wl_events.intersects(PollFlags::HUP | PollFlags::ERR);
                }
                if !fds[1].revents().is_empty() {
                    drain_eventfd(&self.wake_fd);
                    self.session.state.events.push_back(HostEvent::Wakeup);
                }
            }
            dead |= self.queue.dispatch_pending(&mut self.session.state).is_err();
        }
        if dead && !self.session.quit {
            // A dead socket polls readable forever; quit instead of spinning at 100% CPU.
            tracing::warn!("Wayland connection lost, quitting");
            self.session.quit = true;
        }

        let state = &mut self.session.state;
        if let Some(ref mut r) = state.repeat {
            let now = Instant::now();
            if now >= r.next {
                state.events.extend(r.events.iter().cloned());
                r.next = now + r.interval;
            }
        }

        while let Some(ev) = self.session.state.events.pop_front() {
            if let HostEvent::Resized {
                role,
                width,
                height,
                scale,
            } = ev
                && let Some(win) = self.session.windows.get_mut(&role)
            {
                win.size = (width, height);
                win.scale = scale;
                win.apply_scale();
            }
            out.push(ev);
        }
        let mut extra = self
            .session
            .pending_extra
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        while let Some(ev) = extra.pop_front() {
            out.push(ev);
        }
    }

    fn should_quit(&self) -> bool {
        self.session.quit
    }
}

/// Built-in US layout, used only when `libxkbcommon` cannot be loaded.
pub(crate) fn evdev_to_key(evdev: u32, uppercase: bool, shift: bool) -> (KeyCode, Option<String>) {
    let ch_case = |lo: char, up: char| -> (KeyCode, Option<String>) {
        let c = if uppercase { up } else { lo };
        (
            match lo {
                'a' => KeyCode::A,
                'c' => KeyCode::C,
                'v' => KeyCode::V,
                'x' => KeyCode::X,
                'y' => KeyCode::Y,
                'z' => KeyCode::Z,
                _ => KeyCode::Char(c),
            },
            Some(c.to_string()),
        )
    };
    let ch_sym = |norm: char, shifted: char| -> (KeyCode, Option<String>) {
        let c = if shift { shifted } else { norm };
        (KeyCode::Char(c), Some(c.to_string()))
    };

    match evdev {
        1 => (KeyCode::Escape, None),
        2 => ch_sym('1', '!'),
        3 => ch_sym('2', '@'),
        4 => ch_sym('3', '#'),
        5 => ch_sym('4', '$'),
        6 => ch_sym('5', '%'),
        7 => ch_sym('6', '^'),
        8 => ch_sym('7', '&'),
        9 => ch_sym('8', '*'),
        10 => ch_sym('9', '('),
        11 => ch_sym('0', ')'),
        12 => ch_sym('-', '_'),
        13 => ch_sym('=', '+'),
        14 => (KeyCode::Backspace, None),
        15 => (KeyCode::Tab, None),
        16 => ch_case('q', 'Q'),
        17 => ch_case('w', 'W'),
        18 => ch_case('e', 'E'),
        19 => ch_case('r', 'R'),
        20 => ch_case('t', 'T'),
        21 => ch_case('y', 'Y'),
        22 => ch_case('u', 'U'),
        23 => ch_case('i', 'I'),
        24 => ch_case('o', 'O'),
        25 => ch_case('p', 'P'),
        26 => ch_sym('[', '{'),
        27 => ch_sym(']', '}'),
        28 | 96 => (KeyCode::Enter, None),
        30 => ch_case('a', 'A'),
        31 => ch_case('s', 'S'),
        32 => ch_case('d', 'D'),
        33 => ch_case('f', 'F'),
        34 => ch_case('g', 'G'),
        35 => ch_case('h', 'H'),
        36 => ch_case('j', 'J'),
        37 => ch_case('k', 'K'),
        38 => ch_case('l', 'L'),
        39 => ch_sym(';', ':'),
        40 => ch_sym('\'', '"'),
        41 => ch_sym('`', '~'),
        43 => ch_sym('\\', '|'),
        44 => ch_case('z', 'Z'),
        45 => ch_case('x', 'X'),
        46 => ch_case('c', 'C'),
        47 => ch_case('v', 'V'),
        48 => ch_case('b', 'B'),
        49 => ch_case('n', 'N'),
        50 => ch_case('m', 'M'),
        51 => ch_sym(',', '<'),
        52 => ch_sym('.', '>'),
        53 => ch_sym('/', '?'),
        57 => (KeyCode::Space, Some(" ".to_string())),
        87 => (KeyCode::F11, None),
        102 => (KeyCode::Home, None),
        103 => (KeyCode::Up, None),
        105 => (KeyCode::Left, None),
        106 => (KeyCode::Right, None),
        107 => (KeyCode::End, None),
        108 => (KeyCode::Down, None),
        111 => (KeyCode::Delete, None),
        other => (KeyCode::Other(other), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evdev_pure_rust_keymap_covers_navigation_editing_and_ascii() {
        assert_eq!(evdev_to_key(1, false, false), (KeyCode::Escape, None));
        assert_eq!(evdev_to_key(14, false, false), (KeyCode::Backspace, None));
        assert_eq!(evdev_to_key(28, false, false), (KeyCode::Enter, None));
        assert_eq!(evdev_to_key(15, false, false), (KeyCode::Tab, None));
        assert_eq!(evdev_to_key(105, false, false), (KeyCode::Left, None));
        assert_eq!(evdev_to_key(106, false, false), (KeyCode::Right, None));
        assert_eq!(evdev_to_key(103, false, false), (KeyCode::Up, None));
        assert_eq!(evdev_to_key(108, false, false), (KeyCode::Down, None));
        assert_eq!(evdev_to_key(87, false, false), (KeyCode::F11, None));

        assert_eq!(
            evdev_to_key(30, false, false),
            (KeyCode::A, Some("a".to_string()))
        );
        assert_eq!(
            evdev_to_key(30, true, false),
            (KeyCode::A, Some("A".to_string()))
        );
        assert_eq!(
            evdev_to_key(2, false, true),
            (KeyCode::Char('!'), Some("!".to_string()))
        );
        assert_eq!(
            evdev_to_key(57, false, false),
            (KeyCode::Space, Some(" ".to_string()))
        );
    }

    #[test]
    fn read_pipe_returns_data_and_gives_up_on_a_silent_writer() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(b"file:///tmp/a\n").unwrap();
        drop(writer);
        assert_eq!(
            read_pipe(reader, Duration::from_secs(1)).as_deref(),
            Some(&b"file:///tmp/a\n"[..])
        );

        let (reader, _writer) = std::io::pipe().unwrap();
        let started = Instant::now();
        assert_eq!(read_pipe(reader, Duration::from_millis(50)), None);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}

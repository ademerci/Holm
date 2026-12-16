//! Chausey (2.9.1) end-to-end integration tests for Holm Hub, Settings, Overlays, and Notch:
//! 1. `SettingsLock`: lock overlay blocks navigation, `unlock_with_password` validates wrong vs
//!    right password to `pending_page`, and reopening Hub re-locks automatically.
//! 2. Hub `history` back stack (`BackClick`, `Alt+Left`) + `ToggleMaximize` restore bounds.
//! 3. `StartPage` 12 tools (`Search`, `Totp`, `Settings`), pointer tool drag reorder synced to
//!    `NotchWindow`, `CalculatorKeypad`/`CalculatorScientific` synced to Notch calculator, `"winter"`
//!    16 switches, and `"language"` restart banner + restart action.
//! 4. `TotpSettingsPage` + `QrSnipWindow` end-to-end flow (`OpenQrSnip` hides Hub, snip decodes
//!    synthetic QR BGRA capture -> `TotpStore`, closes overlay & restores Hub, syncs to Notch 2FA
//!    tool) + `ColorPickerPage` (`OpenColorPickerForTool` hides Hub, pick copies `#3A7AFE`, updates
//!    page swatch, restores Hub).
//! 5. `ShortcutWindow` modal (`DialogKind::Shortcut`) applying `Ctrl+Alt+K` -> `NotchWindow` and
//!    refreshing General help text, `HideNotch` hotkey toggle cycle, `ExpandedWidth` context menu
//!    width change, and `ClipboardReady` TOTP offer card -> `Add` -> `TotpStore`.

use std::collections::HashMap;
use std::future::ready;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::{
    DragOutcome, FilePickerOptions, HostBackendKind, HostClipboard, HostError, HostEvent,
    HostEventLoop, HostEventLoopDriver, HostSession, HostWaker, HostWindow, HostWindowSpec,
    MenuItemSpec, ScreenMonitorInfo,
};
use holm_app::qr::QrCode;
use holm_app::windows::notch::hot_key::HotKeyController;
use holm_app::windows::notch::totp::TOTP_GLYPH;
use holm_app::windows::settings::switches::{
    SettingKey, build_settings_groups_with_caps, build_start_page_switches,
};
use holm_app::windows::settings::{DialogKind, HubAction};
use holm_app::windows::{AppUiDispatcher, WindowRegistry};
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::settings_lock::SettingsLock;
use holm_core::winter::WinterFeature;
use holm_platform::{
    BoxFuture, HotKeyCombo, HotKeyModifiers, HotKeyPlatform, NativeWindow, PlatformServices,
    ScreenGrabber, ScreenImage, ScreenPlatform, Subscription, UnixIdentityPlatform,
};
use holm_ui::{
    CursorKind, KeyCode, Modifiers, NodeId, NodeKind, PointerButton, RenderBackend, Scene,
    SurfaceRole,
};
use tempfile::TempDir;

static INIT_READ_ONLY: Once = Once::new();
static TEST_DATA_LOCK: Mutex<()> = Mutex::new(());

struct IsolatedDataGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev_holm_data: Option<std::ffi::OsString>,
    temp_dir: TempDir,
}

impl IsolatedDataGuard {
    fn new() -> Self {
        INIT_READ_ONLY.call_once(|| {
            AppSettings::set_read_only(true);
        });
        let lock = TEST_DATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev_holm_data = std::env::var_os("HOLM_DATA");
        let temp_dir = TempDir::new().expect("create isolated HOLM_DATA dir");
        // SAFETY: serialized via TEST_DATA_LOCK across all tests in this binary.
        unsafe {
            std::env::set_var("HOLM_DATA", temp_dir.path());
        }
        Self {
            _lock: lock,
            prev_holm_data,
            temp_dir,
        }
    }

    fn path(&self) -> &Path {
        self.temp_dir.path()
    }
}

impl Drop for IsolatedDataGuard {
    fn drop(&mut self) {
        if let Some(ref prev) = self.prev_holm_data {
            // SAFETY: serialized via TEST_DATA_LOCK.
            unsafe {
                std::env::set_var("HOLM_DATA", prev);
            }
        } else {
            // SAFETY: serialized via TEST_DATA_LOCK.
            unsafe {
                std::env::remove_var("HOLM_DATA");
            }
        }
    }
}

struct SpyHostState {
    visibility: HashMap<SurfaceRole, bool>,
}

struct SpyWindow {
    role: SurfaceRole,
    size: (u32, u32),
    position: (i32, i32),
    scale: f64,
    visible: bool,
    shared: Arc<Mutex<SpyHostState>>,
}

impl HostWindow for SpyWindow {
    fn role(&self) -> SurfaceRole {
        self.role
    }
    fn native_window(&self) -> NativeWindow {
        NativeWindow::Headless
    }
    fn logical_size(&self) -> (u32, u32) {
        self.size
    }
    fn scale(&self) -> f64 {
        self.scale
    }
    fn set_title(&mut self, _title: &str) {}
    fn set_position(&mut self, x: i32, y: i32) {
        self.position = (x, y);
    }
    fn set_size(&mut self, width: u32, height: u32) {
        self.size = (width.max(1), height.max(1));
    }
    fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .visibility
            .insert(self.role, visible);
    }
    fn set_fullscreen(&mut self, _fullscreen: bool) {}
    fn activate(&mut self) {}
    fn begin_move_drag(&mut self) {}
    fn set_cursor(&mut self, _cursor: CursorKind) {}
    fn set_allow_drop(&mut self, _allow: bool) {}
    fn request_redraw(&mut self) {}
    fn start_file_drag(&mut self, _paths: &[PathBuf]) -> DragOutcome {
        DragOutcome::None
    }
    fn close(&mut self) {
        self.set_visible(false);
    }
}

struct SpySession {
    inner: HeadlessHostDriver,
    windows: HashMap<SurfaceRole, SpyWindow>,
    shared: Arc<Mutex<SpyHostState>>,
}

impl SpySession {
    fn new(shared: Arc<Mutex<SpyHostState>>) -> Self {
        Self {
            inner: HeadlessHostDriver::new(),
            windows: HashMap::new(),
            shared,
        }
    }
}

impl HostSession for SpySession {
    fn waker(&self) -> HostWaker {
        self.inner.session().waker()
    }
    fn monitors(&self) -> Vec<ScreenMonitorInfo> {
        self.inner.session().monitors()
    }
    fn create_window(&mut self, spec: HostWindowSpec) -> Result<NativeWindow, HostError> {
        let role = spec.role;
        let win = SpyWindow {
            role,
            size: (spec.width.max(1), spec.height.max(1)),
            position: spec.position.unwrap_or((0, 0)),
            scale: 1.0,
            visible: true,
            shared: Arc::clone(&self.shared),
        };
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .visibility
            .insert(role, true);
        self.windows.insert(role, win);
        self.inner.session_mut().create_window(spec)
    }
    fn window(&self, role: SurfaceRole) -> Option<&dyn HostWindow> {
        self.windows.get(&role).map(|w| w as &dyn HostWindow)
    }
    fn window_mut(&mut self, role: SurfaceRole) -> Option<&mut dyn HostWindow> {
        self.windows.get_mut(&role).map(|w| w as &mut dyn HostWindow)
    }
    fn close_window(&mut self, role: SurfaceRole) {
        if let Some(mut w) = self.windows.remove(&role) {
            w.close();
        }
        self.inner.session_mut().close_window(role);
    }
    fn clipboard(&self) -> &dyn HostClipboard {
        self.inner.session().clipboard()
    }
    fn show_context_menu(
        &mut self,
        role: SurfaceRole,
        x: f64,
        y: f64,
        items: &[MenuItemSpec],
    ) -> bool {
        self.inner
            .session_mut()
            .show_context_menu(role, x, y, items)
    }
    fn open_files(
        &mut self,
        parent: Option<SurfaceRole>,
        options: &FilePickerOptions,
    ) -> Vec<PathBuf> {
        self.inner.session_mut().open_files(parent, options)
    }
    fn quit(&mut self) {
        self.inner.session_mut().quit();
    }
}

struct SpyDriver {
    session: SpySession,
}

impl SpyDriver {
    fn new(shared: Arc<Mutex<SpyHostState>>) -> Self {
        Self {
            session: SpySession::new(shared),
        }
    }
}

impl HostEventLoopDriver for SpyDriver {
    fn backend_kind(&self) -> HostBackendKind {
        HostBackendKind::Headless
    }
    fn session(&self) -> &dyn HostSession {
        &self.session
    }
    fn session_mut(&mut self) -> &mut dyn HostSession {
        &mut self.session
    }
    fn waker(&self) -> HostWaker {
        self.session.inner.waker()
    }
    fn wait_and_drain(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        self.session.inner.wait_and_drain(timeout, out);
    }
    fn should_quit(&self) -> bool {
        self.session.inner.should_quit()
    }
}

struct MockScreen {
    image: ScreenImage,
}

impl ScreenPlatform for MockScreen {
    fn capture_async(
        &self,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) -> BoxFuture<'_, Option<ScreenImage>> {
        Box::pin(ready(Some(self.image.clone())))
    }

    fn can_read_text(&self) -> bool {
        false
    }

    fn read_text_async(&self, _path: &Path) -> BoxFuture<'_, Option<String>> {
        Box::pin(ready(None))
    }

    fn open_grabber(
        &self,
        _x: i32,
        _y: i32,
        _area_width: i32,
        _area_height: i32,
        _width: i32,
        _height: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        None
    }

    fn hide_from_capture(&self, _window: NativeWindow, _hide: bool) -> bool {
        true
    }
}

#[derive(Default)]
struct MockHotKey {
    cb: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    registered: Mutex<Vec<HotKeyCombo>>,
    fail_next: Mutex<bool>,
}

impl MockHotKey {
    fn press(&self) {
        if let Some(cb) = self.cb.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            cb();
        }
    }

    fn last_registered(&self) -> Option<HotKeyCombo> {
        self.registered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last()
            .cloned()
    }
}

impl HotKeyPlatform for MockHotKey {
    fn subscribe_pressed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        *self.cb.lock().unwrap_or_else(|e| e.into_inner()) = Some(cb);
        Subscription::empty()
    }

    fn start(&self) -> bool {
        self.start_with(None)
    }

    fn start_with(&self, combo: Option<&HotKeyCombo>) -> bool {
        let mut fail = self.fail_next.lock().unwrap_or_else(|e| e.into_inner());
        if *fail {
            *fail = false;
            return false;
        }
        self.registered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(combo.cloned().unwrap_or_default());
        true
    }

    fn stop(&self) {}
}

fn make_test_env(
    settings: AppSettings,
    mut platform: PlatformServices,
    data_dir: &Path,
) -> (HostEventLoop, WindowRegistry, Arc<Mutex<SpyHostState>>) {
    platform.identity = Arc::new(UnixIdentityPlatform::new(data_dir));
    let spy = Arc::new(Mutex::new(SpyHostState {
        visibility: HashMap::new(),
    }));
    let ev_loop = HostEventLoop::new(Box::new(SpyDriver::new(Arc::clone(&spy))));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut reg = WindowRegistry::new(RenderBackend::ForceCpu, platform, dispatcher, settings, 0);
    reg.set_backend_kind(HostBackendKind::Headless);
    (ev_loop, reg, spy)
}

fn layout_surface(reg: &mut WindowRegistry, role: SurfaceRole) {
    let w = reg
        .engine
        .surfaces
        .get(&role)
        .map(|s| (s.width.max(1) as f32) / (s.scale.max(0.5) as f32))
        .unwrap_or(980.0);
    let h = reg
        .engine
        .surfaces
        .get(&role)
        .map(|s| (s.height.max(1) as f32) / (s.scale.max(0.5) as f32))
        .unwrap_or(740.0);
    if let Some(surf) = reg.engine.surfaces.get_mut(&role) {
        surf.scene.layout(w, h, &mut reg.engine.text_engine);
    }
}

fn node_center(scene: &Scene, id: NodeId) -> (f64, f64) {
    let r = scene
        .nodes
        .get(id)
        .expect("node exists in scene")
        .window_rect;
    (
        f64::from(r.x + r.width * 0.5),
        f64::from(r.y + r.height * 0.5),
    )
}

fn scroll_into_view(reg: &mut WindowRegistry, role: SurfaceRole, target: NodeId) {
    layout_surface(reg, role);
    let Some(surf) = reg.engine.surfaces.get_mut(&role) else {
        return;
    };
    let mut cur = surf.scene.nodes.get(target).and_then(|n| n.parent);
    let mut scroll_id = None;
    while let Some(pid) = cur {
        if let Some(n) = surf.scene.nodes.get(pid) {
            if matches!(n.kind, NodeKind::ScrollView(_)) {
                scroll_id = Some(pid);
                break;
            }
            cur = n.parent;
        } else {
            break;
        }
    }
    if let Some(sid) = scroll_id {
        let s_rect = surf.scene.nodes.get(sid).unwrap().window_rect;
        let t_rect = surf.scene.nodes.get(target).unwrap().window_rect;
        let cur_off = match &surf.scene.nodes.get(sid).unwrap().kind {
            NodeKind::ScrollView(sv) => sv.offset_y,
            _ => 0.0,
        };
        let target_top = (t_rect.y - s_rect.y) + cur_off;
        let next_off = (target_top - s_rect.height * 0.4).max(0.0);
        surf.scene.set_scroll_offset(sid, 0.0, next_off);
        layout_surface(reg, role);
    }
}

fn click_node(
    reg: &mut WindowRegistry,
    session: &mut dyn HostSession,
    role: SurfaceRole,
    id: NodeId,
    now_s: f64,
) {
    scroll_into_view(reg, role, id);
    let (x, y) = {
        let sc = reg.engine.scene(role).expect("scene exists");
        node_center(sc, id)
    };
    reg.handle_event(
        session,
        HostEvent::PointerDown {
            role,
            x,
            y,
            button: PointerButton::Left,
            click_count: 1,
        },
        now_s,
    );
    reg.handle_event(
        session,
        HostEvent::PointerUp {
            role,
            x,
            y,
            button: PointerButton::Left,
        },
        now_s + 0.01,
    );
    reg.step_frame_with_session(Some(session), now_s + 0.02);
}

fn find_text_node(scene: &Scene, root: NodeId, needle: &str) -> Option<NodeId> {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(node) = scene.nodes.get(id) else {
            continue;
        };
        if let NodeKind::Text(t) = &node.kind
            && (t.text == needle || t.text.contains(needle))
        {
            return Some(id);
        }
        for &ch in node.children.iter().rev() {
            stack.push(ch);
        }
    }
    None
}

fn find_icon_node(scene: &Scene, root: NodeId, codepoint: char) -> Option<NodeId> {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(node) = scene.nodes.get(id) else {
            continue;
        };
        if let NodeKind::Icon { codepoint: ch, .. } = node.kind
            && ch == codepoint
        {
            return Some(id);
        }
        for &ch in node.children.iter().rev() {
            stack.push(ch);
        }
    }
    None
}

fn make_qr_and_color_screen(otpauth_uri: &str) -> ScreenImage {
    let width: usize = 1920;
    let height: usize = 1080;
    let mut bgra = vec![0u8; width * height * 4];
    // Fill entire background with solid #3A7AFE -> BGRA [0xFE, 0x7A, 0x3A, 0xFF]
    for px in bgra.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[0xFE, 0x7A, 0x3A, 0xFF]);
    }
    // Render crisp 240x240 QR code at (100, 100)
    let qr = QrCode::encode_str(otpauth_uri).expect("encode otpauth QR");
    let (qw, qh, rgba) = qr.to_rgba(240, 4, [0, 0, 0, 255], [255, 255, 255, 255]);
    let ox = 100usize;
    let oy = 100usize;
    for y in 0..qh as usize {
        for x in 0..qw as usize {
            let src = (y * qw as usize + x) * 4;
            let dst = ((oy + y) * width + (ox + x)) * 4;
            bgra[dst] = rgba[src + 2];
            bgra[dst + 1] = rgba[src + 1];
            bgra[dst + 2] = rgba[src];
            bgra[dst + 3] = 0xFF;
        }
    }
    ScreenImage {
        width: width as i32,
        height: height as i32,
        bgra,
    }
}

// ---------------------------------------------------------------------------
// 1. SettingsLock: Block Navigation, Verify Wrong/Right Password, Re-lock
// ---------------------------------------------------------------------------

#[test]
fn settings_lock_blocks_navigation_unlocks_to_pending_page_and_relocks_on_reopen() {
    let iso = IsolatedDataGuard::new();
    let hash = SettingsLock::hash("chausey-42").expect("hash settings lock");
    let settings = AppSettings {
        settings_lock_enabled: true,
        settings_lock_hash: Some(hash),
        ..Default::default()
    };
    let (mut ev_loop, mut reg, _) = make_test_env(settings, PlatformServices::none(), iso.path());

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("open_settings while locked");

    {
        let hub = reg.hub.as_mut().unwrap();
        assert!(hub.locked, "Hub must open locked when settings lock is enabled");
        assert_eq!(hub.current_page, "");
        assert_eq!(hub.pending_page.as_deref(), Some("general"));

        // Attempting navigation while locked records pending_page instead of switching immediately
        hub.navigate(
            &mut reg.engine,
            "updates",
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            1.0,
        );
        assert!(hub.locked);
        assert_eq!(hub.current_page, "");
        assert_eq!(hub.pending_page.as_deref(), Some("updates"));

        // Wrong password keeps Hub locked and displays error
        assert!(!hub.unlock_with_password(
            &mut reg.engine,
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            "wrong-pass",
            1.1,
        ));
        assert!(hub.locked);
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        assert!(
            find_text_node(sc, sc.root, "Incorrect password.").is_some(),
            "Incorrect password error must show on lock overlay"
        );

        // Right password unlocks Hub and navigates to pending_page ("updates")
        assert!(hub.unlock_with_password(
            &mut reg.engine,
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            "chausey-42",
            1.2,
        ));
        assert!(!hub.locked);
        assert!(hub.pending_page.is_none());
        assert_eq!(hub.current_page, "updates");
    }

    // Closing and reopening Hub re-locks automatically
    reg.close_surface(ev_loop.session_mut(), SurfaceRole::HubWindow);
    reg.open_settings(ev_loop.session_mut(), Some("winter"))
        .expect("reopen Hub");
    let hub = reg.hub.as_ref().unwrap();
    assert!(hub.locked, "reopening Hub must lock again");
    assert_eq!(hub.current_page, "");
    assert_eq!(hub.pending_page.as_deref(), Some("winter"));
}

// ---------------------------------------------------------------------------
// 2. Hub Back Stack (`BackClick`, `Alt+Left`) & Maximize/Restore Bounds
// ---------------------------------------------------------------------------

#[test]
fn hub_history_back_stack_alt_left_and_maximize_restore_bounds() {
    let iso = IsolatedDataGuard::new();
    let (mut ev_loop, mut reg, _) =
        make_test_env(AppSettings::default(), PlatformServices::none(), iso.path());

    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("open_settings(general)");
    {
        let hub = reg.hub.as_mut().unwrap();
        hub.navigate(
            &mut reg.engine,
            "winter",
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            1.0,
        );
        hub.navigate(
            &mut reg.engine,
            "totp",
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            1.1,
        );
        assert_eq!(hub.current_page, "totp");
        assert_eq!(hub.history, vec!["general".to_string(), "winter".to_string()]);
    }

    // Click Back button -> pops "winter"
    let back_btn = reg.hub.as_ref().unwrap().back_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        back_btn,
        1.2,
    );
    {
        let hub = reg.hub.as_ref().unwrap();
        assert_eq!(hub.current_page, "winter");
        assert_eq!(hub.history, vec!["general".to_string()]);
    }

    // Alt+Left keyboard shortcut -> pops "general"
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Left,
            modifiers: Modifiers::ALT,
        },
        1.3,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.35);
    {
        let hub = reg.hub.as_ref().unwrap();
        assert_eq!(hub.current_page, "general");
        assert!(hub.history.is_empty());
    }

    // Maximize via button -> fills 1920x1040 work area & saves normal_bounds; second click restores
    let initial_size = ev_loop
        .session()
        .window(SurfaceRole::HubWindow)
        .unwrap()
        .logical_size();
    assert_eq!(initial_size, (980, 740));

    let max_btn = reg.hub.as_ref().unwrap().maximize_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        max_btn,
        1.4,
    );
    assert!(reg.hub.as_ref().unwrap().maximized);
    assert_eq!(
        ev_loop
            .session()
            .window(SurfaceRole::HubWindow)
            .unwrap()
            .logical_size(),
        (1920, 1040)
    );
    assert_eq!(
        reg.hub
            .as_ref()
            .unwrap()
            .normal_bounds
            .map(|(_, _, w, h)| (w, h)),
        Some((980, 740))
    );

    let max_btn = reg.hub.as_ref().unwrap().maximize_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        max_btn,
        1.6,
    );
    assert!(!reg.hub.as_ref().unwrap().maximized);
    assert!(reg.hub.as_ref().unwrap().normal_bounds.is_none());
    assert_eq!(
        ev_loop
            .session()
            .window(SurfaceRole::HubWindow)
            .unwrap()
            .logical_size(),
        (980, 740)
    );
}

// ---------------------------------------------------------------------------
// 3. StartPage 12 Tools + Drag Reorder, Calc Keypad, Winter 16, Language
// ---------------------------------------------------------------------------

#[test]
fn start_page_12_tools_drag_reorder_calc_keypad_winter_16_and_language_restart() {
    let iso = IsolatedDataGuard::new();
    assert_eq!(HomeLayout::USUAL_TOOLS.len(), 12);
    for expected in [HomeLayout::SEARCH, HomeLayout::TOTP, HomeLayout::SETTINGS] {
        assert!(HomeLayout::USUAL_TOOLS.contains(&expected));
    }

    let groups = build_settings_groups_with_caps(false, false, false);
    let winter_group = groups
        .iter()
        .find(|g| g.id == "winter")
        .expect("winter group present");
    assert_eq!(
        winter_group.switches.len(),
        16,
        "Winter group must contain 16 switches (sidebar hat + 15 features)"
    );
    assert_eq!(build_start_page_switches().len(), 5);

    let (mut ev_loop, mut reg, _) =
        make_test_env(AppSettings::default(), PlatformServices::none(), iso.path());
    reg.open_notch(ev_loop.session_mut()).expect("open_notch");
    reg.open_settings(ev_loop.session_mut(), Some("start"))
        .expect("open_settings(start)");

    // Locate Notes (slot 0) and 2FA (slot 5) 30x30 tool chips in StartPage and drag 2FA to index 0
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let (notes_x, totp_cx, totp_cy) = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let sp_root = reg.hub.as_ref().unwrap().start_page.as_ref().unwrap().root;
        let notes_icon = find_icon_node(sc, sp_root, '\u{E70B}').expect("Notes chip icon");
        let totp_icon = find_icon_node(sc, sp_root, TOTP_GLYPH).expect("2FA chip icon");
        let notes_chip = sc.nodes.get(notes_icon).unwrap().parent.unwrap();
        let totp_chip = sc.nodes.get(totp_icon).unwrap().parent.unwrap();
        let notes_rect = sc.nodes.get(notes_chip).unwrap().window_rect;
        let totp_rect = sc.nodes.get(totp_chip).unwrap().window_rect;
        assert!((notes_rect.width - 30.0).abs() <= 0.5);
        assert!((totp_rect.width - 30.0).abs() <= 0.5);
        (
            f64::from(notes_rect.x + 2.0),
            f64::from(totp_rect.x + totp_rect.width * 0.5),
            f64::from(totp_rect.y + totp_rect.height * 0.5),
        )
    };

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::HubWindow,
            x: totp_cx,
            y: totp_cy,
            button: PointerButton::Left,
            click_count: 1,
        },
        1.0,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.02);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::HubWindow,
            x: notes_x,
            y: totp_cy,
        },
        1.04,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.06);
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::HubWindow,
            x: notes_x,
            y: totp_cy,
            button: PointerButton::Left,
        },
        1.08,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.10);

    let reordered = HomeLayout::read(&reg.state.settings);
    assert_eq!(
        reordered.tool_order.first().map(String::as_str),
        Some(HomeLayout::TOTP),
        "dragging 2FA chip left of Notes must move TOTP to first position: {:?}",
        reordered.tool_order
    );
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .tools
            .tool_buttons
            .first()
            .map(|(id, _, _)| id.as_str()),
        Some(HomeLayout::TOTP),
        "Notch toolbar must sync reordered TOTP tool immediately"
    );

    // Click "Calculator keypad" & "Scientific calculator" on StartPage + Winter LIGHTS switch -> live sync
    let calc_kp_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let sp_root = reg.hub.as_ref().unwrap().start_page.as_ref().unwrap().root;
        find_text_node(sc, sp_root, "Calculator keypad").expect("Calculator keypad switch")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        calc_kp_node,
        1.15,
    );
    let calc_sci_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let sp_root = reg.hub.as_ref().unwrap().start_page.as_ref().unwrap().root;
        find_text_node(sc, sp_root, "Scientific calculator").expect("Scientific calculator switch")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        calc_sci_node,
        1.20,
    );

    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches
            .set_draft(SettingKey::WinterFeature(WinterFeature::LIGHTS), false, false, 1.25);
        hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 1.25);
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.30);

    assert!(reg.state.settings.calculator_keypad);
    assert!(reg.state.settings.calculator_scientific);
    assert_eq!(
        reg.state.settings.winter_features & WinterFeature::LIGHTS.0,
        0,
        "toggling Winter LIGHTS off must clear LIGHTS bit"
    );

    // Activate Calculator tool in Notch -> keypad & scientific panel become visible
    {
        let notch = reg.notch.as_mut().unwrap();
        notch.hovered = true;
        notch.expanded_request = true;
    }
    reg.apply_notch_state(Some(ev_loop.session_mut()), false, 1.32);
    for i in 1..=30 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.32 + (i as f64) * 0.02);
    }
    let calc_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .tools
        .tool_buttons
        .iter()
        .find(|(id, _, _)| id == HomeLayout::CALCULATOR)
        .map(|(_, id, _)| *id)
        .expect("Calculator tool button");
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        calc_btn,
        1.95,
    );
    assert_eq!(
        reg.state.active_tool,
        holm_app::state::ActiveTool::Calculator,
        "clicking Calculator tool button must activate Calculator tool"
    );
    let notch = reg.notch.as_ref().unwrap();
    let sc = reg.engine.scene(SurfaceRole::OverlayNotch).unwrap();
    assert!(
        sc.nodes
            .get(notch.tools.calc_extra.keypad_panel)
            .unwrap()
            .visible
    );
    assert!(
        sc.nodes
            .get(notch.tools.calc_extra.keypad_scientific)
            .unwrap()
            .visible
    );

    // Language page: pick Deutsch -> reveals Restart Holm banner -> click Restart produces RestartApp
    reg.open_settings(ev_loop.session_mut(), Some("language"))
        .expect("open language page");
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let de_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let lp_root = reg
            .hub
            .as_ref()
            .unwrap()
            .language_page
            .as_ref()
            .unwrap()
            .root;
        find_text_node(sc, lp_root, "Deutsch").expect("Deutsch row")
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        de_node,
        2.00,
    );
    assert_eq!(reg.state.settings.language, "de");
    assert!(
        reg.hub
            .as_ref()
            .unwrap()
            .language_page
            .as_ref()
            .unwrap()
            .restart_visible
    );

    // Find Restart button right next to "Restart Holm to apply this change."
    let restart_btn_node = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let lp_root = reg
            .hub
            .as_ref()
            .unwrap()
            .language_page
            .as_ref()
            .unwrap()
            .root;
        let banner_txt =
            find_text_node(sc, lp_root, "Restart Holm to apply this change.").unwrap();
        let banner = sc.nodes.get(banner_txt).unwrap().parent.unwrap();
        sc.nodes.get(banner).unwrap().children[1]
    };
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let (rx, ry) = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        node_center(sc, restart_btn_node)
    };
    reg.engine.dispatch_pointer_down(
        SurfaceRole::HubWindow,
        rx as f32,
        ry as f32,
        PointerButton::Left,
    );
    reg.engine.dispatch_pointer_up(
        SurfaceRole::HubWindow,
        rx as f32,
        ry as f32,
        PointerButton::Left,
    );
    // Verify hub.step() emits HubAction::RestartApp (without spawning a child test binary)
    let actions = {
        let mut hub = reg.hub.take().unwrap();
        let acts = hub.step(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            Some(ev_loop.session().clipboard()),
            None,
            reg.dispatcher.clone(),
            None,
            false,
            false,
            2.12,
        );
        reg.hub = Some(hub);
        acts
    };
    assert!(actions.iter().any(|a| matches!(a, HubAction::RestartApp)));
}

#[test]
fn settings_lock_checks_the_password_on_a_worker_and_step_unlocks() {
    let iso = IsolatedDataGuard::new();
    let hash = SettingsLock::hash("chausey-42").expect("hash settings lock");
    let settings = AppSettings {
        settings_lock_enabled: true,
        settings_lock_hash: Some(hash),
        ..Default::default()
    };
    let (mut ev_loop, mut reg, _) = make_test_env(settings, PlatformServices::none(), iso.path());
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("open_settings while locked");

    let mut hub = reg.hub.take().unwrap();
    hub.begin_unlock(
        &mut reg.engine,
        &reg.state.settings,
        reg.dispatcher.clone(),
        "chausey-42".to_string(),
    );
    assert!(hub.locked, "the answer comes from the worker, not from the call");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while hub.locked && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
        hub.step(
            &mut reg.engine,
            &mut reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            Some(ev_loop.session().clipboard()),
            None,
            reg.dispatcher.clone(),
            None,
            false,
            false,
            1.5,
        );
    }
    assert!(!hub.locked);
    assert_eq!(hub.current_page, "general");
    reg.hub = Some(hub);
}

// ---------------------------------------------------------------------------
// 4. TotpSettingsPage + QrSnipWindow & ColorPickerPage End-to-End
// ---------------------------------------------------------------------------

#[test]
fn totp_settings_and_qr_snip_plus_color_picker_page_end_to_end() {
    let iso = IsolatedDataGuard::new();
    let otpauth = "otpauth://totp/Acme:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Acme";
    let mut platform = PlatformServices::none();
    platform.screen = Arc::new(MockScreen {
        image: make_qr_and_color_screen(otpauth),
    });

    let (mut ev_loop, mut reg, spy) = make_test_env(AppSettings::default(), platform, iso.path());
    reg.open_notch(ev_loop.session_mut()).expect("open_notch");
    reg.open_settings(ev_loop.session_mut(), Some("totp"))
        .expect("open_settings(totp)");

    // Click "Scan QR on screen" -> hides Hub, captures synthetic BGRA, opens QrSnipWindow
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let scan_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let tp_root = reg
            .hub
            .as_ref()
            .unwrap()
            .totp_page
            .as_ref()
            .unwrap()
            .root;
        let lbl = find_text_node(sc, tp_root, "Scan QR on screen").expect("Scan QR button");
        sc.nodes.get(lbl).unwrap().parent.unwrap()
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        scan_btn,
        1.0,
    );

    assert!(reg.qr_snip.is_some(), "QrSnipWindow must open on overlay");
    assert!(reg.color_picker.is_none());
    assert_eq!(
        spy.lock().unwrap().visibility.get(&SurfaceRole::HubWindow).copied(),
        Some(false),
        "Hub must hide while QrSnip overlay is active"
    );

    // Drag snip rectangle over (90,90)..(350,350) containing our 240x240 QR code at (100,100)
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::ColorPickerOverlay,
            x: 90.0,
            y: 90.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        1.1,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::ColorPickerOverlay,
            x: 350.0,
            y: 350.0,
        },
        1.12,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerUp {
            role: SurfaceRole::ColorPickerOverlay,
            x: 350.0,
            y: 350.0,
            button: PointerButton::Left,
        },
        1.14,
    );
    // The QR code is read on a worker thread: step until its answer arrives.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut t = 1.16;
    while reg.qr_snip.is_some() && std::time::Instant::now() < deadline {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), t);
        t += 0.02;
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(reg.qr_snip.is_none(), "QrSnip overlay must close after snip");
    assert_eq!(
        spy.lock().unwrap().visibility.get(&SurfaceRole::HubWindow).copied(),
        Some(true),
        "Hub must restore visibility after QR snip completes"
    );

    let store_entries = reg
        .hub
        .as_ref()
        .unwrap()
        .totp_page
        .as_ref()
        .unwrap()
        .store
        .active();
    assert_eq!(store_entries.len(), 1);
    assert_eq!(store_entries[0].title, "Acme");
    assert_eq!(store_entries[0].account.as_deref(), Some("alice@example.com"));
    // Shared Arc<TotpStore> means NotchWindow TotpController sees it right away
    assert_eq!(
        reg.notch.as_ref().unwrap().tools.totp.store.active().len(),
        1
    );

    // Navigate to Color picker page -> click "Pick a color" -> hides Hub -> picks #3A7AFE -> restores Hub
    {
        let hub = reg.hub.as_mut().unwrap();
        hub.navigate(
            &mut reg.engine,
            "color",
            &reg.state.settings,
            &reg.platform,
            &mut *reg.sharing,
            &mut *reg.account,
            None,
            1.2,
        );
    }
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let pick_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let cp_root = reg
            .hub
            .as_ref()
            .unwrap()
            .color_page
            .as_ref()
            .unwrap()
            .root;
        let lbl = find_text_node(sc, cp_root, "Pick a color").expect("Pick a color button");
        sc.nodes.get(lbl).unwrap().parent.unwrap()
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        pick_btn,
        1.3,
    );

    assert!(reg.color_picker.is_some(), "ColorPickerWindow must open");
    assert_eq!(
        spy.lock().unwrap().visibility.get(&SurfaceRole::HubWindow).copied(),
        Some(false),
        "Hub must hide during tool color pick"
    );

    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerMove {
            role: SurfaceRole::ColorPickerOverlay,
            x: 10.0,
            y: 10.0,
        },
        1.32,
    );
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::PointerDown {
            role: SurfaceRole::ColorPickerOverlay,
            x: 10.0,
            y: 10.0,
            button: PointerButton::Left,
            click_count: 1,
        },
        1.34,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.36);

    assert!(reg.color_picker.is_none());
    assert_eq!(
        spy.lock().unwrap().visibility.get(&SurfaceRole::HubWindow).copied(),
        Some(true)
    );
    assert_eq!(
        ev_loop.session().clipboard().read_text().as_deref(),
        Some("#3A7AFE")
    );
    assert_eq!(
        reg.hub
            .as_ref()
            .unwrap()
            .color_page
            .as_ref()
            .unwrap()
            .picked_hex
            .as_deref(),
        Some("#3A7AFE")
    );
}

// ---------------------------------------------------------------------------
// 5. Shortcut Modal + HideNotch Hotkey + ExpandedWidth + Clipboard TOTP Offer
// ---------------------------------------------------------------------------

#[test]
fn shortcut_modal_hide_notch_hotkey_expanded_width_and_clipboard_totp_offer() {
    let iso = IsolatedDataGuard::new();
    let mock_hk = Arc::new(MockHotKey::default());
    let mut platform = PlatformServices::none();
    platform.hot_key = Arc::clone(&mock_hk) as Arc<dyn HotKeyPlatform>;

    let (mut ev_loop, mut reg, _) = make_test_env(AppSettings::default(), platform, iso.path());
    reg.open_notch(ev_loop.session_mut()).expect("open_notch");
    reg.open_settings(ev_loop.session_mut(), Some("general"))
        .expect("open_settings(general)");

    // Click "Change…" button on HotKey switch row -> opens Shortcut modal
    layout_surface(&mut reg, SurfaceRole::HubWindow);
    let change_btn = {
        let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
        let lbl = find_text_node(sc, sc.root, "Change…").expect("Change shortcut button");
        sc.nodes.get(lbl).unwrap().parent.unwrap()
    };
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::HubWindow,
        change_btn,
        1.0,
    );
    assert_eq!(reg.hub.as_ref().unwrap().dialog_open, Some(DialogKind::Shortcut));
    assert!(reg.hub.as_ref().unwrap().shortcut_dialog.is_some());

    // Press Ctrl+Alt+K in Shortcut modal -> saves shortcut, registers on Notch, refreshes help text
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::KeyDown {
            role: SurfaceRole::HubWindow,
            key: KeyCode::Char('k'),
            modifiers: Modifiers::CTRL | Modifiers::ALT,
        },
        1.1,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.12);

    assert!(reg.hub.as_ref().unwrap().dialog_open.is_none());
    let expected_combo = HotKeyCombo::new(HotKeyModifiers::CTRL | HotKeyModifiers::ALT, "K");
    assert_eq!(HotKeyController::shortcut(&reg.state.settings), expected_combo);
    assert_eq!(mock_hk.last_registered(), Some(expected_combo));
    let sc = reg.engine.scene(SurfaceRole::HubWindow).unwrap();
    assert!(
        find_text_node(sc, sc.root, "Press Ctrl+Alt+K anywhere to open or close the notch.")
            .is_some(),
        "General hotkey help text must refresh with new Ctrl+Alt+K shortcut"
    );

    // Enable HideNotch -> notch hides, pressing registered hotkey shows it
    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches.set_draft(SettingKey::HideNotch, true, false, 1.2);
        hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 1.2);
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.25);
    assert!(reg.state.settings.hide_notch);
    assert!(reg.notch.as_ref().unwrap().hot_key.hidden_by_choice(&reg.state.settings));

    mock_hk.press();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.3);
    assert!(reg.notch.as_ref().unwrap().hot_key.shown_by_shortcut);
    assert!(reg.notch.as_ref().unwrap().hot_key.window_visible);
    assert!(reg.notch.as_ref().unwrap().expanded_request);

    // Pressing hotkey again collapses & returns control; then disable HideNotch before ClipboardReady
    mock_hk.press();
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.32);
    assert!(!reg.notch.as_ref().unwrap().expanded_request);
    {
        let mut hub = reg.hub.take().unwrap();
        hub.switches.set_draft(SettingKey::HideNotch, false, false, 1.35);
        hub.apply_changes(&mut reg.engine, &mut reg.state.settings, &reg.platform, 1.35);
        reg.hub = Some(hub);
    }
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.36);

    // ExpandedWidth via context menu updates settings & notch inputs
    reg.handle_event(
        ev_loop.session_mut(),
        HostEvent::MenuSelected {
            role: SurfaceRole::OverlayNotch,
            id: "expanded_width_620".to_string(),
        },
        1.4,
    );
    reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.42);
    assert_eq!(reg.state.settings.expanded_width, 620.0);
    assert_eq!(reg.state.inputs.expanded_width, 620.0);

    // ClipboardReady with otpauth:// link -> surfaces TOTP task card -> click "Add" -> stored
    ev_loop.session_mut().clipboard().set_text(
        "otpauth://totp/GitHub:dev@example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
    );
    reg.handle_event(ev_loop.session_mut(), HostEvent::ClipboardReady, 1.5);
    assert_eq!(
        reg.notch
            .as_ref()
            .unwrap()
            .notify
            .active_task_tag(),
        Some("totp-import")
    );
    // Advance frames so spring settles Task card to full size before clicking "Add"
    for i in 1..=30 {
        reg.step_frame_with_session(Some(ev_loop.session_mut()), 1.5 + (i as f64) * 0.02);
    }

    let add_btn = reg
        .notch
        .as_ref()
        .unwrap()
        .notify
        .nodes
        .as_ref()
        .unwrap()
        .task_primary_btn;
    click_node(
        &mut reg,
        ev_loop.session_mut(),
        SurfaceRole::OverlayNotch,
        add_btn,
        2.2,
    );
    let notch_entries = reg.notch.as_ref().unwrap().tools.totp.store.active();
    assert!(
        notch_entries
            .iter()
            .any(|e| e.title == "GitHub" && e.account.as_deref() == Some("dev@example.com")),
        "Add button on clipboard TOTP offer must store entry in TotpStore: {:?}",
        notch_entries
    );
}
